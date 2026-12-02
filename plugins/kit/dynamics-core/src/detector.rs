//! The gain computer and its ballistics, one per kind (`tandem-plan.md`,
//! decisions 3 and 4).
//!
//! A kind is an interpretation of the same knobs. [`resolve`] reads only the
//! knobs a kind shows and fixes the rest from the kind's constants, so a knob
//! the window hides cannot reach the sound however it is automated.
//!
//! Everything is in dB: the static curve maps the detected level to a target
//! reduction, and the ballistics smooth that target (attack when it deepens,
//! release when it lets go).
//!
//! ```text
//! knee:    0                                  over < −W/2
//!          (1/R − 1)·(over + W/2)² / 2W       |over| ≤ W/2
//!          (1/R − 1)·over                     over > W/2
//! Vari-Mu: −(o − C·ln(1 + o/(C·R)))           o = softplus(over), ratio R + o/C
//! ```

use nxe_audio::envelope::coefficient;

/// Opto's attack. Fixed by the kind: an optical cell does not react faster.
pub const OPTO_ATTACK: f32 = 0.010;
/// Opto's first, fast part of the release.
pub const OPTO_RELEASE: f32 = 0.060;
/// Opto's knee. Fixed by the kind.
pub const OPTO_KNEE_DB: f32 = 6.0;
/// How long heavy reduction has to be held before the cell is fully charged.
pub const OPTO_CHARGE: f32 = 1.0;
/// The reduction that charges the cell fully.
pub const OPTO_CHARGE_DB: f32 = 10.0;
/// The share of the reduction that returns on the slow tail, uncharged and
/// fully charged.
pub const OPTO_SLOW_SHARE: (f32, f32) = (0.2, 0.8);

/// FET's knee. Fixed by the kind.
pub const FET_KNEE_DB: f32 = 3.0;

/// Clean's detector window: a mean square over about this long, so a short
/// peak moves it less than it moves VCA's peak detector.
pub const CLEAN_RMS: f32 = 0.010;

/// Vari-Mu's attack. Fixed by the kind.
pub const VARI_MU_ATTACK: f32 = 0.015;
/// How soft Vari-Mu's knee is: the scale of the softplus, in dB.
pub const VARI_MU_KNEE_DB: f32 = 4.0;
/// How far above threshold Vari-Mu's ratio has risen by one.
pub const VARI_MU_DB_PER_RATIO: f32 = 8.0;

/// The shortest time constant anything takes, so a zero from the host is not a
/// division by zero.
const MIN_SECONDS: f32 = 1e-5;
/// The quietest level the detector reads, about −120 dBFS.
const FLOOR: f32 = 1e-6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Opto,
    #[default]
    Fet,
    Vca,
    VariMu,
    Clean,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Opto, Kind::Fet, Kind::Vca, Kind::VariMu, Kind::Clean];

    /// Whether the kind's stage runs oversampled (decision 7): only the two
    /// that add distortion do.
    pub fn oversampled(self) -> bool {
        matches!(self, Kind::Fet | Kind::VariMu)
    }
}

/// One stage's knobs, all of them. Which ones are read depends on `kind`
/// (decision 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageSettings {
    pub on: bool,
    pub kind: Kind,
    /// dBFS.
    pub threshold_db: f32,
    /// `1..`. For Vari-Mu, the ratio at threshold; it rises above it.
    pub ratio: f32,
    /// Seconds. FET, VCA, Clean.
    pub attack: f32,
    /// Seconds. FET, VCA, Vari-Mu, Clean.
    pub release: f32,
    /// Seconds: Opto's slow tail.
    pub tail: f32,
    /// `0..=1`. FET.
    pub drive: f32,
    /// dB. VCA, Clean.
    pub knee_db: f32,
    /// `0..=1`. Vari-Mu.
    pub warmth: f32,
    /// `0..=1`, the stage's own mix with what came into it.
    pub mix: f32,
}

impl Default for StageSettings {
    fn default() -> Self {
        Self {
            on: true,
            kind: Kind::Fet,
            threshold_db: -18.0,
            ratio: 4.0,
            attack: 0.001,
            release: 0.1,
            tail: 1.5,
            drive: 0.0,
            knee_db: 6.0,
            warmth: 0.0,
            mix: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Curve {
    Knee(f32),
    VariMu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ballistics {
    Plain { attack: f32, release: f32 },
    Opto { tail: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Colour {
    None,
    Drive(f32),
    Warmth(f32),
}

/// What the DSP reads: only the knobs the kind shows, clamped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Resolved {
    pub threshold_db: f32,
    pub ratio: f32,
    pub curve: Curve,
    pub ballistics: Ballistics,
    pub colour: Colour,
    /// Clean detects the RMS; every other kind the peak.
    pub rms: bool,
    pub mix: f32,
}

pub(crate) fn resolve(settings: &StageSettings) -> Resolved {
    let s = settings;
    let attack = s.attack.max(MIN_SECONDS);
    let release = s.release.max(MIN_SECONDS);
    let knee = s.knee_db.clamp(0.0, 48.0);
    let (curve, ballistics, colour) = match s.kind {
        Kind::Opto => (
            Curve::Knee(OPTO_KNEE_DB),
            Ballistics::Opto {
                tail: s.tail.max(OPTO_RELEASE),
            },
            Colour::None,
        ),
        Kind::Fet => (
            Curve::Knee(FET_KNEE_DB),
            Ballistics::Plain { attack, release },
            Colour::Drive(s.drive.clamp(0.0, 1.0)),
        ),
        Kind::Vca | Kind::Clean => (
            Curve::Knee(knee),
            Ballistics::Plain { attack, release },
            Colour::None,
        ),
        Kind::VariMu => (
            Curve::VariMu,
            Ballistics::Plain {
                attack: VARI_MU_ATTACK,
                release,
            },
            Colour::Warmth(s.warmth.clamp(0.0, 1.0)),
        ),
    };
    Resolved {
        threshold_db: s.threshold_db,
        ratio: s.ratio.max(1.0),
        curve,
        ballistics,
        colour,
        rms: s.kind == Kind::Clean,
        mix: s.mix.clamp(0.0, 1.0),
    }
}

/// The reduction, in dB (`≤ 0`), a knee curve asks for `over` dB above
/// threshold.
pub fn knee_gain_db(over: f32, ratio: f32, knee: f32) -> f32 {
    let slope = 1.0 / ratio - 1.0;
    let half = knee * 0.5;
    if knee > 0.0 && over.abs() <= half {
        slope * (over + half) * (over + half) / (2.0 * knee)
    } else if over > 0.0 {
        slope * over
    } else {
        0.0
    }
}

/// Vari-Mu's reduction for `over` dB above threshold: its ratio is `ratio`
/// at threshold and rises by one every [`VARI_MU_DB_PER_RATIO`] dB above it,
/// with a knee as wide as the softplus makes it.
pub fn vari_mu_gain_db(over: f32, ratio: f32) -> f32 {
    let x = over / VARI_MU_KNEE_DB;
    let o = if x > 20.0 {
        over
    } else {
        VARI_MU_KNEE_DB * x.exp().ln_1p()
    };
    -(o - VARI_MU_DB_PER_RATIO * (o / (VARI_MU_DB_PER_RATIO * ratio)).ln_1p())
}

impl Resolved {
    pub fn static_gain_db(&self, level_db: f32) -> f32 {
        let over = level_db - self.threshold_db;
        match self.curve {
            Curve::Knee(knee) => knee_gain_db(over, self.ratio, knee),
            Curve::VariMu => vari_mu_gain_db(over, self.ratio),
        }
    }
}

/// The stage's static curve as the window draws it: the reduction in dB
/// (`≤ 0`) at a steady `level_db`. The same function the audio runs.
pub fn static_gain_db(settings: &StageSettings, level_db: f32) -> f32 {
    resolve(settings).static_gain_db(level_db)
}

/// `20·log10` of a linear level, floored at about −120 dB.
pub(crate) fn to_db(level: f32) -> f32 {
    20.0 * level.max(FLOOR).log10()
}

/// The smoothed reduction. Opto keeps two parts and a charge; every other
/// kind uses `fast` alone.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Detector {
    fast: f32,
    slow: f32,
    charge: f32,
    mean_square: f32,
}

impl Detector {
    /// Turns the linked peak into the level the kind reads, in dB. Clean's
    /// mean square is doubled so a steady sine reads its peak, the same as
    /// the other kinds: the threshold means the same thing on every kind.
    pub fn detect(&mut self, level: f32, resolved: &Resolved, sample_rate: f32) -> f32 {
        if !resolved.rms {
            return to_db(level);
        }
        self.mean_square +=
            (level * level - self.mean_square) * coefficient(CLEAN_RMS, sample_rate);
        to_db((2.0 * self.mean_square).sqrt())
    }

    /// Takes the detected level and returns the reduction to apply, in dB
    /// (`≤ 0`).
    pub fn process(&mut self, level_db: f32, resolved: &Resolved, sample_rate: f32) -> f32 {
        let target = resolved.static_gain_db(level_db);
        let toward = |state: f32, attack: f32, release: f32| {
            let seconds = if target < state { attack } else { release };
            state + (target - state) * coefficient(seconds, sample_rate)
        };
        match resolved.ballistics {
            Ballistics::Plain { attack, release } => {
                self.fast = toward(self.fast, attack, release);
                self.fast
            }
            // Two-stage release: a fast part and a slow tail. Holding heavy
            // reduction charges the cell, and the more charged it is the more
            // of the reduction returns on the tail.
            Ballistics::Opto { tail } => {
                self.fast = toward(self.fast, OPTO_ATTACK, OPTO_RELEASE);
                self.slow = toward(self.slow, OPTO_ATTACK, tail);
                let depth = (-self.fast / OPTO_CHARGE_DB).clamp(0.0, 1.0);
                let seconds = if depth > self.charge {
                    OPTO_CHARGE
                } else {
                    tail
                };
                self.charge += (depth - self.charge) * coefficient(seconds, sample_rate);
                let (short, long) = OPTO_SLOW_SHARE;
                let share = short + (long - short) * self.charge;
                self.fast + share * (self.slow - self.fast)
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];

    fn settings(kind: Kind) -> StageSettings {
        StageSettings {
            kind,
            threshold_db: -20.0,
            ratio: 4.0,
            knee_db: 0.0,
            ..StageSettings::default()
        }
    }

    /// Runs a constant level through the detector for `seconds`.
    fn hold(
        detector: &mut Detector,
        resolved: &Resolved,
        level_db: f32,
        seconds: f32,
        rate: f32,
    ) -> f32 {
        let mut last = 0.0;
        for _ in 0..(seconds * rate) as usize {
            last = detector.process(level_db, resolved, rate);
        }
        last
    }

    #[test]
    fn the_hard_knee_follows_threshold_and_ratio() {
        for kind in [Kind::Vca, Kind::Clean] {
            let s = settings(kind);
            assert_eq!(static_gain_db(&s, -30.0), 0.0);
            assert_eq!(static_gain_db(&s, -20.0), 0.0);
            assert!((static_gain_db(&s, -8.0) + 9.0).abs() < 1e-5);
            assert!((static_gain_db(&s, 0.0) + 15.0).abs() < 1e-5);
        }
    }

    #[test]
    fn the_soft_knee_is_continuous_and_bends_at_threshold() {
        for kind in [Kind::Vca, Kind::Clean] {
            let s = StageSettings {
                knee_db: 12.0,
                ..settings(kind)
            };
            // At threshold: (1/4 − 1)·6² / 24.
            assert!((static_gain_db(&s, -20.0) + 1.125).abs() < 1e-5);
            assert_eq!(static_gain_db(&s, -26.0), 0.0);
            assert!((static_gain_db(&s, -14.0) + 4.5).abs() < 1e-5);
            assert!((static_gain_db(&s, -8.0) + 9.0).abs() < 1e-5);
        }
    }

    #[test]
    fn the_detector_settles_on_the_static_curve() {
        for rate in RATES {
            for kind in Kind::ALL {
                let s = settings(kind);
                let resolved = resolve(&s);
                let mut detector = Detector::default();
                let settled = hold(&mut detector, &resolved, -8.0, 4.0, rate);
                let expected = static_gain_db(&s, -8.0);
                assert!(
                    (settled - expected).abs() < 0.05,
                    "{kind:?} {rate} {settled}"
                );
            }
        }
    }

    #[test]
    fn vari_mu_ratio_rises_with_level() {
        let s = StageSettings {
            ratio: 2.0,
            ..settings(Kind::VariMu)
        };
        // The ratio the curve has between two input levels.
        let ratio = |a: f32, b: f32| {
            let out = |level: f32| level + static_gain_db(&s, level);
            (b - a) / (out(b) - out(a))
        };
        let low = ratio(-14.0, -12.0);
        let mid = ratio(-6.0, -4.0);
        let high = ratio(4.0, 6.0);
        assert!(low >= 2.0 && low < mid && mid < high, "{low} {mid} {high}");
        // Very soft: it is already reducing a little below threshold.
        assert!(static_gain_db(&s, -23.0) < -0.1);
    }

    #[test]
    fn opto_returns_slower_after_long_heavy_reduction() {
        for rate in RATES {
            let s = StageSettings {
                tail: 2.0,
                ..settings(Kind::Opto)
            };
            let resolved = resolve(&s);
            // The share of the reduction still held 300 ms after the signal
            // stops, after `seconds` of 20 dB over threshold.
            let held = |seconds: f32| {
                let mut detector = Detector::default();
                let start = hold(&mut detector, &resolved, 0.0, seconds, rate);
                hold(&mut detector, &resolved, -120.0, 0.3, rate) / start
            };
            let short = held(0.1);
            let long = held(3.0);
            assert!(long > short * 2.0, "{rate}: short {short}, long {long}");
        }
    }

    #[test]
    fn the_tail_sets_how_slowly_opto_lets_go() {
        let held = |tail: f32| {
            let resolved = resolve(&StageSettings {
                tail,
                ..settings(Kind::Opto)
            });
            let mut detector = Detector::default();
            hold(&mut detector, &resolved, 0.0, 3.0, 48_000.0);
            hold(&mut detector, &resolved, -120.0, 1.0, 48_000.0)
        };
        assert!(held(5.0) < held(0.5) - 1.0);
    }

    #[test]
    fn fet_attacks_faster_than_opto() {
        let rate = 48_000.0;
        // Samples until 90 % of the settled reduction, on a step.
        let attack = |kind: Kind| {
            let s = StageSettings {
                attack: 0.0008,
                ..settings(kind)
            };
            let resolved = resolve(&s);
            let goal = 0.9 * static_gain_db(&s, 0.0);
            let mut detector = Detector::default();
            (0..rate as usize)
                .position(|_| detector.process(0.0, &resolved, rate) <= goal)
                .unwrap()
        };
        let fet = attack(Kind::Fet);
        let opto = attack(Kind::Opto);
        assert!(fet * 5 < opto, "fet {fet}, opto {opto}");
    }

    #[test]
    fn a_kind_reads_only_its_own_knobs() {
        for kind in Kind::ALL {
            let base = settings(kind);
            let mut other = base;
            // Change everything this kind does not show.
            let shows = |knob: &str| match kind {
                Kind::Opto => ["tail"].contains(&knob),
                Kind::Fet => ["attack", "release", "drive"].contains(&knob),
                Kind::Vca | Kind::Clean => ["attack", "release", "knee"].contains(&knob),
                Kind::VariMu => ["release", "warmth"].contains(&knob),
            };
            if !shows("attack") {
                other.attack = 0.3;
            }
            if !shows("release") {
                other.release = 3.0;
            }
            if !shows("tail") {
                other.tail = 9.0;
            }
            if !shows("drive") {
                other.drive = 1.0;
            }
            if !shows("knee") {
                other.knee_db = 24.0;
            }
            if !shows("warmth") {
                other.warmth = 1.0;
            }
            assert_eq!(resolve(&base), resolve(&other), "{kind:?}");
        }
    }
}
