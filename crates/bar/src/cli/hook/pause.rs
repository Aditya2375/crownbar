//! Holding a tool call while the user has taken over the agent's workspace.
//!
//! A hook must never fail or hold up the agent that ran it, so a daemon that
//! is not there, does not answer the first question in time or does not know
//! `pause_state` lets the call go at once.
//!
//! Once the daemon has said that the agent is paused, one missed answer does
//! not end the hold: the hook connects again and asks again. Only
//! `MISSES_BEFORE_RELEASE` missed answers in a row let the call go, because
//! then the daemon is gone and nothing can end the pause.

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
/// About five seconds without an answer while the agent is held.
const MISSES_BEFORE_RELEASE: u32 = 5;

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

/// Where the hold is after one answer, or one missed answer.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Done(Verdict),
    /// The agent waits; the hook asks again.
    Held,
    /// The answer was missed while the agent is held; the hook connects
    /// again and asks again.
    Missed {
        in_a_row: u32,
    },
}

/// The next step for `answer`. `held` tells whether the daemon has already
/// said that the agent is paused, and `missed` how many answers in a row are
/// missing before this one.
fn step(answer: Option<PauseState>, held: bool, missed: u32) -> Step {
    match answer {
        Some(state) => Verdict::of(state).map_or(Step::Held, Step::Done),
        None if !held => Step::Done(Verdict::Allow),
        None if missed + 1 >= MISSES_BEFORE_RELEASE => Step::Done(Verdict::Allow),
        None => Step::Missed {
            in_a_row: missed + 1,
        },
    }
}

/// Asks the daemon about the agent `agent_pid` until the user lets it go on
/// or stops it. `on_pause` runs once, when the wait begins.
pub fn wait(agent_pid: u32, on_pause: impl FnOnce()) -> Verdict {
    let mut daemon = Daemon::connect();
    let mut on_pause = Some(on_pause);
    let mut missed = 0;
    loop {
        let answer = daemon
            .as_mut()
            .and_then(|daemon| daemon.pause_state(agent_pid));
        match step(answer, on_pause.is_none(), missed) {
            Step::Done(verdict) => return verdict,
            Step::Held => {
                missed = 0;
                if let Some(on_pause) = on_pause.take() {
                    on_pause();
                }
            }
            Step::Missed { in_a_row } => {
                missed = in_a_row;
                daemon = Daemon::connect();
            }
        }
        thread::sleep(ASK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_daemon_lets_the_call_go_at_once() {
        assert_eq!(step(None, false, 0), Step::Done(Verdict::Allow));
    }

    #[test]
    fn a_missed_answer_during_a_hold_keeps_the_hold() {
        assert_eq!(step(None, true, 0), Step::Missed { in_a_row: 1 });
        assert_eq!(
            step(None, true, MISSES_BEFORE_RELEASE - 2),
            Step::Missed {
                in_a_row: MISSES_BEFORE_RELEASE - 1
            }
        );
        assert_eq!(
            step(None, true, MISSES_BEFORE_RELEASE - 1),
            Step::Done(Verdict::Allow)
        );
    }

    #[test]
    fn the_daemon_decides_when_it_answers() {
        assert_eq!(step(Some(PauseState::Paused), true, 3), Step::Held);
        assert_eq!(
            step(Some(PauseState::Running), true, 3),
            Step::Done(Verdict::Allow)
        );
        assert_eq!(
            step(Some(PauseState::Stopped), false, 0),
            Step::Done(Verdict::Block)
        );
    }
}
