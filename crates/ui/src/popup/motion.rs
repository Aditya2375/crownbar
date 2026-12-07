//! How a popup panel moves: out from behind its pill, between one panel and
//! the next, and back behind its pill.
//!
//! The panel starts as the shape of its pill, behind the pill. Its leading
//! edge, the one away from the bar, springs out first. A moment later the
//! shape grows to its full size, and it turns flat from a tilt that keeps its
//! trailing edge back toward the pill. The corners go from the pill's round
//! ends to the panel's radius, and the rows show when the shape is nearly in
//! place. A dismissal plays the same springs back, the size first.
//!
//! The springs, the delay and the tilt are fitted to a frame-by-frame
//! measurement of the reference recording (see the tests), then played
//! [`SPEED`] times as fast.
//!
//! A change from one panel to the next does not play any of that. The shape
//! travels to the bounds of the next panel while the two sets of rows
//! cross-fade inside it.
//!
//! The pill the shape comes out of travels too, rather than being cut to: a
//! change of panel while the shape is still coming out, or a pill clicked
//! while the shape is going back, carries on from where the shape is, at the
//! speed it has.

use kurbo::Rect;

use super::PANEL_RADIUS;
use crate::util::ease::smoothstep;
use crownbar_widgets::animation::{Spring, SpringProfile};

/// How many times faster than the reference recording the panel moves.
const SPEED: f32 = 1.5;

/// `profile` played [`SPEED`] times as fast, with the same curve.
const fn quickened(profile: SpringProfile) -> SpringProfile {
    SpringProfile {
        stiffness: profile.stiffness * SPEED * SPEED,
        damping: profile.damping * SPEED,
    }
}

/// The leading edge on the way out: damping ratio 0.74, a 1.6 % overshoot.
const OPEN_LEAD: SpringProfile = quickened(SpringProfile {
    stiffness: 85.6,
    damping: 13.7,
});
/// The size along the axis the panel opens on, on the way out.
const OPEN_LENGTH: SpringProfile = quickened(SpringProfile {
    stiffness: 144.0,
    damping: 20.2,
});
/// The size across that axis, on the way out: critically damped.
const OPEN_BREADTH: SpringProfile = quickened(SpringProfile {
    stiffness: 232.6,
    damping: 30.5,
});
const CLOSE_LEAD: SpringProfile = quickened(SpringProfile {
    stiffness: 64.0,
    damping: 12.5,
});
const CLOSE_LENGTH: SpringProfile = quickened(SpringProfile {
    stiffness: 203.1,
    damping: 28.5,
});
const CLOSE_BREADTH: SpringProfile = quickened(SpringProfile {
    stiffness: 210.2,
    damping: 26.1,
});
/// How long the size waits for the leading edge on the way out, in seconds.
const GROWTH_DELAY: f32 = 0.1 / SPEED;
/// Distance from the eye to the panel, in resting panel heights. In the
/// reference the far edge narrows in step with the growth still to come, which
/// at this distance is a turn whose sine is this times that growth.
const PERSPECTIVE_DEPTH: f64 = 0.75;
/// The panel is solid once its leading edge is this far out of the pill.
const BODY_FADE: f64 = 0.15;
/// The rows fade in over this part of the growth.
const ROWS_FADE: (f64, f64) = (0.72, 0.96);
/// The glass (blur and translucency) comes in over this part of the growth,
/// when the tilt is less than 9 degrees. The compositor blurs a flat rounded
/// rectangle, which a strongly tilted panel does not cover.
const GLASS_FADE: (f64, f64) = (0.8, 1.0);
/// Below this the panel is gone: nothing drawn, no input region, no material.
const HIDDEN: f32 = 0.001;
/// The resting shape's edges are in px: closer than this to their target is
/// no visible change.
const EDGE_TOLERANCE: f32 = 0.05;

/// Which way a panel opens out of the bar: down from a bar along the top of
/// the screen, up from one along the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    Down,
    Up,
}

/// What a frame of the animation works out to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    /// The shape in surface px, before the tilt.
    pub bounds: Rect,
    /// Where the shape rests, which the rows are laid out for.
    pub resting: Rect,
    pub radius: f64,
    /// The turn about the horizontal axis, in degrees.
    pub pitch: f64,
    /// Distance from the eye the turn is seen from, in px.
    pub perspective: f64,
    /// Where the far side converges, as a fraction of the width: the centre of
    /// the pill.
    pub vanishing_x: f64,
    /// Opacity of the shape.
    pub alpha: f32,
    /// Opacity of the rows.
    pub rows: f32,
    /// How much of the glass is in: 0 is an opaque body without blur.
    pub glass: f32,
}

impl Frame {
    /// How much the rows are scaled along each axis to fill the shape, from
    /// its top-left corner.
    pub fn scale(&self) -> (f64, f64) {
        let ratio = |now: f64, resting: f64| if resting > 0.0 { now / resting } else { 1.0 };
        (
            ratio(self.bounds.width(), self.resting.width()),
            ratio(self.bounds.height(), self.resting.height()),
        )
    }
}

/// The springs behind one popup surface. Each runs from 0, the pill, to 1,
/// the panel at rest.
pub struct PanelMotion {
    /// The leading edge.
    lead: Spring,
    /// The size along the axis the panel opens on.
    length: Spring,
    /// The size across it.
    breadth: Spring,
    /// Time left before the size follows the leading edge out.
    growth_delay: f32,
    /// The resting shape's four edges, so a panel of another size is
    /// travelled to rather than cut to.
    edges: [Spring; 4],
    /// The four edges of the pill the shape comes out of and goes back into,
    /// so a change of pill mid-way is travelled to rather than cut to.
    source: [Spring; 4],
    /// Whether the next [`aim`](Self::aim) lands outright. A shape with
    /// nothing on screen has nothing to travel from.
    unplaced: bool,
}

impl PanelMotion {
    pub const fn new() -> Self {
        Self {
            lead: Spring::with_profile(0.0, OPEN_LEAD),
            length: Spring::with_profile(0.0, OPEN_LENGTH),
            breadth: Spring::with_profile(0.0, OPEN_BREADTH),
            growth_delay: 0.0,
            edges: [Spring::with_profile(0.0, SpringProfile::SNAPPY); 4],
            source: [Spring::with_profile(0.0, SpringProfile::SNAPPY); 4],
            unplaced: true,
        }
    }

    /// Bring the panel out from behind its pill. `replacing` is whether
    /// another panel is up; then the shape travels and its springs carry on.
    ///
    /// A shape still on screen, on its way back, turns around from where it
    /// is with the speed it has. Its size waits for the leading edge only for
    /// the part of the way the edge has still to come out.
    pub fn open(&mut self, replacing: bool) {
        if replacing {
            return;
        }
        if self.invisible() {
            self.unplaced = true;
        }
        self.lead.set_profile(OPEN_LEAD);
        self.length.set_profile(OPEN_LENGTH);
        self.breadth.set_profile(OPEN_BREADTH);
        self.lead.set_target(1.0);
        let still_inside = (1.0 - self.lead.position).clamp(0.0, 1.0);
        self.growth_delay = GROWTH_DELAY * still_inside;
        if self.growth_delay <= 0.0 {
            self.grow();
        }
    }

    pub fn close(&mut self) {
        self.growth_delay = 0.0;
        for (spring, profile) in self
            .progress()
            .zip([CLOSE_LEAD, CLOSE_LENGTH, CLOSE_BREADTH])
        {
            spring.set_profile(profile);
            spring.set_target(0.0);
        }
    }

    fn progress(&mut self) -> impl Iterator<Item = &mut Spring> {
        [&mut self.lead, &mut self.length, &mut self.breadth].into_iter()
    }

    fn grow(&mut self) {
        self.length.set_target(1.0);
        self.breadth.set_target(1.0);
    }

    /// Put the pill the shape comes out of at `pill` outright, for a shape
    /// that is not on screen yet. The next [`aim`](Self::aim) lands outright
    /// too, since the surface may still move the bar before the shape shows.
    pub fn place(&mut self, pill: Rect) {
        land(&mut self.source, pill);
        self.unplaced = true;
    }

    /// Aim the shape at the pill it comes out of, `source`, and at the bounds
    /// it rests at, `resting`.
    pub fn aim(&mut self, source: Rect, resting: Rect) {
        if self.unplaced {
            land(&mut self.source, source);
            land(&mut self.edges, resting);
            self.unplaced = false;
            return;
        }
        retarget(&mut self.source, source);
        retarget(&mut self.edges, resting);
    }

    /// Moves every spring `dt` seconds on. Returns whether any is still in
    /// flight.
    pub fn step(&mut self, dt: f32) -> bool {
        let growing = self.growth_delay > 0.0;
        let sizing = if growing && dt >= self.growth_delay {
            let waited = std::mem::take(&mut self.growth_delay);
            let before = self.step_size(waited);
            self.grow();
            self.step_size(dt - waited) | before
        } else {
            if growing {
                self.growth_delay -= dt;
            }
            self.step_size(dt)
        };
        let leading = advance(&mut self.lead, dt, Spring::at_rest);
        let travelling = self
            .edges
            .iter_mut()
            .chain(self.source.iter_mut())
            .fold(false, |busy, edge| {
                busy | advance(edge, dt, |edge| edge.at_rest_within(EDGE_TOLERANCE))
            });
        growing | sizing | leading | travelling
    }

    fn step_size(&mut self, dt: f32) -> bool {
        let length = advance(&mut self.length, dt, Spring::at_rest);
        advance(&mut self.breadth, dt, Spring::at_rest) | length
    }

    /// Nothing on screen and nothing on its way there.
    pub fn invisible(&self) -> bool {
        self.lead.position <= HIDDEN
            && self.growth_delay <= 0.0
            && [&self.lead, &self.length, &self.breadth]
                .iter()
                .all(|spring| spring.at_rest())
    }

    /// Resolve this frame of the panel.
    pub fn frame(&self, opening: Opening) -> Frame {
        let resting = rect_of(&self.edges);
        let pill = rect_of(&self.source);
        let [lead, length, breadth] =
            [&self.lead, &self.length, &self.breadth].map(|spring| f64::from(spring.position));
        let height = lerp(pill.height(), resting.height(), length);
        let (y0, y1) = match opening {
            Opening::Down => {
                let leading = lerp(pill.y1, resting.y1, lead);
                (leading - height, leading)
            }
            Opening::Up => {
                let leading = lerp(pill.y0, resting.y0, lead);
                (leading, leading + height)
            }
        };
        let bounds = Rect::new(
            lerp(pill.x0, resting.x0, breadth),
            y0,
            lerp(pill.x1, resting.x1, breadth),
            y1,
        )
        .abs();
        let pill_radius = pill.width().min(pill.height()) / 2.0;
        let radius = lerp(pill_radius, f64::from(PANEL_RADIUS), length)
            .min(bounds.width().min(bounds.height()) / 2.0)
            .max(0.0);
        let turn = ((1.0 - length) * PERSPECTIVE_DEPTH)
            .clamp(-1.0, 1.0)
            .asin()
            .to_degrees();
        Frame {
            bounds,
            resting,
            radius,
            pitch: match opening {
                Opening::Down => turn,
                Opening::Up => -turn,
            },
            perspective: PERSPECTIVE_DEPTH * resting.height(),
            vanishing_x: (pill.center().x - bounds.x0) / bounds.width().max(1.0),
            alpha: fade(lead, (0.0, BODY_FADE)),
            rows: fade(length, ROWS_FADE),
            glass: fade(length, GLASS_FADE),
        }
    }
}

fn rect_of(edges: &[Spring; 4]) -> Rect {
    let [x0, y0, x1, y1] = edges.map(|edge| f64::from(edge.position));
    Rect::new(x0, y0, x1, y1)
}

fn edges_of(rect: Rect) -> [f32; 4] {
    [rect.x0, rect.y0, rect.x1, rect.y1].map(|edge| edge as f32)
}

fn land(edges: &mut [Spring; 4], rect: Rect) {
    for (edge, value) in edges.iter_mut().zip(edges_of(rect)) {
        edge.set_target(value);
        edge.snap_to_target();
    }
}

fn retarget(edges: &mut [Spring; 4], rect: Rect) {
    for (edge, value) in edges.iter_mut().zip(edges_of(rect)) {
        edge.set_target(value);
    }
}

/// Steps `spring` unless it is at rest, and lands it once it is. Returns
/// whether it moved.
fn advance(spring: &mut Spring, dt: f32, at_rest: impl Fn(&Spring) -> bool) -> bool {
    if at_rest(spring) {
        spring.snap_to_target();
        return false;
    }
    spring.step(dt);
    if at_rest(spring) {
        spring.snap_to_target();
    }
    true
}

fn lerp(from: f64, to: f64, progress: f64) -> f64 {
    from + (to - from) * progress
}

fn fade(progress: f64, (from, to): (f64, f64)) -> f32 {
    smoothstep(((progress - from) / (to - from)) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 144.0;
    const PILL: Rect = Rect::new(380.0, 4.0, 420.0, 32.0);
    const FIRST: Rect = Rect::new(230.0, 40.0, 570.0, 340.0);
    const SECOND: Rect = Rect::new(400.0, 40.0, 740.0, 420.0);
    /// A pill at the far end of the bar, and the panel that hangs from it.
    const FAR_PILL: Rect = Rect::new(1980.0, 4.0, 2020.0, 32.0);
    const FAR: Rect = Rect::new(1830.0, 40.0, 2170.0, 260.0);
    /// How much faster an edge may move in the frame after a change than in
    /// the frame before it, in px: a frame of acceleration, where a cut to
    /// another pill is a jump of hundreds.
    const ACCELERATION: f64 = 20.0;
    /// The reference recording's frame rate.
    const REFERENCE_FPS: f32 = 30_000.0 / 1001.0;
    /// Frames from the click to the first frame the reference moved in, on
    /// the way out and on the way back.
    const OPEN_LATENCY: f32 = 0.75;
    const CLOSE_LATENCY: f32 = -0.25;

    /// Measured from the reference, one value per frame after the click: how
    /// far its leading edge had travelled and how far it had grown.
    const REFERENCE_LEAD: [f64; 19] = [
        0.05, 0.08, 0.17, 0.28, 0.36, 0.51, 0.65, 0.78, 0.87, 0.93, 0.976, 1.0, 1.012, 1.016,
        1.016, 1.012, 1.008, 1.004, 1.0,
    ];
    const REFERENCE_LENGTH: [f64; 19] = [
        0.0, 0.0, 0.026, 0.077, 0.121, 0.210, 0.360, 0.533, 0.662, 0.765, 0.849, 0.908, 0.949,
        0.974, 0.993, 1.0, 1.004, 1.004, 1.0,
    ];
    const REFERENCE_CLOSE_LEAD: [f64; 15] = [
        0.026, 0.094, 0.218, 0.342, 0.451, 0.545, 0.635, 0.722, 0.801, 0.861, 0.910, 0.944, 0.966,
        0.992, 1.0,
    ];

    fn opened() -> PanelMotion {
        let mut motion = PanelMotion::new();
        motion.open(false);
        motion.aim(PILL, FIRST);
        motion
    }

    fn shown() -> PanelMotion {
        let mut motion = opened();
        settle(&mut motion);
        motion
    }

    fn settle(motion: &mut PanelMotion) {
        for _ in 0..2000 {
            if !motion.step(FRAME) {
                break;
            }
        }
    }

    /// Steps `motion` to each reference frame in turn, played [`SPEED`] times
    /// as fast, and reads `progress` there.
    fn sampled(
        motion: &mut PanelMotion,
        latency: f32,
        frames: usize,
        progress: impl Fn(&PanelMotion) -> f64,
    ) -> Vec<f64> {
        let step = FRAME / SPEED;
        let mut elapsed = 0.0;
        (1..=frames)
            .map(|frame| {
                let due = (frame as f32 - latency) / REFERENCE_FPS / SPEED;
                while elapsed + step <= due {
                    motion.step(step);
                    elapsed += step;
                }
                progress(motion)
            })
            .collect()
    }

    fn worst_error(sampled: &[f64], reference: &[f64]) -> f64 {
        sampled
            .iter()
            .zip(reference)
            .map(|(sampled, reference)| (sampled - reference).abs())
            .fold(0.0, f64::max)
    }

    fn bounds(motion: &PanelMotion) -> Rect {
        motion.frame(Opening::Down).bounds
    }

    fn largest_edge_move(from: Rect, to: Rect) -> f64 {
        [
            to.x0 - from.x0,
            to.y0 - from.y0,
            to.x1 - from.x1,
            to.y1 - from.y1,
        ]
        .into_iter()
        .map(f64::abs)
        .fold(0.0, f64::max)
    }

    /// How far the shape's edges moved in the frame before `change`, at it,
    /// and in the frame after it.
    fn moves_around(motion: &mut PanelMotion, change: impl FnOnce(&mut PanelMotion)) -> [f64; 3] {
        let earlier = bounds(motion);
        motion.step(FRAME);
        let before = bounds(motion);
        change(motion);
        let at = bounds(motion);
        motion.step(FRAME);
        let after = bounds(motion);
        [
            largest_edge_move(earlier, before),
            largest_edge_move(before, at),
            largest_edge_move(at, after),
        ]
    }

    #[test]
    fn it_starts_as_its_pill_behind_it() {
        let birth = opened().frame(Opening::Down);
        assert_eq!(birth.bounds, PILL);
        assert_eq!(birth.radius, PILL.height() / 2.0);
        assert_eq!((birth.alpha, birth.rows, birth.glass), (0.0, 0.0, 0.0));
    }

    #[test]
    fn it_opens_like_the_reference() {
        let mut motion = opened();
        let lead = sampled(&mut motion, OPEN_LATENCY, REFERENCE_LEAD.len(), |motion| {
            f64::from(motion.lead.position)
        });
        assert!(
            worst_error(&lead, &REFERENCE_LEAD) < 0.09,
            "leading edge {lead:.3?}"
        );
        let mut motion = opened();
        let length = sampled(
            &mut motion,
            OPEN_LATENCY,
            REFERENCE_LENGTH.len(),
            |motion| f64::from(motion.length.position),
        );
        assert!(
            worst_error(&length, &REFERENCE_LENGTH) < 0.09,
            "growth {length:.3?}"
        );
    }

    #[test]
    fn it_closes_like_the_reference() {
        let mut motion = shown();
        motion.close();
        let travelled = sampled(
            &mut motion,
            CLOSE_LATENCY,
            REFERENCE_CLOSE_LEAD.len(),
            |motion| 1.0 - f64::from(motion.lead.position),
        );
        assert!(
            worst_error(&travelled, &REFERENCE_CLOSE_LEAD) < 0.06,
            "leading edge {travelled:.3?}"
        );
    }

    #[test]
    fn it_leaves_its_pill_before_it_grows() {
        let mut motion = opened();
        for _ in 0..(GROWTH_DELAY / FRAME) as usize {
            motion.step(FRAME);
        }
        let early = motion.frame(Opening::Down);
        assert!(
            early.bounds.y1 > PILL.y1 + 1.0,
            "still at the pill: {early:?}"
        );
        assert!(
            (early.bounds.height() - PILL.height()).abs() < 1.0,
            "grew before it left: {early:?}"
        );
    }

    #[test]
    fn it_turns_flat_from_its_far_side_tilted_back() {
        let mut motion = opened();
        let mut pitches = Vec::new();
        for _ in 0..2000 {
            pitches.push(motion.frame(Opening::Down).pitch);
            if !motion.step(FRAME) {
                break;
            }
        }
        assert!(pitches[0] > 45.0, "started at {}", pitches[0]);
        assert!(pitches.last().is_some_and(|pitch| pitch.abs() < 0.1));
        let up = opened().frame(Opening::Up).pitch;
        assert!(up < -45.0, "a panel opening up turned the other way: {up}");
    }

    #[test]
    fn its_corners_go_from_the_pill_to_the_panel() {
        let mut motion = opened();
        let mut radii = Vec::new();
        for _ in 0..2000 {
            radii.push(motion.frame(Opening::Down).radius);
            if !motion.step(FRAME) {
                break;
            }
        }
        assert_eq!(radii[0], PILL.height() / 2.0);
        assert!(
            radii
                .last()
                .is_some_and(|radius| (radius - f64::from(PANEL_RADIUS)).abs() < 0.1)
        );
    }

    #[test]
    fn the_rows_show_only_when_the_shape_is_nearly_in_place() {
        let mut motion = opened();
        for _ in 0..2000 {
            let frame = motion.frame(Opening::Down);
            if motion.length.position < 0.7 {
                assert_eq!(frame.rows, 0.0, "rows showed at {}", motion.length.position);
            }
            if !motion.step(FRAME) {
                break;
            }
        }
        assert_eq!(motion.frame(Opening::Down).rows, 1.0);
    }

    #[test]
    fn switching_panels_travels_to_the_new_bounds_flat() {
        let mut motion = shown();
        motion.open(true);
        motion.aim(PILL, SECOND);
        motion.step(FRAME);
        let midway = motion.frame(Opening::Down);
        assert!(
            midway.bounds.x0 > FIRST.x0 && midway.bounds.x0 < SECOND.x0,
            "jumped to {:?}",
            midway.bounds
        );
        assert_eq!((midway.alpha, midway.rows), (1.0, 1.0));
        assert!(midway.pitch.abs() < 0.1);
        settle(&mut motion);
        assert!((motion.frame(Opening::Down).bounds.height() - SECOND.height()).abs() < 1.0);
    }

    #[test]
    fn switching_panels_stops_once_the_edges_are_in_place() {
        let mut motion = shown();
        motion.open(true);
        motion.aim(PILL, SECOND);
        let frames = (0..2000).take_while(|_| motion.step(FRAME)).count();
        assert!(frames < 100, "still moving after {frames} frames");
        assert_eq!(motion.frame(Opening::Down).resting, SECOND);
    }

    #[test]
    fn a_dismissal_goes_back_behind_its_pill() {
        let mut motion = shown();
        motion.close();
        settle(&mut motion);
        assert!(motion.invisible());
        let gone = motion.frame(Opening::Down);
        assert_eq!(gone.alpha, 0.0);
        assert!(
            (gone.bounds.center() - PILL.center()).hypot() < 1.0,
            "ended at {:?}",
            gone.bounds
        );
    }

    #[test]
    fn a_panel_at_rest_is_not_deformed() {
        let settled = shown().frame(Opening::Down);
        assert!(
            (settled.bounds.x0 - FIRST.x0).abs() < 0.1
                && (settled.bounds.y0 - FIRST.y0).abs() < 0.1
                && (settled.bounds.x1 - FIRST.x1).abs() < 0.1
                && (settled.bounds.y1 - FIRST.y1).abs() < 0.1,
            "settled at {settled:?}"
        );
        assert!(settled.pitch.abs() < 0.1);
        assert_eq!(
            (settled.alpha, settled.rows, settled.glass),
            (1.0, 1.0, 1.0)
        );
    }

    #[test]
    fn switching_mid_way_out_to_a_far_pill_carries_on_from_where_it_is() {
        let mut motion = opened();
        for _ in 0..10 {
            motion.step(FRAME);
        }
        let [before, at, after] = moves_around(&mut motion, |motion| {
            motion.open(true);
            motion.aim(FAR_PILL, FAR);
        });
        assert_eq!(at, 0.0, "cut to the far pill");
        assert!(
            after < before + ACCELERATION,
            "moved {before} px, then {after} px"
        );
        settle(&mut motion);
        let settled = motion.frame(Opening::Down);
        assert_eq!(settled.resting, FAR);
        assert!(largest_edge_move(settled.bounds, FAR) < 0.1, "{settled:?}");
        motion.close();
        settle(&mut motion);
        assert!(
            (bounds(&motion).center() - FAR_PILL.center()).hypot() < 1.0,
            "went back into {:?}",
            bounds(&motion)
        );
    }

    #[test]
    fn a_dismissal_turned_around_carries_on_from_where_it_is() {
        for (pill, resting) in [(PILL, FIRST), (FAR_PILL, FAR)] {
            let mut motion = shown();
            motion.close();
            for _ in 0..12 {
                motion.step(FRAME);
            }
            let lead_velocity = motion.lead.velocity;
            let [before, at, after] = moves_around(&mut motion, |motion| {
                motion.open(false);
                motion.aim(pill, resting);
            });
            assert_eq!(at, 0.0, "cut on the way back to {pill:?}");
            assert!(
                after < before + ACCELERATION,
                "moved {before} px, then {after} px"
            );
            assert_ne!(lead_velocity, 0.0);
            settle(&mut motion);
            let settled = motion.frame(Opening::Down);
            assert_eq!(settled.resting, resting);
            assert!(
                largest_edge_move(settled.bounds, resting) < 0.1,
                "{settled:?}"
            );
            assert_eq!((settled.alpha, settled.rows), (1.0, 1.0));
        }
    }

    #[test]
    fn turning_around_keeps_the_speed_of_the_leading_edge() {
        let mut motion = shown();
        motion.close();
        for _ in 0..12 {
            motion.step(FRAME);
        }
        let (position, velocity) = (motion.lead.position, motion.lead.velocity);
        motion.open(false);
        assert_eq!(
            (motion.lead.position, motion.lead.velocity),
            (position, velocity)
        );
        assert!(motion.growth_delay < GROWTH_DELAY);
    }

    #[test]
    fn growth_takes_only_the_part_of_a_frame_after_its_delay() {
        let late = 0.02;
        let mut whole = opened();
        whole.step(GROWTH_DELAY + late);
        let mut split = opened();
        split.step(GROWTH_DELAY);
        split.step(late);
        assert!((whole.length.position - split.length.position).abs() < 1e-4);
        assert!((whole.lead.position - split.lead.position).abs() < 1e-4);
        assert!(whole.length.position > 0.0);
    }

    #[test]
    fn a_dropped_frame_keeps_the_panel_on_its_path() {
        let mut smooth = opened();
        for _ in 0..30 {
            smooth.step(FRAME);
        }
        let mut dropped = opened();
        for _ in 0..5 {
            dropped.step(FRAME);
        }
        dropped.step(25.0 * FRAME);
        assert!(largest_edge_move(bounds(&smooth), bounds(&dropped)) < 0.5);
    }
}
