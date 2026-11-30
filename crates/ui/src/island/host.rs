//! What an island's trees are rendered against: the bar's time, its marks
//! and images, the activity's tint, and a way back to the activity's source.

use std::{rc::Rc, sync::Arc};

use crownplugin_proto::UiEvent;
use crownplugin_render::{EventSink, ImageHandle, Resolver};
use crownplugin_view::Tone;
use crownui::prelude::{AnyView, Color, Cx, Signal};
use tokio::sync::mpsc::UnboundedSender;

use super::{app_color, images, marks};
use crate::{state::Bar, theme::IslandLook};
use crownbar_integrations::live::{Activity, Glyph, LiveCommand, Origin};

pub struct IslandHost {
    pub bar: Bar,
    pub activity: Arc<Activity>,
    pub compact: bool,
    pub commands: UnboundedSender<LiveCommand>,
}

impl IslandHost {
    /// The activity's tint, or white on a chip painted in its app's color,
    /// where the tint would not read.
    fn tint(&self) -> Color {
        if self.compact && app_color::of(&self.activity).is_some() {
            return IslandLook::ON_APP_COLOR;
        }
        let accent = self
            .activity
            .island
            .as_ref()
            .map_or(self.activity.accent, |island| island.tint);
        IslandLook::tint(accent)
    }
}

/// What the source of `activity` hears of `event`. A plugin answers its own
/// events; a button of the bar's own sources is the control at its node id,
/// and a scrubber's change is a seek.
pub fn command(activity: &Activity, event: UiEvent) -> Option<LiveCommand> {
    let key = &activity.key;
    if key.origin == Origin::Plugin {
        return Some(LiveCommand::event(key, event));
    }
    match event {
        UiEvent::Click(node) => activity
            .controls
            .get(usize::try_from(node.0).ok()?)
            .map(|&control| LiveCommand::control(key, control)),
        UiEvent::Change(_, fraction) => Some(LiveCommand::seek(key, fraction)),
        UiEvent::Toggle(..) | UiEvent::Select(..) => None,
    }
}

impl Resolver for IslandHost {
    fn events(&self) -> Option<EventSink> {
        let (activity, commands) = (self.activity.clone(), self.commands.clone());
        Some(Rc::new(move |event| {
            if let Some(command) = command(&activity, event) {
                let _ = commands.send(command);
            }
        }))
    }

    fn now(&self) -> Option<Signal<u64>> {
        Some(self.bar.now)
    }

    fn mark(&self, name: &str, tone: Tone, _cx: &mut Cx) -> Option<AnyView> {
        let glyph = Glyph::from_mark(name)?;
        Some(marks::mark(
            self.bar,
            glyph,
            tone,
            self.tint(),
            self.compact,
        ))
    }

    fn tint(&self) -> Option<Color> {
        Some(IslandHost::tint(self))
    }

    fn compact(&self) -> bool {
        self.compact
    }

    fn image(&self, src: &str, cx: &mut Cx) -> Option<ImageHandle> {
        images::load(cx, self.bar.images, src)
    }
}

#[cfg(test)]
mod tests {
    use crownplugin_proto::NodeId;

    use super::*;
    use crownbar_integrations::live::{ActivityKey, Control, Steer};

    fn activity(origin: Origin) -> Activity {
        let key = ActivityKey {
            origin,
            id: Arc::from("x"),
        };
        Activity::new(key, Glyph::Timer, "Timer").controls([Control::Pause, Control::Cancel])
    }

    #[test]
    fn a_built_in_button_is_its_control_and_a_scrubber_seeks() {
        let timer = activity(Origin::Timer);
        assert!(matches!(
            command(&timer, UiEvent::Click(NodeId(1))),
            Some(LiveCommand::Steer(
                Origin::Timer,
                Steer::Control(_, Control::Cancel)
            ))
        ));
        assert!(matches!(
            command(&timer, UiEvent::Change(NodeId(u32::MAX), 0.5)),
            Some(LiveCommand::Steer(Origin::Timer, Steer::Seek(_, fraction))) if fraction == 0.5
        ));
        assert!(command(&timer, UiEvent::Click(NodeId(9))).is_none());
    }

    #[test]
    fn a_plugin_answers_its_own_events() {
        let plugin = activity(Origin::Plugin);
        assert!(matches!(
            command(&plugin, UiEvent::Click(NodeId(0))),
            Some(LiveCommand::Steer(Origin::Plugin, Steer::Event(..)))
        ));
    }
}
