//! The notification centre, over crownos-ipc.
//!
//! The one service with no reading to take: crownotify owns the state and the
//! bar mirrors it. Everything published here arrives as an event, so the pill
//! is never guessing — flipping Do Not Disturb from a keybinding moves the
//! bell exactly as clicking it does.
//!
//! crownotify may not be installed, may start after the bar, and may be
//! restarted under it, so the loop reconnects for as long as the bar is alive.
//! Commands issued while it is down are dropped rather than queued: a toggle
//! the user asked for a minute ago is not one they still want.

use std::sync::Arc;

use crownos_ipc::adapter::tokio::AsyncClient;
use crownotify::proto::{CenterVisibility, DoNotDisturbChanged, protocol};
use tokio::time::Instant;

use crate::{
    bus::{Backend, Commands, Publisher},
    reconnect::Backoff,
    status::Availability,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationsState {
    pub availability: Availability,
    /// Whether the notification centre is on screen.
    pub center_open: bool,
    pub do_not_disturb: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum NotificationsCommand {
    ToggleCenter,
    /// Put the centre away without toggling it, for when something else on
    /// the bar needs the space it is covering.
    CloseCenter,
    SetDoNotDisturb(bool),
    DismissAll,
}

impl NotificationsState {
    /// Whether the centre is up and can be asked to step aside. A panel that
    /// opened under it would be covered and unclickable: the centre is on
    /// `Layer::Overlay` and the bar on `Layer::Top`, and Overlay always wins.
    pub fn covers_panels(&self) -> bool {
        self.availability.usable() && self.center_open
    }
}

pub type Channel = crate::bus::Channel<NotificationsState, NotificationsCommand>;

pub async fn run(backend: Backend<NotificationsState, NotificationsCommand>) {
    let Backend {
        publish,
        mut commands,
    } = backend;

    let mut backoff = Backoff::default();
    loop {
        let started = Instant::now();
        if let Some(client) = connect().await
            && !session(&publish, &mut commands, client).await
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

/// Connect and subscribe. Both events or neither: a client that heard about
/// one half of the state would show the other half stale forever.
async fn connect() -> Option<AsyncClient> {
    let mut client = AsyncClient::new(protocol::Client::connect().ok()?.into_inner()).ok()?;
    client.subscribe::<CenterVisibility>().await.ok()?;
    client.subscribe::<DoNotDisturbChanged>().await.ok()?;
    Some(client)
}

/// Pump one connection until it breaks. Returns whether the bar is still there.
async fn session(
    publish: &Publisher<NotificationsState>,
    commands: &mut Commands<NotificationsCommand>,
    mut client: AsyncClient,
) -> bool {
    publish.edit(|state| {
        let changed = state.availability != Availability::Ready;
        state.availability = Availability::Ready;
        changed
    });

    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => if send(&mut client, command).await.is_err() {
                    return true;
                },
                None => return false,
            },
            // Awaiting one event type would starve the other, so the socket is
            // pumped and both queues drained — see `AsyncClient::pump`.
            pumped = client.pump() => {
                if pumped.is_err() {
                    return true;
                }
                drain(publish, &mut client);
            }
        }
    }
}

fn drain(publish: &Publisher<NotificationsState>, client: &mut AsyncClient) {
    let inbox = client.client_mut();
    while let Some(event) = inbox.next_event::<CenterVisibility>() {
        publish.edit(|state| {
            let changed = state.center_open != event.open;
            state.center_open = event.open;
            changed
        });
    }
    while let Some(event) = inbox.next_event::<DoNotDisturbChanged>() {
        publish.edit(|state| {
            let changed = state.do_not_disturb != event.enabled;
            state.do_not_disturb = event.enabled;
            changed
        });
    }
}

async fn send(
    client: &mut AsyncClient,
    command: NotificationsCommand,
) -> Result<(), crownos_ipc::Error> {
    match command {
        NotificationsCommand::ToggleCenter => {
            client
                .notify::<protocol::toggle_notification_center>(
                    &protocol::toggle_notification_center {},
                    Vec::new(),
                )
                .await
        }
        NotificationsCommand::CloseCenter => {
            client
                .notify::<protocol::close_notification_center>(
                    &protocol::close_notification_center {},
                    Vec::new(),
                )
                .await
        }
        NotificationsCommand::SetDoNotDisturb(enabled) => {
            client
                .notify::<protocol::set_do_not_disturb>(
                    &protocol::set_do_not_disturb { enabled },
                    Vec::new(),
                )
                .await
        }
        NotificationsCommand::DismissAll => {
            client
                .notify::<protocol::dismiss_all>(&protocol::dismiss_all {}, Vec::new())
                .await
        }
    }
}

/// crownotify is not answering. The pill leaves the bar rather than offering a
/// bell that rings nothing.
fn offline(publish: &Publisher<NotificationsState>) {
    publish.edit(|state| {
        let reason = Availability::Unavailable(Arc::from("crownotify is not running"));
        let changed = state.availability != reason;
        state.availability = reason;
        state.center_open = false;
        state.do_not_disturb = false;
        changed
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_centre_that_is_up_and_answering_steps_aside() {
        let mut state = NotificationsState::default();
        assert!(
            !state.covers_panels(),
            "nothing to ask before the centre has answered"
        );
        state.availability = Availability::Ready;
        assert!(!state.covers_panels(), "a closed centre is not in the way");
        state.center_open = true;
        assert!(state.covers_panels());
        state.availability = Availability::Unavailable(Arc::from("crownotify is not running"));
        assert!(
            !state.covers_panels(),
            "a centre that is not there cannot be asked"
        );
    }
}
