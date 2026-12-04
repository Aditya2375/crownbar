//! Easing curves, for the ramps that are shaped rather than sprung.

/// Hermite smoothstep: flat at both ends, steepest in the middle.
pub fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
