//! Plugins' live activities, as crownplugind sends them: each one a chip
//! whose island the plugin drew, and whose events go back to the plugin
//! against the revision they were made on.

use std::{convert::Infallible, sync::Arc};

use crownplugin_proto::{RemoteActivity, UiEvent};

use crate::{
    bus::Tap,
    live::{Activity, Feed, Glyph, LiveSource, Origin, Signal, Steer, island::Island},
    plugins::{PluginsCommand, PluginsState},
};

pub struct PluginSource {
    tap: Tap<PluginsState, PluginsCommand>,
}

impl PluginSource {
    pub fn new(tap: Tap<PluginsState, PluginsCommand>) -> Self {
        Self { tap }
    }
}

/// An activity's id on the board: its plugin and its own id.
fn board_id(remote: &RemoteActivity) -> Arc<str> {
    Arc::from(format!("{}/{}", remote.plugin, remote.id))
}

fn activity(feed: &Feed<Infallible>, remote: &RemoteActivity) -> Activity {
    let base = Activity::new(
        feed.key(board_id(remote)),
        Glyph::Sparkles,
        remote.title.as_str(),
    )
    .accent(remote.tint.into())
    .urgency(remote.urgency.into());
    let island = Island {
        tint: base.accent,
        regions: remote.regions.clone(),
        alert: remote.alert,
    };
    base.island(island)
}

impl LiveSource for PluginSource {
    type Input = Infallible;
    const ORIGIN: Origin = Origin::Plugin;

    async fn run(self, mut feed: Feed<Self::Input>) {
        let Self { mut tap } = self;
        let mut shown: Vec<Arc<RemoteActivity>> = Vec::new();
        loop {
            let state = tap.state.borrow_and_update().clone();
            for gone in shown
                .iter()
                .filter(|held| !state.activities.iter().any(|now| now.key() == held.key()))
            {
                feed.retire(board_id(gone));
            }
            for remote in &state.activities {
                feed.show(activity(&feed, remote));
            }
            shown.clone_from(&state.activities);
            tokio::select! {
                changed = tap.state.changed() => if changed.is_err() {
                    return;
                },
                signal = feed.next() => match signal {
                    Some(Signal::Steer(Steer::Event(id, event))) => {
                        if let Some(command) = event_for(&shown, &id, event) {
                            let _ = tap.commands.send(command);
                        }
                    }
                    Some(Signal::Steer(_)) => {}
                    Some(Signal::Input(never)) => match never {},
                    None => return,
                },
            }
        }
    }
}

/// What the plugin behind board id `id` hears of `event`.
fn event_for(shown: &[Arc<RemoteActivity>], id: &str, event: UiEvent) -> Option<PluginsCommand> {
    let remote = shown.iter().find(|remote| *board_id(remote) == *id)?;
    Some(PluginsCommand::LiveEvent {
        key: remote.key(),
        rev: remote.rev,
        event,
    })
}

#[cfg(test)]
mod tests {
    use crownplugin_proto::{NodeId, Regions, Tint, Urgency};

    use super::*;
    use crate::live::{Accent, Urgency as BoardUrgency};

    fn remote(id: &str, rev: u32) -> Arc<RemoteActivity> {
        Arc::new(RemoteActivity {
            plugin: "dev.test.call".into(),
            id: id.into(),
            rev,
            title: "Tim Cook".into(),
            urgency: Urgency::Attention,
            tint: Tint::Green,
            alert: None,
            regions: Regions::default(),
        })
    }

    #[test]
    fn a_plugin_activity_keeps_its_tint_and_urgency() {
        let feed = Feed::detached(Origin::Plugin);
        let shown = activity(&feed, &remote("call", 1));
        assert_eq!(&*shown.key.id, "dev.test.call/call");
        assert_eq!(shown.accent, Accent::Green);
        assert_eq!(shown.urgency, BoardUrgency::Attention);
        assert!(shown.island.is_some());
    }

    #[test]
    fn an_event_goes_back_with_the_revision_it_was_made_on() {
        let shown = [remote("call", 7)];
        let click = UiEvent::Click(NodeId(1));
        let Some(PluginsCommand::LiveEvent { key, rev, event }) =
            event_for(&shown, "dev.test.call/call", click.clone())
        else {
            panic!("expected a live event");
        };
        assert_eq!((key.id.as_str(), rev, event), ("call", 7, click));
        assert!(event_for(&shown, "dev.test.call/gone", UiEvent::Click(NodeId(0))).is_none());
    }
}
