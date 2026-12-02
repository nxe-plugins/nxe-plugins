//! The compressor behind Tandem and the Basic Kits (Lull, Bite, Glue, Swell)
//! (`plugins/tandem/docs/implementation/tandem-plan.md`).
//!
//! Two stages in series, each one of five kinds (decisions 2–4). One detector
//! reads L and R together and both get the same gain (decision 8). The
//! detection runs on a key: the input through the sidechain high-pass, and for
//! the second stage that key scaled by what the first stage kept. So the gains
//! are worked out ahead of the audio, which is what lets Lookahead be a delay
//! on the audio path and a peak hold of the same length on the key (decision 6).
//!
//! ```text
//! key ─ SC HPF ─ |L|∨|R| ─ stage 1 detector ─ ×kept₁ ─ stage 2 detector
//!                                 │ g₁                         │ g₂
//! in ─ (lookahead) ─┬──────── stage 1 ──────────────── stage 2 ─ ×(auto, output) ─┐
//!                   └────────────────────────── dry ────────────────────── Mix ─ out
//! ```
//!
//! Host-agnostic and allocation-free once built.

pub mod colour;
pub mod detector;

pub use colour::{drive_shape, warmth_shape};
pub use detector::{Kind, StageSettings, knee_gain_db, static_gain_db, vari_mu_gain_db};

use colour::Channel;
use detector::{Detector, resolve, to_db};
use nxe_audio::DelayLine;
use nxe_audio::biquad::{Biquad, Coefficients};
use nxe_audio::envelope::coefficient;

/// How far ahead Lookahead looks.
pub const LOOKAHEAD_SECONDS: f32 = 0.002;
/// The top of the sidechain high-pass's range. Zero is off.
pub const SIDECHAIN_MAX_HZ: f32 = 300.0;
/// How slowly Auto Gain follows the reduction: slow enough to give back the
/// average and leave the movement, fast enough to level-match an A/B.
pub const AUTO_GAIN_SECONDS: f32 = 1.0;

/// The latency Lookahead adds at `sample_rate`, in samples.
pub fn lookahead_samples(sample_rate: f32) -> usize {
    (LOOKAHEAD_SECONDS * sample_rate).round() as usize
}

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub stages: [StageSettings; 2],
    /// Hz, `0..=SIDECHAIN_MAX_HZ`; zero is off. The detector's only.
    pub sidechain_hz: f32,
    /// dB, on the compressed signal (before Mix, so Mix 0 stays the input).
    pub output_db: f32,
    pub auto_gain: bool,
    /// `0..=1`. Zero is the input, bit for bit.
    pub mix: f32,
}

impl Default for Settings {
    /// FET into Opto, the voice's classic pair (decision 2).
    fn default() -> Self {
        Self {
            stages: [
                StageSettings::default(),
                StageSettings {
                    kind: Kind::Opto,
                    ratio: 3.0,
                    ..StageSettings::default()
                },
            ],
            sidechain_hz: 0.0,
            output_db: 0.0,
            auto_gain: true,
            mix: 1.0,
        }
    }
}

struct Stage {
    detector: Detector,
    channels: [Channel; 2],
}

pub struct Engine {
    sample_rate: f32,
    stages: [Stage; 2],
    sidechain: [Biquad; 2],
    sidechain_hz: f32,
    lines: [DelayLine; 2],
    /// Zero when Lookahead is off.
    lookahead: usize,
    /// The key's last `lookahead + 1` levels, so the detector holds a peak
    /// until the audio it belongs to has gone past.
    hold: Vec<f32>,
    hold_index: usize,
    auto_gain: f32,
    makeup_db: f32,
    reduction_db: [f32; 2],
    level_db: [f32; 2],
    total_db: f32,
}

impl Engine {
    pub fn new(sample_rate: f32) -> Self {
        let stage = || Stage {
            detector: Detector::default(),
            channels: [Channel::new(sample_rate), Channel::new(sample_rate)],
        };
        let line = || DelayLine::new(sample_rate, 2.0 * LOOKAHEAD_SECONDS);
        Self {
            sample_rate,
            stages: [stage(), stage()],
            sidechain: [
                Biquad::new(Coefficients::PASS),
                Biquad::new(Coefficients::PASS),
            ],
            sidechain_hz: 0.0,
            lines: [line(), line()],
            lookahead: 0,
            hold: vec![0.0; lookahead_samples(sample_rate) + 1],
            hold_index: 0,
            auto_gain: coefficient(AUTO_GAIN_SECONDS, sample_rate),
            makeup_db: 0.0,
            reduction_db: [0.0; 2],
            level_db: [-120.0; 2],
            total_db: 0.0,
        }
    }

    /// The only thing that moves the latency (decision 6); a kind never does.
    pub fn set_lookahead(&mut self, on: bool) {
        self.lookahead = if on {
            lookahead_samples(self.sample_rate)
        } else {
            0
        };
        self.hold.fill(0.0);
    }

    /// In samples.
    pub fn latency(&self) -> usize {
        self.lookahead
    }

    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.detector.reset();
            for channel in &mut stage.channels {
                channel.reset();
            }
        }
        for filter in &mut self.sidechain {
            filter.reset();
        }
        for line in &mut self.lines {
            line.reset();
        }
        self.hold.fill(0.0);
        self.makeup_db = 0.0;
        self.reduction_db = [0.0; 2];
        self.level_db = [-120.0; 2];
        self.total_db = 0.0;
    }

    /// Each stage's own reduction, in dB (`≤ 0`), before its mix — what its
    /// meter shows. Zero for a stage that is off.
    pub fn reduction_db(&self) -> [f32; 2] {
        self.reduction_db
    }

    /// The level each stage's detector read, in dBFS — the point on the
    /// transfer curve.
    pub fn level_db(&self) -> [f32; 2] {
        self.level_db
    }

    /// What the signal lost through both stages, in dB (`≤ 0`), with the
    /// stages' mixes counted — what Auto Gain gives back.
    pub fn total_reduction_db(&self) -> f32 {
        self.total_db
    }

    /// Takes L and R; for mono, pass zero on R and ignore R out.
    pub fn process(&mut self, input: [f32; 2], settings: &Settings) -> [f32; 2] {
        let hz = settings.sidechain_hz.clamp(0.0, SIDECHAIN_MAX_HZ);
        if hz != self.sidechain_hz {
            self.sidechain_hz = hz;
            let coefficients =
                Coefficients::highpass(hz, std::f32::consts::FRAC_1_SQRT_2, self.sample_rate);
            for filter in &mut self.sidechain {
                filter.set(coefficients);
            }
        }

        // A NaN would sit in the high-pass for ever.
        let mut level = 0.0f32;
        for (filter, x) in self.sidechain.iter_mut().zip(input) {
            let x = if x.is_finite() { x } else { 0.0 };
            level = level.max(filter.process(x).abs());
        }

        if self.lookahead > 0 {
            // shortcut: a scan of ~100–200 samples per sample; a monotonic queue
            // if a profile ever points here.
            self.hold_index = (self.hold_index + 1) % self.hold.len();
            self.hold[self.hold_index] = level;
            level = self.hold.iter().fold(0.0, |m: f32, x| m.max(*x));
        }

        let mut dry = input;
        for (index, line) in self.lines.iter_mut().enumerate() {
            let delayed = line.read_whole(self.lookahead);
            line.write(input[index]);
            if self.lookahead > 0 {
                dry[index] = delayed;
            }
        }

        let mut wet = dry;
        let mut total = 0.0;
        for (index, stage) in self.stages.iter_mut().enumerate() {
            let settings = &settings.stages[index];
            if !settings.on {
                self.reduction_db[index] = 0.0;
                self.level_db[index] = -120.0;
                continue;
            }
            let resolved = resolve(settings);
            let level_db = stage.detector.detect(level, &resolved, self.sample_rate);
            let reduction = stage
                .detector
                .process(level_db, &resolved, self.sample_rate);
            let gain = db_to_gain(reduction);
            if settings.kind.oversampled() {
                for (channel, x) in stage.channels.iter_mut().zip(&mut wet) {
                    *x = channel.process(*x, gain, resolved.colour, resolved.mix);
                }
            } else {
                for x in &mut wet {
                    *x += resolved.mix * (*x * gain - *x);
                }
            }
            let kept = 1.0 + resolved.mix * (gain - 1.0);
            level *= kept;
            total += to_db(kept);
            self.reduction_db[index] = reduction;
            self.level_db[index] = level_db;
        }
        self.total_db = total;

        self.makeup_db += (-total - self.makeup_db) * self.auto_gain;
        let makeup = if settings.auto_gain {
            self.makeup_db
        } else {
            0.0
        };
        let gain = db_to_gain(settings.output_db + makeup);

        let mix = settings.mix.clamp(0.0, 1.0);
        let mut output = dry;
        for (index, out) in output.iter_mut().enumerate() {
            let wet = wet[index] * gain;
            if mix >= 1.0 {
                *out = wet;
            } else if mix > 0.0 {
                *out += mix * (wet - *out);
            }
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nxe_audio::harmonics::{amplitude, bin_of, db_ratio, rms, tone};

    const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];

    fn stage(kind: Kind) -> StageSettings {
        StageSettings {
            kind,
            threshold_db: -20.0,
            ratio: 4.0,
            attack: 0.001,
            release: 1.0,
            knee_db: 0.0,
            ..StageSettings::default()
        }
    }

    /// One stage on, the other off, no Auto Gain.
    fn one(kind: Kind) -> Settings {
        Settings {
            stages: [
                stage(kind),
                StageSettings {
                    on: false,
                    ..stage(kind)
                },
            ],
            auto_gain: false,
            ..Settings::default()
        }
    }

    /// `signal` on both channels `passes` times; returns the last pass of L.
    fn run(engine: &mut Engine, settings: &Settings, signal: &[f32], passes: usize) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..passes {
            out = signal
                .iter()
                .map(|&x| engine.process([x, x], settings)[0])
                .collect();
        }
        out
    }

    /// A tenth of a second of `hz`, in whole cycles, and its cycle count.
    fn tenth(hz: f32, peak: f32, rate: f32) -> (Vec<f32>, usize) {
        let length = (rate / 10.0) as usize;
        (tone(peak, hz, rate, length), bin_of(hz, rate, length))
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn vca_and_clean_follow_their_static_curve() {
        for rate in RATES {
            for kind in [Kind::Vca, Kind::Clean] {
                for (knee, peak_db, expected) in [
                    (0.0, -8.0, -17.0),
                    (0.0, -30.0, -30.0),
                    (12.0, -20.0, -21.125),
                ] {
                    let settings = Settings {
                        stages: [
                            StageSettings {
                                knee_db: knee,
                                ..stage(kind)
                            },
                            one(kind).stages[1],
                        ],
                        ..one(kind)
                    };
                    let (signal, cycles) = tenth(1000.0, db_to_gain(peak_db), rate);
                    let out = run(&mut Engine::new(rate), &settings, &signal, 30);
                    let measured = db(amplitude(&out, cycles));
                    assert!(
                        (measured - expected).abs() < 0.3,
                        "{kind:?} {rate} knee {knee}: {measured} vs {expected}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_kind_runs_at_every_rate() {
        for rate in RATES {
            for kind in Kind::ALL {
                let settings = Settings {
                    stages: [
                        StageSettings {
                            drive: 1.0,
                            warmth: 1.0,
                            ..stage(kind)
                        },
                        stage(Kind::Opto),
                    ],
                    ..Settings::default()
                };
                let (signal, _) = tenth(220.0, 0.9, rate);
                let out = run(&mut Engine::new(rate), &settings, &signal, 5);
                assert!(
                    out.iter().all(|x| x.is_finite() && x.abs() < 4.0),
                    "{kind:?}"
                );
            }
        }
    }

    #[test]
    fn a_kind_ignores_the_knobs_it_does_not_show_bit_for_bit() {
        let rate = 48_000.0;
        let (signal, _) = tenth(330.0, 0.8, rate);
        for kind in Kind::ALL {
            let base = one(kind);
            let mut other = base;
            let s = &mut other.stages[0];
            match kind {
                Kind::Opto => {
                    (s.attack, s.release, s.drive, s.knee_db, s.warmth) = (0.2, 3.0, 1.0, 24.0, 1.0)
                }
                Kind::Fet => (s.tail, s.knee_db, s.warmth) = (9.0, 24.0, 1.0),
                Kind::Vca | Kind::Clean => (s.tail, s.drive, s.warmth) = (9.0, 1.0, 1.0),
                Kind::VariMu => (s.attack, s.tail, s.drive, s.knee_db) = (0.2, 9.0, 1.0, 24.0),
            }
            let a = run(&mut Engine::new(rate), &base, &signal, 3);
            let b = run(&mut Engine::new(rate), &other, &signal, 3);
            assert_eq!(a, b, "{kind:?}");
        }
    }

    /// The level of harmonic `n` against the fundamental, in dB.
    fn harmonic(kind: Kind, drive: f32, warmth: f32, n: usize) -> f32 {
        let rate = 48_000.0;
        let settings = Settings {
            stages: [
                StageSettings {
                    drive,
                    warmth,
                    ..stage(kind)
                },
                one(kind).stages[1],
            ],
            ..one(kind)
        };
        let (signal, cycles) = tenth(1000.0, 0.5, rate);
        let out = run(&mut Engine::new(rate), &settings, &signal, 20);
        db_ratio(amplitude(&out, n * cycles), amplitude(&out, cycles))
    }

    #[test]
    fn fet_drive_adds_harmonics_only_when_turned_up() {
        let clean = harmonic(Kind::Fet, 0.0, 0.0, 3);
        let driven = harmonic(Kind::Fet, 1.0, 0.0, 3);
        assert!(clean < -60.0, "{clean}");
        assert!(driven > -40.0, "{driven}");
    }

    #[test]
    fn vari_mu_warmth_adds_even_harmonics_only_when_turned_up() {
        let clean = harmonic(Kind::VariMu, 0.0, 0.0, 2);
        let warm = harmonic(Kind::VariMu, 0.0, 1.0, 2);
        assert!(clean < -60.0, "{clean}");
        assert!(warm > -45.0, "{warm}");
    }

    #[test]
    fn an_oversampled_stage_mixed_halfway_does_not_comb() {
        let rate = 48_000.0;
        let settings = Settings {
            stages: [
                StageSettings {
                    mix: 0.5,
                    ..stage(Kind::Fet)
                },
                one(Kind::Fet).stages[1],
            ],
            ..one(Kind::Fet)
        };
        let level = |hz: f32| {
            let (signal, cycles) = tenth(hz, 0.5, rate);
            let out = run(&mut Engine::new(rate), &settings, &signal, 20);
            db(amplitude(&out, cycles))
        };
        let low = level(1000.0);
        let high = level(15_000.0);
        assert!((low - high).abs() < 0.3, "{low} {high}");
    }

    fn heavy() -> Settings {
        Settings {
            stages: [
                StageSettings {
                    threshold_db: -40.0,
                    ratio: 20.0,
                    drive: 1.0,
                    ..stage(Kind::Fet)
                },
                StageSettings {
                    threshold_db: -40.0,
                    ..stage(Kind::Opto)
                },
            ],
            output_db: 6.0,
            mix: 0.0,
            ..Settings::default()
        }
    }

    #[test]
    fn mix_zero_is_the_input_bit_for_bit() {
        for rate in RATES {
            let (signal, _) = tenth(440.0, 0.9, rate);
            let out = run(&mut Engine::new(rate), &heavy(), &signal, 2);
            assert_eq!(out, signal);
        }
    }

    #[test]
    fn mix_zero_with_lookahead_is_the_input_delayed_bit_for_bit() {
        for rate in RATES {
            let (signal, _) = tenth(440.0, 0.9, rate);
            let mut engine = Engine::new(rate);
            engine.set_lookahead(true);
            let latency = engine.latency();
            let out = run(&mut engine, &heavy(), &signal, 1);
            assert!(out[..latency].iter().all(|&x| x == 0.0));
            assert_eq!(out[latency..], signal[..signal.len() - latency]);
        }
    }

    #[test]
    fn lookahead_reports_two_milliseconds_and_only_it_moves_the_latency() {
        for (rate, expected) in [(44_100.0, 88), (48_000.0, 96), (96_000.0, 192)] {
            let mut engine = Engine::new(rate);
            assert_eq!(engine.latency(), 0);
            engine.set_lookahead(true);
            assert_eq!(engine.latency(), expected);
            for kind in Kind::ALL {
                engine.process([0.5, 0.5], &one(kind));
                assert_eq!(engine.latency(), expected);
            }
            engine.set_lookahead(false);
            assert_eq!(engine.latency(), 0);
        }
    }

    #[test]
    fn lookahead_catches_the_transient_the_plain_path_lets_through() {
        let rate = 48_000.0;
        let settings = Settings {
            stages: [
                StageSettings {
                    threshold_db: -30.0,
                    ratio: 10.0,
                    attack: 0.0005,
                    release: 0.2,
                    ..stage(Kind::Vca)
                },
                one(Kind::Vca).stages[1],
            ],
            ..one(Kind::Vca)
        };
        // How far the first 3 ms peak above where the output settles, in dB.
        let overshoot = |lookahead: bool| {
            let mut engine = Engine::new(rate);
            engine.set_lookahead(lookahead);
            let latency = engine.latency();
            let silence = (0.05 * rate) as usize;
            let (burst, _) = tenth(1000.0, 0.9, rate);
            let out: Vec<f32> = std::iter::repeat_n(0.0, silence)
                .chain(burst)
                .map(|x| engine.process([x, x], &settings)[0])
                .collect();
            let onset = silence + latency;
            let peak = |range: std::ops::Range<usize>| {
                out[range].iter().fold(0.0f32, |m, x| m.max(x.abs()))
            };
            let first = peak(onset..onset + (0.003 * rate) as usize);
            let settled = peak(out.len() - (0.01 * rate) as usize..out.len());
            db(first / settled)
        };
        let plain = overshoot(false);
        let ahead = overshoot(true);
        assert!(plain > 12.0, "plain {plain}");
        // 2 ms is four attack time constants: e^-4 of a 26 dB reduction is
        // about 0.5 dB still to go when the transient arrives.
        assert!(ahead < 0.5, "lookahead {ahead}");
    }

    #[test]
    fn vca_catches_a_transient_clean_lets_breathe() {
        let rate = 48_000.0;
        // The first 3 ms peak against the settled peak, in dB, at the same
        // settings.
        let overshoot = |kind: Kind| {
            let settings = Settings {
                stages: [
                    StageSettings {
                        threshold_db: -30.0,
                        ratio: 10.0,
                        attack: 0.0005,
                        release: 0.2,
                        ..stage(kind)
                    },
                    one(kind).stages[1],
                ],
                ..one(kind)
            };
            let mut engine = Engine::new(rate);
            let silence = (0.05 * rate) as usize;
            let (burst, _) = tenth(1000.0, 0.9, rate);
            let out: Vec<f32> = std::iter::repeat_n(0.0, silence)
                .chain(burst)
                .map(|x| engine.process([x, x], &settings)[0])
                .collect();
            let peak = |range: std::ops::Range<usize>| {
                out[range].iter().fold(0.0f32, |m, x| m.max(x.abs()))
            };
            let first = peak(silence..silence + (0.003 * rate) as usize);
            let settled = peak(out.len() - (0.01 * rate) as usize..out.len());
            db(first / settled)
        };
        let vca = overshoot(Kind::Vca);
        let clean = overshoot(Kind::Clean);
        assert!(clean > vca + 3.0, "vca {vca}, clean {clean}");
    }

    #[test]
    fn l_and_r_get_the_same_gain_and_mono_stays_mono() {
        let rate = 48_000.0;
        for kind in Kind::ALL {
            let mut engine = Engine::new(rate);
            let settings = one(kind);
            let (signal, _) = tenth(500.0, 0.8, rate);
            for _ in 0..3 {
                for &x in &signal {
                    let [l, r] = engine.process([x, 0.1 * x], &settings);
                    assert!((r - 0.1 * l).abs() < 1e-5, "{kind:?}: {l} {r}");
                }
            }
            let mut mono = Engine::new(rate);
            for &x in &signal {
                assert_eq!(mono.process([x, 0.0], &settings)[1], 0.0);
            }
        }
    }

    #[test]
    fn a_stage_that_is_off_is_not_there() {
        let rate = 48_000.0;
        let (signal, _) = tenth(440.0, 0.9, rate);
        let mut both_off = Settings::default();
        both_off.stages[0].on = false;
        both_off.stages[1].on = false;
        let out = run(&mut Engine::new(rate), &both_off, &signal, 2);
        assert_eq!(out, signal);

        let fet = StageSettings {
            drive: 0.5,
            ..stage(Kind::Fet)
        };
        let off = StageSettings { on: false, ..fet };
        let first = Settings {
            stages: [fet, off],
            ..Settings::default()
        };
        let second = Settings {
            stages: [off, fet],
            ..Settings::default()
        };
        assert_eq!(
            run(&mut Engine::new(rate), &first, &signal, 2),
            run(&mut Engine::new(rate), &second, &signal, 2)
        );
    }

    #[test]
    fn auto_gain_gives_the_reduction_back() {
        for rate in RATES {
            let mut settings = Settings::default();
            settings.stages[0] = StageSettings {
                threshold_db: -30.0,
                ..stage(Kind::Vca)
            };
            settings.stages[1] = StageSettings {
                threshold_db: -30.0,
                ..stage(Kind::Opto)
            };
            let (signal, _) = tenth(1000.0, 0.5, rate);
            let mut engine = Engine::new(rate);
            let out = run(&mut engine, &settings, &signal, 60);
            let change = db(rms(&out) / rms(&signal));
            assert!(change.abs() < 1.0, "{rate}: {change}");

            let [first, second] = engine.reduction_db();
            assert!(first < -10.0 && second < -1.0, "{first} {second}");
            assert!((engine.total_reduction_db() - (first + second)).abs() < 0.01);

            settings.auto_gain = false;
            let out = run(&mut Engine::new(rate), &settings, &signal, 20);
            assert!(db(rms(&out) / rms(&signal)) < -10.0);
        }
    }

    #[test]
    fn the_sidechain_high_pass_lets_the_lows_through_uncompressed() {
        let rate = 48_000.0;
        let mut settings = one(Kind::Clean);
        let (signal, cycles) = tenth(50.0, 0.5, rate);
        let plain = db(amplitude(
            &run(&mut Engine::new(rate), &settings, &signal, 20),
            cycles,
        ));
        settings.sidechain_hz = 300.0;
        let filtered = db(amplitude(
            &run(&mut Engine::new(rate), &settings, &signal, 20),
            cycles,
        ));
        assert!(filtered > plain + 6.0, "{plain} {filtered}");
    }
}
