//! Plugin widgets, over crownos-ipc from crownplugind.
//!
//! The daemon runs the plugins and sends every tree the bar draws as one
//! snapshot, again in full whenever any of them changes; the bar mirrors the
//! newest and sends back what the user did to them.
//!
//! crownplugind may be absent, may start after the bar and may be restarted
//! under it. While it is down the bar shows no plugin pills and retries with a
//! growing pause; on reconnecting it attaches afresh, since a restarted daemon
//! knows nothing of the last session. Events for a daemon that is not there
//! are dropped: a click on a pill that no longer exists asks for nothing.
//!
//! Live activities come the same way, apart from the surfaces. A daemon that
//! does not know them answers `attach_live` with an error; the bar then shows
//! no plugin activities and keeps the connection.

use std::sync::Arc;

use crownos_ipc::adapter::tokio::AsyncClient;
use crownplugin_proto::{
    Host, LiveKey, LiveSnapshot, RemoteActivity, RemoteSurface, Snapshot, SurfaceKey, UiEvent,
    plugind,
};
use tokio::time::Instant;

use crate::{
    bus::{Backend, Commands, Publisher},
    reconnect::Backoff,
};

#[derive(Clone, Debug, Default)]
pub struct PluginsState {
    /// Counts connections. Tree revisions only compare within one: a
    /// restarted daemon numbers them from the start again.
    pub session: u64,
    /// What the daemon has for the bar; empty while it is down.
    pub surfaces: Vec<Arc<RemoteSurface>>,
    /// The live activities plugins show; empty while the daemon is down.
    pub activities: Vec<Arc<RemoteActivity>>,
}

impl PluginsState {
    pub fn surface(&self, plugin: &str, widget: &str) -> Option<&Arc<RemoteSurface>> {
        self.surfaces
            .iter()
            .find(|surface| surface.plugin == plugin && surface.widget == widget)
    }
}

#[derive(Clone, Debug)]
pub enum PluginsCommand {
    /// The user acted on revision `rev` of a tree.
    Event {
        surface: SurfaceKey,
        rev: u32,
        event: UiEvent,
    },
    /// A plugin's panel opened or closed.
    Popup { surface: SurfaceKey, open: bool },
    /// The user acted on revision `rev` of a live activity.
    LiveEvent {
        key: LiveKey,
        rev: u32,
        event: UiEvent,
    },
}

pub type Channel = crate::bus::Channel<PluginsState, PluginsCommand>;

pub async fn run(backend: Backend<PluginsState, PluginsCommand>) {
    let Backend {
        publish,
        mut commands,
    } = backend;

    let mut backoff = Backoff::default();
    loop {
        let started = Instant::now();
        if let Some((client, attached)) = connect().await
            && !session(&publish, &mut commands, client, attached).await
        {
            return;
        }
        backoff.reset_if_held(started);
        offline(&publish);
        if !backoff.wait_discarding(&mut commands).await {
            return;
        }
    }
}

/// What the bar holds right after attaching.
struct Attached {
    surfaces: Snapshot,
    live: LiveSnapshot,
}

/// Subscribe first, then attach, so no change lands between the two unseen.
async fn connect() -> Option<(AsyncClient, Attached)> {
    let mut client = AsyncClient::new(plugind::Client::connect().ok()?.into_inner()).ok()?;
    client.subscribe::<plugind::BarChanged>().await.ok()?;
    client.subscribe::<plugind::LiveChanged>().await.ok()?;
    let surfaces = client
        .call::<plugind::attach>(&plugind::attach { host: Host::Bar }, Vec::new())
        .await
        .ok()?;
    let live = client
        .call::<plugind::attach_live>(&plugind::attach_live {}, Vec::new())
        .await
        .unwrap_or_default();
    Some((client, Attached { surfaces, live }))
}

/// Pump one connection until it breaks. Returns whether the bar is still there.
async fn session(
    publish: &Publisher<PluginsState>,
    commands: &mut Commands<PluginsCommand>,
    mut client: AsyncClient,
    attached: Attached,
) -> bool {
    let mut revisions = Revisions {
        surfaces: attached.surfaces.revision,
        live: attached.live.revision,
    };
    publish.edit(|state| {
        state.session = state.session.wrapping_add(1);
        state.surfaces = shared(attached.surfaces.surfaces);
        state.activities = shared(attached.live.activities);
        true
    });

    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => if send(&mut client, command).await.is_err() {
                    return true;
                },
                None => return false,
            },
            pumped = client.pump() => {
                if pumped.is_err() {
                    return true;
                }
                drain(publish, &mut client, &mut revisions);
            }
        }
    }
}

/// The newest snapshot of each kind the bar holds.
struct Revisions {
    surfaces: u64,
    live: u64,
}

/// Only the newest snapshot of each kind matters, and only if it is newer
/// than what the bar holds — an event queued before an attach answered may
/// be older.
fn drain(publish: &Publisher<PluginsState>, client: &mut AsyncClient, revisions: &mut Revisions) {
    let inbox = client.client_mut();
    let mut surfaces = None;
    while let Some(changed) = inbox.next_event::<plugind::BarChanged>() {
        surfaces = Some(changed.snapshot);
    }
    let mut live = None;
    while let Some(changed) = inbox.next_event::<plugind::LiveChanged>() {
        live = Some(changed.snapshot);
    }
    let surfaces = surfaces.filter(|snapshot| snapshot.revision > revisions.surfaces);
    let live = live.filter(|snapshot| snapshot.revision > revisions.live);
    if surfaces.is_none() && live.is_none() {
        return;
    }
    publish.edit(|state| {
        if let Some(snapshot) = surfaces {
            revisions.surfaces = snapshot.revision;
            state.surfaces = shared(snapshot.surfaces);
        }
        if let Some(snapshot) = live {
            revisions.live = snapshot.revision;
            state.activities = shared(snapshot.activities);
        }
        true
    });
}

fn shared<T>(items: Vec<T>) -> Vec<Arc<T>> {
    items.into_iter().map(Arc::new).collect()
}

async fn send(client: &mut AsyncClient, command: PluginsCommand) -> Result<(), crownos_ipc::Error> {
    match command {
        PluginsCommand::Event {
            surface,
            rev,
            event,
        } => {
            client
                .notify::<plugind::ui_event>(
                    &plugind::ui_event {
                        surface,
                        rev,
                        event,
                    },
                    Vec::new(),
                )
                .await
        }
        PluginsCommand::Popup { surface, open } => {
            client
                .notify::<plugind::popup>(&plugind::popup { surface, open }, Vec::new())
                .await
        }
        PluginsCommand::LiveEvent { key, rev, event } => {
            client
                .notify::<plugind::live_event>(&plugind::live_event { key, rev, event }, Vec::new())
                .await
        }
    }
}

/// The daemon is gone, and its pills with it.
fn offline(publish: &Publisher<PluginsState>) {
    publish.edit(|state| {
        let surfaces = !std::mem::take(&mut state.surfaces).is_empty();
        let activities = !std::mem::take(&mut state.activities).is_empty();
        surfaces || activities
    });
}
