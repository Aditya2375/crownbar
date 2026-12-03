//! An agent's workspace as the compositor lists it, and how its chip shows
//! it: the task tag in the agent's colour and what the agent does there.

use std::sync::Arc;

use super::action::{ChipAction, labels};
use crate::live::{Activity, ActivityKey, App, Caption, Control, Glyph, Urgency};

/// One agent workspace, as `crownos_agent_workspace_control_v1` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub identifier: Arc<str>,
    pub agent: Arc<str>,
    pub task: Arc<str>,
    /// `0xRRGGBB`.
    pub color: u32,
    pub state: WorkspaceState,
    /// The agent process, 0 when the compositor does not know it.
    pub pid: u32,
}

impl Listed {
    /// Whether the agent process `pid`, such as the one a hook reports,
    /// works in this workspace.
    pub fn serves(&self, pid: u32) -> bool {
        self.pid != 0 && self.pid == pid
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceState {
    Working,
    Finished,
    Paused,
}

/// What the user asks of an agent workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceRequest {
    Watch,
    TakeOver,
    Resume,
    Stop,
}

impl WorkspaceRequest {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Watch => "Watch",
            Self::TakeOver => "Take over",
            Self::Resume => "Resume",
            Self::Stop => "Stop",
        }
    }
}

/// What the chip says about the agent in its workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Working,
    /// The user took over, and the agent has not reached its next tool call.
    Pausing,
    Paused,
    Done,
}

impl Shown {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Pausing => "Pausing…",
            Self::Paused => "Paused",
            Self::Done => "Done",
        }
    }

    pub const fn requests(self) -> &'static [WorkspaceRequest] {
        match self {
            Self::Working => &[WorkspaceRequest::Watch, WorkspaceRequest::TakeOver],
            Self::Pausing | Self::Done => &[WorkspaceRequest::Watch],
            Self::Paused => &[WorkspaceRequest::Resume, WorkspaceRequest::Stop],
        }
    }
}

pub struct Workspace {
    pub listed: Listed,
    /// The user took over, and the agent's hook has not reported the pause
    /// since.
    awaiting_hook: bool,
    /// The hook reported the pause of the current takeover. A listing that
    /// says Paused after the report does not make the chip wait again.
    hook_held: bool,
    pub dismissed: bool,
}

impl Workspace {
    pub fn new(listed: Listed, has_hooks: bool) -> Self {
        Self {
            awaiting_hook: listed.state == WorkspaceState::Paused && has_hooks,
            hook_held: false,
            listed,
            dismissed: false,
        }
    }

    /// Takes the compositor's new listing. An agent with hooks that was
    /// just paused shows "Pausing…" until its hook reports, also when the
    /// listing comes first. Returns whether the state changed.
    pub fn update(&mut self, listed: Listed, has_hooks: bool) -> bool {
        let changed_state = listed.state != self.listed.state;
        if changed_state {
            self.dismissed = false;
            if listed.state == WorkspaceState::Paused {
                self.awaiting_hook = has_hooks && !self.hook_held;
            } else {
                self.awaiting_hook = false;
                self.hook_held = false;
            }
        }
        self.listed = listed;
        changed_state
    }

    pub fn taken_over(&mut self) {
        self.awaiting_hook = true;
        self.hook_held = false;
    }

    /// The agent's hook reported that it holds the agent.
    pub fn hook_reported(&mut self) {
        self.awaiting_hook = false;
        self.hook_held = true;
    }

    pub fn shown(&self, has_hooks: bool) -> Shown {
        match (self.listed.state, self.awaiting_hook) {
            (WorkspaceState::Finished, _) => Shown::Done,
            (WorkspaceState::Paused, true) if has_hooks => Shown::Pausing,
            (WorkspaceState::Paused, _) => Shown::Paused,
            (WorkspaceState::Working, true) => Shown::Pausing,
            (WorkspaceState::Working, false) => Shown::Working,
        }
    }

    /// The chip of an agent with no hooks: its name and the workspace alone.
    /// Its pause holds only its computer use.
    pub fn activity(&self, key: ActivityKey, actions: &[ChipAction]) -> Activity {
        let shown = self.shown(false);
        let base = Activity::new(key, Glyph::Sparkles, self.listed.agent.clone())
            .detail("Agent", self.listed.agent.clone())
            .controls([Control::Dismiss]);
        let activity = dress(base, self, shown);
        match shown {
            Shown::Paused => activity.detail("Paused", "Computer use only"),
            _ => activity,
        }
        .actions(labels(actions))
    }
}

/// Paints `base` as the chip of an agent in `workspace`: the task tag in the
/// agent's colour, followed by `shown`.
pub fn dress(base: Activity, workspace: &Workspace, shown: Shown) -> Activity {
    let activity = base
        .app(App {
            icon: None,
            color: Some(workspace.listed.color),
        })
        .headline(&workspace.listed.task)
        .caption(Caption::Text(Arc::from(shown.label())));
    match shown {
        Shown::Done => activity.glyph(Glyph::Check).urgency(Urgency::Ambient),
        Shown::Working | Shown::Pausing | Shown::Paused => activity,
    }
}

/// What a listing changed.
#[derive(Debug, Default)]
pub struct Reconciled {
    /// The identifiers of the workspaces that are gone.
    pub gone: Vec<Arc<str>>,
    /// The workspaces whose state changed, as listed now.
    pub changed_state: Vec<Listed>,
}

/// Takes the compositor's listing into `workspaces`.
pub fn reconcile(
    workspaces: &mut Vec<Workspace>,
    listing: Vec<Listed>,
    has_hooks: impl Fn(&Listed) -> bool,
) -> Reconciled {
    let gone = workspaces
        .iter()
        .filter(|workspace| {
            !listing
                .iter()
                .any(|listed| listed.identifier == workspace.listed.identifier)
        })
        .map(|workspace| workspace.listed.identifier.clone())
        .collect::<Vec<_>>();
    workspaces.retain(|workspace| !gone.contains(&workspace.listed.identifier));
    let mut changed_state = Vec::new();
    for listed in listing {
        let hooks = has_hooks(&listed);
        match workspaces
            .iter_mut()
            .find(|workspace| workspace.listed.identifier == listed.identifier)
        {
            Some(workspace) => {
                if workspace.update(listed.clone(), hooks) {
                    changed_state.push(listed);
                }
            }
            None => workspaces.push(Workspace::new(listed, hooks)),
        }
    }
    Reconciled {
        gone,
        changed_state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(identifier: &str, state: WorkspaceState, pid: u32) -> Listed {
        Listed {
            identifier: Arc::from(identifier),
            agent: Arc::from("Claude"),
            task: Arc::from("Book a table"),
            color: 0x4F_8C_FF,
            state,
            pid,
        }
    }

    #[test]
    fn a_workspace_serves_only_its_own_known_agent() {
        let workspace = listed("agent-1", WorkspaceState::Working, 4242);
        assert!(workspace.serves(4242));
        assert!(!workspace.serves(4243));
        assert!(!listed("agent-2", WorkspaceState::Working, 0).serves(0));
    }

    #[test]
    fn a_hook_that_reports_before_the_listing_keeps_the_agent_paused() {
        let mut workspace = Workspace::new(listed("agent-1", WorkspaceState::Working, 7), true);
        workspace.taken_over();
        workspace.hook_reported();
        assert!(workspace.update(listed("agent-1", WorkspaceState::Paused, 7), true));
        assert_eq!(workspace.shown(true), Shown::Paused);

        assert!(workspace.update(listed("agent-1", WorkspaceState::Working, 7), true));
        workspace.taken_over();
        workspace.update(listed("agent-1", WorkspaceState::Paused, 7), true);
        assert_eq!(workspace.shown(true), Shown::Pausing);
    }

    #[test]
    fn a_hooked_agent_is_pausing_until_its_hook_reports() {
        let mut workspace = Workspace::new(listed("agent-1", WorkspaceState::Working, 7), true);
        assert_eq!(workspace.shown(true), Shown::Working);

        workspace.taken_over();
        assert_eq!(workspace.shown(true), Shown::Pausing);
        workspace.update(listed("agent-1", WorkspaceState::Paused, 7), true);
        assert_eq!(workspace.shown(true), Shown::Pausing);

        workspace.hook_reported();
        assert_eq!(workspace.shown(true), Shown::Paused);
        assert_eq!(
            Shown::Paused.requests(),
            [WorkspaceRequest::Resume, WorkspaceRequest::Stop]
        );

        workspace.update(listed("agent-1", WorkspaceState::Working, 7), true);
        assert_eq!(workspace.shown(true), Shown::Working);
    }

    #[test]
    fn an_agent_without_hooks_is_paused_once_the_compositor_says_so() {
        let mut workspace = Workspace::new(listed("agent-1", WorkspaceState::Working, 0), false);
        workspace.taken_over();
        assert_eq!(workspace.shown(false), Shown::Pausing);
        workspace.update(listed("agent-1", WorkspaceState::Paused, 0), false);
        assert_eq!(workspace.shown(false), Shown::Paused);
    }

    #[test]
    fn a_finished_agent_is_done_and_can_be_watched() {
        let workspace = Workspace::new(listed("agent-1", WorkspaceState::Finished, 7), true);
        assert_eq!(workspace.shown(true), Shown::Done);
        assert_eq!(Shown::Done.requests(), [WorkspaceRequest::Watch]);
    }

    #[test]
    fn reconciling_keeps_what_the_bar_knows_and_names_what_is_gone() {
        let mut workspaces = vec![
            Workspace::new(listed("agent-1", WorkspaceState::Working, 7), true),
            Workspace::new(listed("agent-2", WorkspaceState::Working, 8), true),
        ];
        workspaces[0].taken_over();
        let reconciled = reconcile(
            &mut workspaces,
            vec![
                listed("agent-1", WorkspaceState::Working, 7),
                listed("agent-3", WorkspaceState::Paused, 9),
            ],
            |listed| listed.serves(7),
        );
        assert_eq!(reconciled.gone, [Arc::<str>::from("agent-2")]);
        assert!(reconciled.changed_state.is_empty());
        assert_eq!(workspaces.len(), 2);
        assert_eq!(workspaces[0].shown(true), Shown::Pausing);
        assert_eq!(&*workspaces[1].listed.identifier, "agent-3");
        assert_eq!(workspaces[1].shown(false), Shown::Paused);
    }
}
