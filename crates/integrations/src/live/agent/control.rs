//! `crownos_agent_workspace_control_v1` on a connection of the agent
//! source's own: the agent workspaces the compositor has, and the user's
//! requests for them.

use std::{collections::BTreeMap, io, sync::Arc};

use crownos_protocols::agent_workspace::v1::client::crownos_agent_workspace_control_v1::{
    self, CrownosAgentWorkspaceControlV1, State,
};
use wayland_client::{
    ConnectError, Connection, Dispatch, QueueHandle, WEnum,
    backend::WaylandError,
    globals::{BindError, GlobalError, GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};

use super::workspace::{Listed, WorkspaceRequest, WorkspaceState};
use crate::util::wayland::{Pump, PumpError};

#[derive(Debug, thiserror::Error)]
pub enum ControlError {
    #[error("no Wayland compositor to talk to: {0}")]
    Connect(#[from] ConnectError),
    #[error("could not read the compositor's globals: {0}")]
    Globals(#[from] GlobalError),
    #[error("the compositor does not offer agent workspaces: {0}")]
    Unsupported(#[from] BindError),
    #[error("Wayland connection failed: {0}")]
    Wayland(#[from] WaylandError),
    #[error(transparent)]
    Pump(#[from] PumpError),
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct ControlConnection {
    pump: Pump<Listing>,
    listing: Listing,
}

struct Listing {
    control: CrownosAgentWorkspaceControlV1,
    workspaces: BTreeMap<Arc<str>, Listed>,
    /// A `done` closed a group of changes since the last dispatch.
    settled: bool,
}

impl ControlConnection {
    /// Makes a round trip to the compositor, which can wait without a time
    /// limit, so call it on a blocking thread of a tokio runtime with IO
    /// enabled, as `tokio::task::spawn_blocking` gives.
    pub fn connect() -> Result<Self, ControlError> {
        let connection = Connection::connect_to_env()?;
        let (globals, queue) = registry_queue_init::<Listing>(&connection)?;
        let control: CrownosAgentWorkspaceControlV1 = globals.bind(&queue.handle(), 1..=1, ())?;
        connection.flush()?;
        Ok(Self {
            pump: Pump::new(connection, queue)?,
            listing: Listing {
                control,
                workspaces: BTreeMap::new(),
                settled: false,
            },
        })
    }

    /// Waits for the compositor. Returns every agent workspace once a group
    /// of changes is complete.
    pub async fn dispatch(&mut self) -> Result<Option<Vec<Listed>>, ControlError> {
        self.pump.dispatch(&mut self.listing).await?;
        Ok(std::mem::take(&mut self.listing.settled)
            .then(|| self.listing.workspaces.values().cloned().collect()))
    }

    pub fn request(&self, request: WorkspaceRequest, identifier: &str) {
        let control = &self.listing.control;
        let identifier = identifier.to_owned();
        match request {
            WorkspaceRequest::Watch => control.watch(identifier),
            WorkspaceRequest::TakeOver => control.take_over(identifier),
            WorkspaceRequest::Resume => control.resume(identifier),
            WorkspaceRequest::Stop => control.stop(identifier),
        }
        if let Err(error) = self.pump.flush() {
            log::warn!("could not send the agent workspace request: {error}");
        }
    }
}

fn workspace_state(state: WEnum<State>) -> WorkspaceState {
    match state {
        WEnum::Value(State::Finished) => WorkspaceState::Finished,
        WEnum::Value(State::Paused) => WorkspaceState::Paused,
        _ => WorkspaceState::Working,
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Listing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<CrownosAgentWorkspaceControlV1, ()> for Listing {
    fn event(
        listing: &mut Self,
        _: &CrownosAgentWorkspaceControlV1,
        event: crownos_agent_workspace_control_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use crownos_agent_workspace_control_v1::Event;
        match event {
            Event::AgentWorkspace {
                identifier,
                agent,
                task,
                color,
                state,
                pid,
            } => {
                let identifier: Arc<str> = Arc::from(identifier);
                let listed = Listed {
                    identifier: identifier.clone(),
                    agent: Arc::from(agent),
                    task: Arc::from(task),
                    color,
                    state: workspace_state(state),
                    pid,
                };
                listing.workspaces.insert(identifier, listed);
            }
            Event::Removed { identifier } => {
                listing.workspaces.remove(identifier.as_str());
            }
            Event::Done => listing.settled = true,
            _ => {}
        }
    }
}
