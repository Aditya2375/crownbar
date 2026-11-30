//! Holding a tool call while the user has taken over the agent's workspace.
//!
//! A hook must never fail or hold up the agent that ran it, so a daemon that
//! is not there, does not answer in time or does not know `pause_state` lets
//! the call go at once.

use std::{thread, time::Duration};

use crownos_computer_use_protocol::{PauseState, computer_use::Client};

use super::verdict::Verdict;

/// The name the daemon logs the hook's requests under.
const CLIENT_NAME: &str = "crownbar hook";
/// The hook moves no cursor, so it gives no colour and no agent process.
const NO_COLOR: u32 = 0;
const NOT_AN_AGENT: u32 = 0;
const REPLY_TIMEOUT: Duration = Duration::from_millis(250);
const ASK_EVERY: Duration = Duration::from_secs(1);

struct Daemon(Client);

impl Daemon {
    /// The introduction goes out with the first question, so a running agent
    /// costs one round trip.
    fn connect() -> Option<Self> {
        let mut client = Client::connect().ok()?;
        let _introduction = client
            .hello(CLIENT_NAME.to_owned(), NO_COLOR, NOT_AN_AGENT)
            .ok()?;
        Some(Self(client))
    }

    fn pause_state(&mut self, agent_pid: u32) -> Option<PauseState> {
        let pending = self.0.pause_state(agent_pid).ok()?;
        self.0.wait(pending, Some(REPLY_TIMEOUT)).ok()
    }
}

/// Asks the daemon about the agent `agent_pid` until the user lets it go on
/// or stops it. `on_pause` runs once, when the wait begins.
pub fn wait(agent_pid: u32, on_pause: impl FnOnce()) -> Verdict {
    let Some(mut daemon) = Daemon::connect() else {
        return Verdict::Allow;
    };
    let mut on_pause = Some(on_pause);
    loop {
        let Some(state) = daemon.pause_state(agent_pid) else {
            return Verdict::Allow;
        };
        if let Some(verdict) = Verdict::of(state) {
            return verdict;
        }
        if let Some(on_pause) = on_pause.take() {
            on_pause();
        }
        thread::sleep(ASK_EVERY);
    }
}
