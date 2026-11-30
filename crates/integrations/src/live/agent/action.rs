//! The buttons of an agent's chip, by their place in the row.

use std::sync::Arc;

use super::workspace::{Shown, WorkspaceRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipAction {
    /// Brings the agent's own window, such as its terminal, forward.
    OpenAgent,
    Workspace(WorkspaceRequest),
}

impl ChipAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenAgent => "Open agent",
            Self::Workspace(request) => request.label(),
        }
    }

    /// What the agent's workspace allows in the state `shown`, then the
    /// agent's window when the bar knows it.
    pub fn offered(window_known: bool, shown: Option<Shown>) -> Vec<Self> {
        let workspace = shown
            .map(Shown::requests)
            .unwrap_or_default()
            .iter()
            .copied()
            .map(Self::Workspace);
        workspace
            .chain(window_known.then_some(Self::OpenAgent))
            .collect()
    }
}

pub fn labels(actions: &[ChipAction]) -> impl Iterator<Item = Arc<str>> + '_ {
    actions.iter().map(|action| Arc::from(action.label()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_working_agent_offers_watch_and_take_over_before_its_window() {
        assert_eq!(
            ChipAction::offered(true, Some(Shown::Working)),
            [
                ChipAction::Workspace(WorkspaceRequest::Watch),
                ChipAction::Workspace(WorkspaceRequest::TakeOver),
                ChipAction::OpenAgent,
            ]
        );
    }

    #[test]
    fn an_agent_with_no_workspace_offers_only_its_window() {
        assert_eq!(ChipAction::offered(true, None), [ChipAction::OpenAgent]);
        assert!(ChipAction::offered(false, None).is_empty());
    }
}
