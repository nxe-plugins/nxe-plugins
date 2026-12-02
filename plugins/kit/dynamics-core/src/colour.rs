//! The distortion FET's Drive and Vari-Mu's Warmth add (decision 7), run 2x
//! oversampled with the stage's mix inside the loop: the oversampler's
//! minimum-phase filters turn the high end's phase, so a dry mixed in outside
//! would comb at a mix under 100 % (the same reason as `nonlinear-core`).
//!
//! Only what the curve adds goes through the DC blocker, so a Drive or Warmth
//! of zero is exactly the gain and nothing else.

use nxe_audio::biquad::{Biquad, Coefficients};
use nxe_audio::{Factor, Oversampler};

use crate::detector::Colour;

/// How hard a full Drive pushes FET's curve.
pub const FET_DRIVE: f32 = 4.0;
/// How hard a full Warmth pushes Vari-Mu's curve.
pub const WARMTH_DRIVE: f32 = 3.0;
/// How far off centre Warmth sits, which is what gives it even harmonics.
pub const WARMTH_BIAS: f32 = 0.4;
/// Where the blocker on the added distortion turns over.
const DC_HZ: f32 = 10.0;
/// Below this a curve is a straight line, and is treated as one.
const LINEAR: f32 = 1e-4;

/// FET's curve: symmetric, so odd harmonics. `drive` is `0..=1`; zero is the
/// identity.
pub fn drive_shape(x: f32, drive: f32) -> f32 {
    let k = FET_DRIVE * drive;
    if k < LINEAR { x } else { (k * x).tanh() / k }
}

/// Vari-Mu's curve: off centre, so even harmonics too, with a slope of one at
/// zero. `warmth` is `0..=1`; zero is the identity.
pub fn warmth_shape(x: f32, warmth: f32) -> f32 {
    let k = WARMTH_DRIVE * warmth;
    if k < LINEAR {
        return x;
    }
    let centre = WARMTH_BIAS.tanh();
    ((k * x + WARMTH_BIAS).tanh() - centre) / (k * (1.0 - centre * centre))
}

/// One channel of an oversampled stage.
#[derive(Clone)]
pub(crate) struct Channel {
    oversampler: Oversampler,
    dc: Biquad,
}

impl Channel {
    pub fn new(sample_rate: f32) -> Self {
        let mut oversampler = Oversampler::new();
        oversampler.set_factor(Factor::Two);
        Self {
            oversampler,
            dc: Biquad::new(Coefficients::highpass(
                DC_HZ,
                std::f32::consts::FRAC_1_SQRT_2,
                2.0 * sample_rate,
            )),
        }
    }

    /// `input` with `gain` and the colour applied, mixed with itself by `mix`.
    pub fn process(&mut self, input: f32, gain: f32, colour: Colour, mix: f32) -> f32 {
        let dc = &mut self.dc;
        self.oversampler.process(input, |dry| {
            let wet = dry * gain;
            let shaped = match colour {
                Colour::None => wet,
                Colour::Drive(drive) => drive_shape(wet, drive),
                Colour::Warmth(warmth) => warmth_shape(wet, warmth),
            };
            let wet = wet + dc.process(shaped - wet);
            dry + mix * (wet - dry)
        })
    }

    pub fn reset(&mut self) {
        self.oversampler.reset();
        self.dc.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_the_identity_and_more_bends() {
        for x in [-0.9, -0.1, 0.0, 0.3, 0.8] {
            assert_eq!(drive_shape(x, 0.0), x);
            assert_eq!(warmth_shape(x, 0.0), x);
        }
        assert!(drive_shape(0.8, 1.0) < 0.8 * 0.8);
        // Off centre: the two halves bend by different amounts.
        assert!((warmth_shape(0.5, 1.0) + warmth_shape(-0.5, 1.0)).abs() > 0.05);
        // Slope one at zero, so quiet material keeps its level.
        assert!((warmth_shape(1e-3, 1.0) / 1e-3 - 1.0).abs() < 0.01);
    }
}
