//! Spring-driven scalar interpolation. A damped harmonic oscillator per value,
//! solved in closed form by crownui's motion, so a step of any length — a
//! dropped frame, a stall — lands where the spring would really be.
//!
//! Each animated value carries its own position + velocity, a target, and the
//! [`SpringProfile`] that decides how it gets there. Step the value with
//! [`Spring::step`] when the frame ticks; check [`Spring::at_rest`] to know
//! when to stop requesting frames.
//!
//! The same profiles drive the transitions crownui runs on its render thread
//! (a pill's hover wash, rows cross-fading), through [`SpringProfile::curve`].

use std::time::Duration;

use crownui::ext::Animation;

/// Settle thresholds.
const EPSILON_POS: f32 = 0.0005;
const EPSILON_VEL: f32 = 0.01;

/// Stiffness and damping, as a named feel.
///
/// Damping is spelled out rather than derived because `sqrt` is not const; the
/// ratio each one works out to is in its doc comment, since that — not the
/// absolute number — is what decides whether a value overshoots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringProfile {
    pub stiffness: f32,
    pub damping: f32,
}

impl SpringProfile {
    /// The profile as crownui describes a spring: by its period and how much
    /// of critical damping it has, rather than by stiffness and damping.
    pub fn curve(self) -> crownui::prelude::Spring {
        let natural = self.stiffness.sqrt();
        crownui::prelude::Spring::new(
            std::f32::consts::TAU / natural,
            self.damping / (2.0 * natural),
        )
    }

    /// Critically damped, settles in roughly 200 ms. What a toggle, a slider
    /// or a hover wash wants: no overshoot, no delay.
    pub const SNAPPY: Self = Self {
        stiffness: 320.0,
        damping: 35.78,
    };
    /// Ratio 1.1 and stiff: a fall that is over before it can bounce, which is
    /// what a thing being put away does and a thing being taken out does not.
    pub const DROP: Self = Self {
        stiffness: 420.0,
        damping: 45.1,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub position: f32,
    pub velocity: f32,
    pub target: f32,
    pub profile: SpringProfile,
}

impl Spring {
    pub const fn new(value: f32) -> Self {
        Self::with_profile(value, SpringProfile::SNAPPY)
    }

    pub const fn with_profile(value: f32, profile: SpringProfile) -> Self {
        Self {
            position: value,
            velocity: 0.0,
            target: value,
            profile,
        }
    }

    /// Returns whether the target actually moved — what a caller uses to
    /// decide a repaint is due.
    pub fn set_target(&mut self, target: f32) -> bool {
        let moved = self.target != target;
        self.target = target;
        moved
    }

    pub fn set_profile(&mut self, profile: SpringProfile) {
        self.profile = profile;
    }

    /// Throw the value at its target with a starting velocity. A spring
    /// released from rest covers a few percent of its travel in the first
    /// frame, which reads as a hesitation; a hand that pushes something away
    /// has already let go of it by then.
    pub fn nudge(&mut self, velocity: f32) {
        self.velocity = velocity;
    }

    /// Move the spring `dt` seconds along its trajectory, however long that
    /// is. A spring that settles on the way lands on its target exactly.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() {
            self.snap_to_target();
            return;
        }
        let elapsed = Duration::try_from_secs_f32(dt.max(0.0)).unwrap_or(Duration::MAX);
        let sample = Animation::new(
            self.position,
            self.target,
            self.velocity,
            Duration::ZERO,
            self.profile.curve().into(),
        )
        .sample(elapsed);
        self.position = sample.value;
        self.velocity = sample.velocity;
    }

    pub fn at_rest(&self) -> bool {
        self.at_rest_within(EPSILON_POS)
    }

    /// At rest for a value whose smallest visible change is `tolerance`, such
    /// as a fraction of a pixel for a value measured in pixels.
    pub fn at_rest_within(&self, tolerance: f32) -> bool {
        (self.position - self.target).abs() < tolerance
            && self.velocity.abs() < tolerance * (EPSILON_VEL / EPSILON_POS)
    }

    pub fn snap_to_target(&mut self) {
        self.position = self.target;
        self.velocity = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thrown() -> Spring {
        let mut spring = Spring::new(0.0);
        spring.set_target(1.0);
        spring.nudge(3.0);
        spring
    }

    #[test]
    fn one_long_step_lands_where_many_short_ones_do() {
        let mut long = thrown();
        long.step(0.1);
        let mut short = thrown();
        for _ in 0..10 {
            short.step(0.01);
        }
        assert!((long.position - short.position).abs() < 1e-4);
        assert!((long.velocity - short.velocity).abs() < 1e-3);
    }

    #[test]
    fn a_dropped_frame_keeps_the_trajectory() {
        let mut stalled = thrown();
        stalled.step(0.08);
        let mut smooth = thrown();
        for _ in 0..5 {
            smooth.step(0.016);
        }
        assert!((stalled.position - smooth.position).abs() < 1e-4);
    }

    #[test]
    fn a_stall_settles_exactly_on_the_target() {
        let mut spring = thrown();
        spring.step(10.0);
        assert_eq!((spring.position, spring.velocity), (1.0, 0.0));
        assert!(spring.at_rest());
    }
}
