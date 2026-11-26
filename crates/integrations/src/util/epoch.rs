use std::{
    sync::OnceLock,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The monotonic instant matching wall-clock `millis` since the epoch.
pub fn instant_at(millis: u64) -> Instant {
    let now = Instant::now();
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let at = Duration::from_millis(millis);
    match at.checked_sub(wall) {
        Some(ahead) => now + ahead,
        None => now.checked_sub(wall - at).unwrap_or(now),
    }
}

/// The wall clock and the monotonic clock at one moment, read once for the
/// life of the bar, so one instant always maps to the same milliseconds.
fn anchor() -> (Instant, u64) {
    static ANCHOR: OnceLock<(Instant, u64)> = OnceLock::new();
    *ANCHOR.get_or_init(|| {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        (
            Instant::now(),
            u64::try_from(wall.as_millis()).unwrap_or(u64::MAX),
        )
    })
}

/// Milliseconds since the epoch at `instant`. The same instant always gives
/// the same value, so an activity stated again compares equal.
pub fn millis_at(instant: Instant) -> u64 {
    let (anchor, anchor_millis) = anchor();
    let millis = |span: Duration| u64::try_from(span.as_millis()).unwrap_or(u64::MAX);
    match instant.checked_duration_since(anchor) {
        Some(after) => anchor_millis.saturating_add(millis(after)),
        None => anchor_millis.saturating_sub(millis(anchor.duration_since(instant))),
    }
}

/// Milliseconds since the epoch now, on the same clock as [`millis_at`].
pub fn now_millis() -> u64 {
    millis_at(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instant_maps_to_the_same_millis_every_time() {
        let instant = Instant::now() + Duration::from_secs(90);
        assert_eq!(millis_at(instant), millis_at(instant));
        let earlier = instant - Duration::from_secs(30);
        assert_eq!(millis_at(instant) - millis_at(earlier), 30_000);
    }
}
