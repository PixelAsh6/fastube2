// Transition mixer: gain curves and the callback-side state machine blending source A
// (outgoing) with source B (incoming).
//
// Styles (user-locked 2026-12-13): Gapless baseline (no fade, source switch at the drained
// boundary), EqualPower + Linear crossfade over one 0-12 s slider, SmartFade (one-pole lowpass
// sweep on the outgoing source), and the SmartSwitch modifier (start the fade where the music
// actually ends - the anchor comes from smart::tail_anchor). Default out of the box:
// SmartSwitch ON with EqualPower 8 s. A slider change applies to the NEXT transition only.

/// Transition style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Gapless,
    EqualPower,
    Linear,
    SmartFade,
}

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub style: Style,
    /// Crossfade length in seconds (0-12, clamped; ignored for Gapless).
    pub seconds: f64,
    /// SmartSwitch modifier: fade starts at the audible end anchor, not duration minus secs.
    pub smart_switch: bool,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            style: Style::EqualPower,
            seconds: 8.0,
            smart_switch: true,
        }
    }
}

impl Transition {
    pub fn new(style: Style, seconds: f64, smart_switch: bool) -> Self {
        Self {
            style,
            seconds: seconds.clamp(0.0, 12.0),
            smart_switch,
        }
    }
}

/// Equal-power gains: sum of powers stays constant, so perceived loudness holds.
/// t in [0, 1] (0 = all A, 1 = all B).
pub fn equal_power_gains(t: f64) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let half_pi = std::f64::consts::FRAC_PI_2;
    ((t * half_pi).sin() as f32, (t * half_pi).cos() as f32)
}

/// Linear gains: amplitude crossfades; -3 dB dip mid-fade (that is why equal-power is default).
pub fn linear_gains(t: f64) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    ((1.0 - t) as f32, t as f32)
}

/// One-pole lowpass coefficient sweep for SmartFade: the outgoing source is filtered from
/// `start_coef` down toward `end_coef` as t goes 0 -> 1, plus a gain fade to zero. Sweep, not
/// silence: the sound thins out (filter sweep) rather than just getting quieter.
#[derive(Clone, Copy, Debug)]
pub struct SmartFadeState {
    /// Current filter state (last output sample, per channel - callers keep one per channel).
    pub z: f32,
    /// Start coefficient (bright, near 1.0 = open lowpass).
    pub start_coef: f32,
    /// End coefficient (dark, near 0.0 = closed lowpass).
    pub end_coef: f32,
}

impl SmartFadeState {
    pub fn new(start_coef: f32, end_coef: f32) -> Self {
        Self {
            z: 0.0,
            start_coef,
            end_coef,
        }
    }

    /// Processes one sample at fade position t (0..1), returning the filtered sample.
    #[inline]
    pub fn process(&mut self, x: f32, t: f64) -> f32 {
        let t = t.clamp(0.0, 1.0) as f32;
        let coef = self.start_coef + (self.end_coef - self.start_coef) * t;
        self.z += coef * (x - self.z);
        // Loudness dips with the sweep so the source actually leaves the mix.
        let g = linear_gains(t as f64).0;
        self.z * g
    }
}

/// Mixes one output frame from the two sources' samples given fade progress.
#[inline]
pub fn blend_frame(a: f32, b: f32, t: f64, style: Style, smart: &mut SmartFadeState) -> f32 {
    match style {
        Style::Gapless => b, // hard switch at the boundary; t is unused
        Style::EqualPower => {
            let (gi, go) = equal_power_gains(t);
            a * go + b * gi
        }
        Style::Linear => {
            let (gi, go) = linear_gains(t);
            a * go + b * gi
        }
        Style::SmartFade => smart.process(a, t) + b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_power_holds_total_power() {
        // sum of squares ~ 1 at every point (within float noise).
        for i in 0..=100 {
            let t = i as f64 / 100.0;
            let (gi, go) = equal_power_gains(t);
            let power = (gi * gi + go * go) as f64;
            assert!((power - 1.0).abs() < 1e-4, "t={t} power={power}");
        }
        let (g0, _) = equal_power_gains(0.0);
        let (_, g1) = equal_power_gains(1.0);
        assert!((g0 - 0.0).abs() < 1e-6);
        assert!((g1 - 0.0).abs() < 1e-6);
    }

    #[test]
    fn linear_hits_endpoints_and_midpoint() {
        let (gi, go) = linear_gains(0.5);
        assert!((gi - 0.5).abs() < 1e-6 && (go - 0.5).abs() < 1e-6);
        let (gi0, _) = linear_gains(0.0);
        let (_, g1) = linear_gains(1.0);
        assert!(gi0 > 0.999 && g1 > 0.999);
    }

    #[test]
    fn transition_clamps_seconds() {
        let tr = Transition::new(Style::Linear, 99.0, false);
        assert!((tr.seconds - 12.0).abs() < 1e-9);
        let tr = Transition::new(Style::Linear, -3.0, false);
        assert!((tr.seconds - 0.0).abs() < 1e-9);
    }

    #[test]
    fn smart_fade_sweeps_toward_dark_and_silent() {
        let mut s = SmartFadeState::new(0.95, 0.02);
        let mut first = 0.0;
        let mut last = 0.0;
        for i in 0..100 {
            let t = i as f64 / 99.0;
            let y = s.process(1.0, t);
            if i == 0 {
                first = y;
            }
            last = y;
        }
        // Early: bright and loud; late: dark and near-silent.
        assert!(first > 0.5, "first={first}");
        assert!(last.abs() < 0.05, "last={last}");
    }

    #[test]
    fn blend_is_clean_at_boundaries() {
        let mut smart = SmartFadeState::new(1.0, 0.0);
        // t=0 equal-power: all A. t=1: all B.
        let a = blend_frame(1.0, 0.25, 0.0, Style::EqualPower, &mut smart);
        let b = blend_frame(1.0, 0.25, 1.0, Style::EqualPower, &mut smart);
        assert!((a - 1.0).abs() < 1e-4);
        assert!((b - 0.25).abs() < 1e-4);
        // Gapless ignores A entirely.
        let g = blend_frame(1.0, 0.25, 0.5, Style::Gapless, &mut smart);
        assert!((g - 0.25).abs() < 1e-6);
    }
}
