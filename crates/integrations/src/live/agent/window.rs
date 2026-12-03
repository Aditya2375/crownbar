//! The window an agent works in, found and focused through the computer-use
//! daemon: the one client the compositor tells which process owns a window.

use std::time::Duration;

use crownos_computer_use_protocol::{WindowInfo, computer_use as daemon};
use crownos_ipc::{MethodMsg, adapter::tokio::AsyncClient};
use tokio::time::timeout;

use crate::util::proc;

/// The name the daemon logs the bar's requests under.
const CLIENT_NAME: &str = "crownbar";
/// The daemon asks every client for a cursor color. The bar never moves a
/// cursor, so the daemon never makes one for it.
const CURSOR_COLOR: u32 = 0x00FF_FFFF;
/// The bar is no agent, so the daemon gives it no cursor and no workspace.
const NOT_AN_AGENT: u32 = 0;
/// The longest the bar waits for the daemon before it gives up on a request.
const REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// The computer-use daemon is not there or did not answer in time.
#[derive(Debug, thiserror::Error)]
#[error("the computer-use daemon did not answer")]
pub struct DaemonUnreachable;

/// A connection to the computer-use daemon, made on first use and made again
/// after it fails.
#[derive(Default)]
pub struct Windows {
    client: Option<AsyncClient>,
}

impl Windows {
    /// The identifier of the window whose process runs `pid`, such as the
    /// terminal an agent works in; `None` when the daemon knows no such
    /// window.
    pub async fn running(&mut self, pid: u32) -> Result<Option<String>, DaemonUnreachable> {
        let windows = self
            .call::<daemon::list_windows>(&daemon::list_windows {})
            .await?;
        Ok(closest_window(&windows, &proc::lineage(pid)).map(|window| window.identifier.clone()))
    }

    /// Bring `window` forward. Returns whether the daemon did.
    pub async fn focus(&mut self, window: &str) -> bool {
        let window = window.to_owned();
        self.call::<daemon::focus>(&daemon::focus { window })
            .await
            .is_ok()
    }

    async fn call<M: MethodMsg>(&mut self, args: &M::Args) -> Result<M::Reply, DaemonUnreachable> {
        let client = match &mut self.client {
            Some(client) => client,
            None => self
                .client
                .insert(introduce().await.ok_or(DaemonUnreachable)?),
        };
        match timeout(REPLY_TIMEOUT, client.call::<M>(args, Vec::new())).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(error)) => {
                log::debug!("computer-use daemon: {error}");
                self.client = None;
                Err(DaemonUnreachable)
            }
            Err(_) => {
                self.client = None;
                Err(DaemonUnreachable)
            }
        }
    }
}

async fn introduce() -> Option<AsyncClient> {
    let mut client = AsyncClient::connect(daemon::SERVICE).ok()?;
    let hello = daemon::hello {
        agent: CLIENT_NAME.to_owned(),
        color: CURSOR_COLOR,
        agent_pid: NOT_AN_AGENT,
    };
    timeout(
        REPLY_TIMEOUT,
        client.call::<daemon::hello>(&hello, Vec::new()),
    )
    .await
    .ok()?
    .ok()?;
    Some(client)
}

/// The window owned by the nearest process of `lineage`, which runs from a
/// process up to the first one.
fn closest_window<'a>(windows: &'a [WindowInfo], lineage: &[u32]) -> Option<&'a WindowInfo> {
    windows
        .iter()
        .filter(|window| !window.browser_tab)
        .filter_map(|window| {
            let pid = u32::try_from(window.pid).ok().filter(|&pid| pid > 0)?;
            let distance = lineage.iter().position(|&ancestor| ancestor == pid)?;
            Some((distance, window))
        })
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, window)| window)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(identifier: &str, pid: i32) -> WindowInfo {
        WindowInfo {
            identifier: identifier.to_owned(),
            app_id: String::new(),
            title: String::new(),
            pid,
            bounds: Default::default(),
            output: String::new(),
            workspace: String::new(),
            state: Default::default(),
            browser_tab: false,
        }
    }

    #[test]
    fn the_agent_s_window_is_its_nearest_ancestor_s() {
        let windows = [
            window("session", 2),
            window("terminal", 40),
            window("other", 77),
        ];
        let lineage = [100, 41, 40, 2, 1];
        let found = closest_window(&windows, &lineage).map(|window| window.identifier.as_str());
        assert_eq!(found, Some("terminal"));
    }

    #[test]
    fn an_agent_with_no_window_of_its_own_has_none() {
        let windows = [window("other", 77), window("unknown", 0)];
        assert!(closest_window(&windows, &[100, 41, 1]).is_none());
    }
}
