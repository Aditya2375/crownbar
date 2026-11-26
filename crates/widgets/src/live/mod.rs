//! One chip beside the clock per live activity.
//!
//! The bar holds [`MAX_CHIPS`] of these; chip `rank` shows whatever the
//! board seated there, and takes no room while nothing is. A chip is the
//! activity's island: its compact regions, or its minimal one when the bar is
//! crowded, on a black capsule. Clocks, rings and scrubbers follow the bar's
//! time by themselves, so a running activity costs no rebuild between its
//! updates.

mod popup;

use std::sync::Arc;

use crate::{AfterAction, BarWidget, PopupAction, PopupSpec, phone};
use crownbar_integrations::{
    Services,
    crownlink::Stream,
    live::{Activity, MAX_CHIPS, Presentation},
};

pub use popup::Target;

/// One accessible name per seat, so each chip can be told apart.
const NAMES: [&str; MAX_CHIPS] = ["live-1", "live-2", "live-3", "live-4"];

/// What a chip shows: its activity, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandFace {
    pub activity: Arc<Activity>,
    pub presentation: Presentation,
}

impl IslandFace {
    /// What decides whether the drawn island is still current: the island
    /// itself, which the board keeps in place while it is unchanged, and how
    /// it is shown.
    pub fn version(&self) -> (usize, Presentation) {
        let island = self
            .activity
            .island
            .as_ref()
            .map_or(0, |island| Arc::as_ptr(island) as usize);
        (island, self.presentation)
    }
}

pub struct LiveChip {
    rank: usize,
    face: Option<IslandFace>,
    targets: Vec<Option<Target>>,
}

impl LiveChip {
    pub fn new(rank: usize) -> Self {
        Self {
            rank,
            face: None,
            targets: Vec::new(),
        }
    }

    /// One chip for every seat the board has.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..NAMES.len()).map(Self::new)
    }
}

impl BarWidget for LiveChip {
    fn id(&self) -> &str {
        NAMES[self.rank]
    }

    fn sync(&mut self, services: &Services) -> bool {
        let live = services.live.read();
        let next = live.chip(self.rank).map(|activity| IslandFace {
            activity: activity.clone(),
            presentation: live.presentation(self.rank),
        });
        let same = match (&self.face, &next) {
            (Some(held), Some(next)) => {
                Arc::ptr_eq(&held.activity, &next.activity)
                    && held.presentation == next.presentation
            }
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        self.face = next;
        true
    }

    fn visible(&self) -> bool {
        self.face.is_some()
    }

    fn island(&self) -> Option<IslandFace> {
        self.face.clone()
    }

    fn popup(&mut self, services: &Services) -> Option<PopupSpec> {
        let face = self.face.as_ref()?;
        let phones = services.crownlink.read();
        let (spec, targets) = popup::panel(face, &phones.devices);
        self.targets = targets;
        Some(spec)
    }

    fn on_popup(&mut self, action: PopupAction, services: &Services) -> AfterAction {
        let target = self.targets.get(popup::row(action)).copied().flatten();
        if let (PopupAction::Activate { .. }, Some(Target::Webcam(id))) = (action, target) {
            phone::toggle(services, id, Stream::Camera);
        }
        AfterAction::Stay
    }
}
