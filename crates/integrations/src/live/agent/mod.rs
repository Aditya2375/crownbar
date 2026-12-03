mod action;
mod control;
mod window;
mod workspace;

use std::{
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::live::wire::{AgentEvent, AgentReport, AgentTool, ToolVerb};

use action::{ChipAction, labels};
use control::{ControlConnection, ControlError};
use window::Windows;
use workspace::{Listed, Shown, Workspace, WorkspaceRequest};

use crate::{
    live::{
        Accent, ActionPress, Activity, App, Caption, Control, Feed, Glyph, LiveSource, Origin,
        Signal, Steer, Urgency,
    },
    util::{deadline::sleep_until, proc, text::gist},
};

/// The most words a chip uses to say what the agent is doing.
const DOING_WORDS: usize = 3;

/// How long "done" stays on the chip before it goes.
const DONE_LINGER: Duration = Duration::from_secs(8);
const FAILED_LINGER: Duration = Duration::from_secs(30);
/// How often sessions are checked for an agent that died without saying so.
const PRUNE_EVERY: Duration = Duration::from_secs(5);
/// How long the bar waits before it asks an unreachable computer-use daemon
/// for an agent's window again.
const WINDOW_RETRY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct AgentSource {
    sessions: Vec<Session>,
    windows: Windows,
    workspaces: Vec<Workspace>,
    control: Option<ControlConnection>,
    /// The buttons each chip showed when it was last published, so a press
    /// is the button the user saw.
    offered: HashMap<Arc<str>, Offered>,
    /// The revision that the next new list of buttons gets.
    next_revision: u32,
}

/// A chip's buttons, with the revision its activity carries. A press made on
/// another revision is refused, because its index can name another button.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Offered {
    actions: Vec<ChipAction>,
    revision: u32,
}

/// Where an agent's window is, as far as the bar knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum AgentWindow {
    /// Not looked for since the session began or the last prompt.
    #[default]
    Unknown,
    Found(Arc<str>),
    /// Looked for and not found: the agent runs with no window of its own.
    Missing,
    /// The computer-use daemon did not answer, so the window is looked for
    /// again after `retry_at`.
    Unreachable {
        retry_at: Instant,
    },
}

impl AgentWindow {
    fn looked_up(lookup: Result<Option<String>, window::DaemonUnreachable>, now: Instant) -> Self {
        match lookup {
            Ok(Some(window)) => Self::Found(Arc::from(window)),
            Ok(None) => Self::Missing,
            Err(_) => Self::Unreachable {
                retry_at: now + WINDOW_RETRY,
            },
        }
    }

    fn due(&self, now: Instant) -> bool {
        match self {
            Self::Unknown => true,
            Self::Unreachable { retry_at } => *retry_at <= now,
            Self::Found(_) | Self::Missing => false,
        }
    }

    fn retry_at(&self) -> Option<Instant> {
        match self {
            Self::Unreachable { retry_at } => Some(*retry_at),
            _ => None,
        }
    }
}

struct Session {
    id: Arc<str>,
    tool: AgentTool,
    project: Arc<str>,
    pid: u32,
    phase: Phase,
    /// When the current turn began.
    since: Instant,
    /// When the phase last changed, for lingering.
    changed: Instant,
    dismissed: bool,
    window: AgentWindow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Thinking,
    Tool { doing: Arc<str> },
    Waiting { reason: Arc<str> },
    Compacting,
    Paused,
    Done,
    Failed { reason: Arc<str> },
}

impl Phase {
    fn busy(&self) -> bool {
        !matches!(self, Self::Idle | Self::Done | Self::Failed { .. })
    }

    fn linger(&self) -> Option<Duration> {
        match self {
            Self::Done => Some(DONE_LINGER),
            Self::Failed { .. } => Some(FAILED_LINGER),
            _ => None,
        }
    }
}

impl Session {
    /// Move to the phase `event` names. Returns `false` once the session is
    /// over.
    fn hear(&mut self, event: AgentEvent, now: Instant) -> bool {
        let phase = match event {
            AgentEvent::Opened => Phase::Idle,
            AgentEvent::Prompted => {
                self.since = now;
                self.dismissed = false;
                if self.window == AgentWindow::Missing {
                    self.window = AgentWindow::Unknown;
                }
                Phase::Thinking
            }
            AgentEvent::Tool {
                verb,
                subject,
                summary,
            } => Phase::Tool {
                doing: Arc::from(doing(verb, &subject, summary.as_deref())),
            },
            AgentEvent::ToolDone => Phase::Thinking,
            AgentEvent::Waiting { reason } => Phase::Waiting {
                reason: Arc::from(reason),
            },
            AgentEvent::Compacting => Phase::Compacting,
            AgentEvent::Paused => Phase::Paused,
            AgentEvent::Finished if self.phase.busy() => Phase::Done,
            AgentEvent::Finished => Phase::Idle,
            AgentEvent::Failed { reason } => Phase::Failed {
                reason: Arc::from(reason),
            },
            AgentEvent::Closed => return false,
        };
        if !self.phase.busy() && phase.busy() {
            self.since = now;
        }
        if phase != self.phase {
            self.phase = phase;
            self.changed = now;
        }
        true
    }

    fn expired(&self, now: Instant) -> bool {
        self.phase
            .linger()
            .is_some_and(|linger| self.changed + linger <= now)
    }

    fn deadline(&self) -> Option<Instant> {
        self.phase.linger().map(|linger| self.changed + linger)
    }

    /// Whether the chip shows. An agent in a workspace keeps its chip
    /// between turns, because the workspace stays.
    fn shown(&self, in_workspace: bool) -> bool {
        !self.dismissed && (in_workspace || self.phase != Phase::Idle)
    }

    fn activity(
        &self,
        feed: &Feed<AgentReport>,
        now: Instant,
        workspace: Option<(&Workspace, Shown)>,
        actions: &[ChipAction],
    ) -> Activity {
        let name = self.tool.name();
        let base = Activity::new(feed.key(self.id.clone()), self.tool.glyph(), name)
            .accent(self.tool.accent())
            .app(App {
                icon: None,
                color: self.tool.brand_color(),
            })
            .caption(Caption::Since(self.since))
            .detail("Agent", name)
            .detail("Project", self.project.clone())
            .controls([Control::Dismiss]);
        match workspace {
            Some((workspace, shown)) => self.in_workspace(base, workspace, shown),
            None => self.on_its_own(base, now),
        }
        .actions(labels(actions))
    }

    /// The chip of an agent in its workspace: the task tag and the
    /// workspace's state, with the step the agent is at in the panel.
    fn in_workspace(&self, base: Activity, workspace: &Workspace, shown: Shown) -> Activity {
        let activity = workspace::dress(base, workspace, shown);
        match &self.phase {
            Phase::Tool { doing } => activity.detail("Step", doing.clone()),
            Phase::Waiting { reason } if shown == Shown::Working => activity
                .caption(Caption::Text(Arc::from("Needs input")))
                .glyph(Glyph::Hand)
                .urgency(Urgency::Attention)
                .detail("Request", reason.clone()),
            _ => activity,
        }
    }

    fn on_its_own(&self, base: Activity, now: Instant) -> Activity {
        match &self.phase {
            Phase::Idle | Phase::Thinking => base.headline("Thinking"),
            Phase::Tool { doing } => base.headline(doing),
            Phase::Waiting { reason } => base
                .headline("Needs input")
                .glyph(Glyph::Hand)
                .accent(Accent::Amber)
                .urgency(Urgency::Attention)
                .detail("Request", reason.clone()),
            Phase::Compacting => base.headline("Compacting"),
            Phase::Paused => base.headline("Paused"),
            Phase::Done => base
                .headline("Done")
                .glyph(Glyph::Check)
                .urgency(Urgency::Ambient)
                .caption(Caption::Frozen(
                    self.changed.saturating_duration_since(self.since),
                )),
            Phase::Failed { reason } => base
                .headline("Failed")
                .glyph(Glyph::Cross)
                .accent(Accent::Red)
                .caption(Caption::Frozen(now.saturating_duration_since(self.since)))
                .detail("Reason", reason.clone()),
        }
    }
}

/// What a tool call is doing, in a few words: the agent's own summary of it,
/// or its verb and subject, such as `Editing bar.rs`, when the summary leaves
/// no words.
fn doing(verb: ToolVerb, subject: &str, summary: Option<&str>) -> String {
    summary
        .map(|summary| gist(summary, DOING_WORDS))
        .filter(|words| !words.is_empty())
        .unwrap_or_else(|| gist(&format!("{} {subject}", verb.gerund()), DOING_WORDS))
}

fn project(cwd: &str) -> Arc<str> {
    Arc::from(
        Path::new(cwd)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(cwd),
    )
}

impl AgentSource {
    fn hear(&mut self, report: AgentReport, now: Instant) -> Option<Arc<str>> {
        let index = match self
            .sessions
            .iter()
            .position(|session| *session.id == *report.session)
        {
            Some(index) => index,
            None => {
                self.sessions.push(Session {
                    id: Arc::from(report.session),
                    tool: report.tool,
                    project: project(&report.cwd),
                    pid: report.pid,
                    phase: Phase::Idle,
                    since: now,
                    changed: now,
                    dismissed: false,
                    window: AgentWindow::Unknown,
                });
                self.sessions.len() - 1
            }
        };
        let session = &mut self.sessions[index];
        if session.pid != report.pid {
            session.window = AgentWindow::Unknown;
        }
        session.pid = report.pid;
        if !report.cwd.is_empty() {
            session.project = project(&report.cwd);
        }
        if report.event == AgentEvent::Paused {
            for workspace in &mut self.workspaces {
                if workspace.listed.serves(report.pid) {
                    workspace.hook_reported();
                }
            }
        }
        match session.hear(report.event, now) {
            true => None,
            false => Some(self.sessions.remove(index).id),
        }
    }

    /// Takes the compositor's listing of the agent workspaces. A dismissed
    /// chip comes back when its workspace changes state, so the user sees
    /// the buttons of the new state.
    fn list(&mut self, listing: Vec<Listed>, feed: &Feed<AgentReport>) {
        let sessions = &self.sessions;
        let has_hooks = |listed: &Listed| sessions.iter().any(|session| listed.serves(session.pid));
        let reconciled = workspace::reconcile(&mut self.workspaces, listing, has_hooks);
        for gone in reconciled.gone {
            feed.retire(gone);
        }
        for changed in reconciled.changed_state {
            for session in &mut self.sessions {
                if changed.serves(session.pid) {
                    session.dismissed = false;
                }
            }
        }
    }

    /// The compositor connection is gone, and with it the workspaces.
    fn lose_control(&mut self, error: &ControlError, feed: &Feed<AgentReport>) {
        log::warn!("agent workspaces lost their compositor connection: {error}");
        self.control = None;
        for workspace in self.workspaces.drain(..) {
            feed.retire(workspace.listed.identifier);
        }
    }

    /// The button that `press` on chip `id` names, when the chip still shows
    /// the buttons the user pressed on.
    fn pressed(&self, id: &str, press: ActionPress) -> Option<ChipAction> {
        let offered = self.offered.get(id)?;
        if offered.revision != press.revision {
            log::debug!("a press on an older button row of {id} is ignored");
            return None;
        }
        offered.actions.get(usize::from(press.index)).copied()
    }

    /// Press the button that `press` names on chip `id`.
    async fn act(&mut self, id: &str, press: ActionPress) {
        let Some(action) = self.pressed(id, press) else {
            return;
        };
        match action {
            ChipAction::OpenAgent => self.open(id).await,
            ChipAction::Workspace(request) => self.ask(id, request),
        }
    }

    /// Send `request` for the workspace that chip `id` shows.
    fn ask(&mut self, id: &str, request: WorkspaceRequest) {
        let pid = self
            .sessions
            .iter()
            .find(|session| &*session.id == id)
            .map(|session| session.pid);
        let Some(workspace) = self.workspaces.iter_mut().find(|workspace| match pid {
            Some(pid) => workspace.listed.serves(pid),
            None => &*workspace.listed.identifier == id,
        }) else {
            return;
        };
        if request == WorkspaceRequest::TakeOver {
            workspace.taken_over();
        }
        if let Some(control) = &self.control {
            control.request(request, &workspace.listed.identifier);
        }
    }

    /// Look for the window of every session whose window is not known yet,
    /// or whose last look found no daemon.
    async fn find_windows(&mut self, now: Instant) {
        for session in &mut self.sessions {
            if session.window.due(now) {
                let lookup = self.windows.running(session.pid).await;
                session.window = AgentWindow::looked_up(lookup, now);
            }
        }
    }

    /// Bring the window of session `id` forward, looking for it again if the
    /// one the bar knew is gone.
    async fn open(&mut self, id: &str) {
        let Some(session) = self.sessions.iter_mut().find(|session| &*session.id == id) else {
            return;
        };
        if let AgentWindow::Found(window) = &session.window
            && self.windows.focus(window).await
        {
            return;
        }
        session.window = match self.windows.running(session.pid).await {
            Ok(Some(window)) if !self.windows.focus(&window).await => AgentWindow::Missing,
            lookup => AgentWindow::looked_up(lookup, Instant::now()),
        };
    }

    fn dismiss(&mut self, id: &str) {
        if let Some(session) = self.sessions.iter_mut().find(|session| &*session.id == id) {
            session.dismissed = true;
        }
        if let Some(workspace) = self
            .workspaces
            .iter_mut()
            .find(|workspace| &*workspace.listed.identifier == id)
        {
            workspace.dismissed = true;
        }
    }

    /// Settle lingering phases, forget agents that are gone, and show what is
    /// left.
    fn publish(&mut self, feed: &Feed<AgentReport>, now: Instant) {
        self.sessions.retain(|session| {
            let alive = proc::alive(session.pid);
            if !alive {
                feed.retire(session.id.clone());
            }
            alive
        });
        let mut last_offered = std::mem::take(&mut self.offered);
        let mut offer = |id: &Arc<str>, actions: Vec<ChipAction>| -> u32 {
            let revision = match last_offered.remove(id) {
                Some(last) if last.actions == actions => last.revision,
                _ => {
                    self.next_revision = self.next_revision.wrapping_add(1);
                    self.next_revision
                }
            };
            self.offered
                .insert(id.clone(), Offered { actions, revision });
            revision
        };
        for session in &mut self.sessions {
            if session.expired(now) {
                session.phase = Phase::Idle;
            }
            let workspace = self
                .workspaces
                .iter()
                .find(|workspace| workspace.listed.serves(session.pid))
                .map(|workspace| (workspace, workspace.shown(true)));
            if !session.shown(workspace.is_some()) {
                feed.retire(session.id.clone());
                continue;
            }
            let window_known = matches!(session.window, AgentWindow::Found(_));
            let actions = ChipAction::offered(window_known, workspace.map(|(_, shown)| shown));
            let activity = session.activity(feed, now, workspace, &actions);
            feed.show(activity.revision(offer(&session.id, actions)));
        }
        for workspace in &self.workspaces {
            let identifier = &workspace.listed.identifier;
            let has_hooks = self
                .sessions
                .iter()
                .any(|session| workspace.listed.serves(session.pid));
            if has_hooks || workspace.dismissed {
                feed.retire(identifier.clone());
                continue;
            }
            let actions = ChipAction::offered(false, Some(workspace.shown(false)));
            let activity = workspace.activity(feed.key(identifier.clone()), &actions);
            feed.show(activity.revision(offer(identifier, actions)));
        }
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        let prune = (!self.sessions.is_empty()).then(|| now + PRUNE_EVERY);
        let window_retries = self
            .sessions
            .iter()
            .filter_map(|session| session.window.retry_at());
        self.sessions
            .iter()
            .filter_map(Session::deadline)
            .chain(window_retries)
            .chain(prune)
            .min()
    }
}

impl LiveSource for AgentSource {
    type Input = AgentReport;
    const ORIGIN: Origin = Origin::Agent;

    async fn run(mut self, mut feed: Feed<Self::Input>) {
        self.control = match tokio::task::spawn_blocking(ControlConnection::connect).await {
            Ok(Ok(control)) => Some(control),
            Ok(Err(error)) => {
                log::info!("agent workspaces unavailable: {error}");
                None
            }
            Err(error) => {
                log::warn!("connecting for agent workspaces failed: {error}");
                None
            }
        };
        loop {
            let deadline = self.deadline(Instant::now());
            tokio::select! {
                listing = listen(&mut self.control) => match listing {
                    Ok(Some(listing)) => self.list(listing, &feed),
                    Ok(None) => continue,
                    Err(error) => self.lose_control(&error, &feed),
                },
                signal = feed.next() => match signal {
                    Some(Signal::Input(report)) => {
                        if let Some(closed) = self.hear(report, Instant::now()) {
                            feed.retire(closed);
                        }
                    }
                    Some(Signal::Steer(Steer::Control(id, Control::Dismiss))) => self.dismiss(&id),
                    Some(Signal::Steer(Steer::Action(id, press))) => self.act(&id, press).await,
                    Some(Signal::Steer(_)) => continue,
                    None => return,
                },
                _ = sleep_until(deadline) => {}
            }
            self.find_windows(Instant::now()).await;
            self.publish(&feed, Instant::now());
        }
    }
}

/// The compositor's next complete listing; never, with no compositor
/// connection.
async fn listen(
    control: &mut Option<ControlConnection>,
) -> Result<Option<Vec<Listed>>, ControlError> {
    match control {
        Some(control) => control.dispatch().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(event: AgentEvent) -> AgentReport {
        AgentReport {
            tool: AgentTool::ClaudeCode,
            session: "s1".into(),
            pid: std::process::id(),
            cwd: "/e/CrownOS/crownbar".into(),
            event,
        }
    }

    #[test]
    fn a_turn_runs_through_tools_and_waits_then_finishes() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Opened), start);
        assert!(!source.sessions[0].shown(false));

        source.hear(report(AgentEvent::Prompted), later(1));
        source.hear(
            report(AgentEvent::Tool {
                verb: ToolVerb::Edit,
                subject: "bar.rs".into(),
                summary: None,
            }),
            later(5),
        );
        let session = &source.sessions[0];
        assert_eq!(session.since, later(1));
        assert_eq!(&*session.project, "crownbar");

        source.hear(
            report(AgentEvent::Waiting {
                reason: "Bash".into(),
            }),
            later(6),
        );
        assert!(matches!(source.sessions[0].phase, Phase::Waiting { .. }));
        source.hear(report(AgentEvent::ToolDone), later(9));
        source.hear(report(AgentEvent::Finished), later(20));
        assert_eq!(source.sessions[0].phase, Phase::Done);
        assert!(source.sessions[0].expired(later(20) + DONE_LINGER));

        assert_eq!(
            source
                .hear(report(AgentEvent::Closed), later(30))
                .as_deref(),
            Some("s1")
        );
        assert!(source.sessions.is_empty());
    }

    #[test]
    fn a_tool_call_reads_as_a_few_words() {
        assert_eq!(doing(ToolVerb::Edit, "bar.rs", None), "Editing bar.rs");
        assert_eq!(
            doing(ToolVerb::Run, "cargo test --workspace", None),
            "Running cargo test"
        );
        assert_eq!(
            doing(
                ToolVerb::Run,
                "cargo test",
                Some("Run the bar's unit tests")
            ),
            "Run bar's unit"
        );
        assert_eq!(doing(ToolVerb::Read, "a.rs", Some("  ")), "Reading a.rs");
        assert_eq!(doing(ToolVerb::Read, "a.rs", Some("the")), "Reading a.rs");
        assert_eq!(doing(ToolVerb::Read, "a.rs", Some("...")), "Reading a.rs");
    }

    fn listed(pid: u32, state: workspace::WorkspaceState) -> Listed {
        Listed {
            identifier: Arc::from("agent-1"),
            agent: Arc::from("Claude"),
            task: Arc::from("Book a table"),
            color: 0x4F_8C_FF,
            state,
            pid,
        }
    }

    #[test]
    fn a_workspace_joins_the_chip_of_the_session_with_its_pid() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Opened), now);
        source.list(
            vec![listed(
                std::process::id(),
                workspace::WorkspaceState::Working,
            )],
            &feed,
        );
        source.publish(&feed, now);
        assert_eq!(
            source
                .offered
                .get("s1")
                .map(|offered| offered.actions.as_slice()),
            Some(
                [
                    ChipAction::Workspace(WorkspaceRequest::Watch),
                    ChipAction::Workspace(WorkspaceRequest::TakeOver),
                ]
                .as_slice()
            )
        );
        assert!(!source.offered.contains_key("agent-1"));
    }

    #[test]
    fn a_workspace_with_no_hooked_session_has_a_chip_of_its_own() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Opened), now);
        source.list(vec![listed(0, workspace::WorkspaceState::Paused)], &feed);
        source.publish(&feed, now);
        assert!(!source.offered.contains_key("s1"));
        assert_eq!(
            source
                .offered
                .get("agent-1")
                .map(|offered| offered.actions.as_slice()),
            Some(
                [
                    ChipAction::Workspace(WorkspaceRequest::Resume),
                    ChipAction::Workspace(WorkspaceRequest::Stop),
                ]
                .as_slice()
            )
        );
    }

    #[test]
    fn a_taken_over_agent_is_pausing_until_its_hook_reports() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let pid = std::process::id();
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Prompted), now);
        source.list(vec![listed(pid, workspace::WorkspaceState::Working)], &feed);
        source.ask("s1", WorkspaceRequest::TakeOver);
        source.list(vec![listed(pid, workspace::WorkspaceState::Paused)], &feed);
        assert_eq!(source.workspaces[0].shown(true), Shown::Pausing);

        source.hear(report(AgentEvent::Paused), now);
        assert_eq!(source.workspaces[0].shown(true), Shown::Paused);
        assert_eq!(source.sessions[0].phase, Phase::Paused);
    }

    #[test]
    fn a_press_on_an_older_row_of_buttons_does_nothing() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let mut source = AgentSource::default();
        source.list(vec![listed(0, workspace::WorkspaceState::Working)], &feed);
        source.publish(&feed, now);
        let working = source.offered["agent-1"].revision;
        source.publish(&feed, now);
        assert_eq!(source.offered["agent-1"].revision, working);
        let take_over = ActionPress {
            index: 1,
            revision: working,
        };
        assert_eq!(
            source.pressed("agent-1", take_over),
            Some(ChipAction::Workspace(WorkspaceRequest::TakeOver))
        );

        source.list(vec![listed(0, workspace::WorkspaceState::Paused)], &feed);
        source.publish(&feed, now);
        let paused = source.offered["agent-1"].revision;
        assert_ne!(paused, working);
        assert_eq!(source.pressed("agent-1", take_over), None);
        assert_eq!(
            source.pressed(
                "agent-1",
                ActionPress {
                    index: 1,
                    revision: paused
                }
            ),
            Some(ChipAction::Workspace(WorkspaceRequest::Stop))
        );
    }

    #[test]
    fn a_dismissed_chip_comes_back_when_its_workspace_changes_state() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let pid = std::process::id();
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Prompted), now);
        source.list(vec![listed(pid, workspace::WorkspaceState::Working)], &feed);
        source.dismiss("s1");
        source.list(vec![listed(pid, workspace::WorkspaceState::Working)], &feed);
        assert!(!source.sessions[0].shown(true));

        source.list(vec![listed(pid, workspace::WorkspaceState::Paused)], &feed);
        assert!(source.sessions[0].shown(true));
    }

    #[test]
    fn only_the_pause_report_ends_pausing() {
        let now = Instant::now();
        let feed = Feed::detached(Origin::Agent);
        let pid = std::process::id();
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Prompted), now);
        source.list(vec![listed(pid, workspace::WorkspaceState::Working)], &feed);
        source.ask("s1", WorkspaceRequest::TakeOver);
        source.list(vec![listed(pid, workspace::WorkspaceState::Paused)], &feed);
        source.hear(report(AgentEvent::ToolDone), now);
        assert_eq!(source.workspaces[0].shown(true), Shown::Pausing);
    }

    #[test]
    fn an_unreachable_daemon_is_asked_again_later() {
        let now = Instant::now();
        let unreachable = AgentWindow::looked_up(Err(window::DaemonUnreachable), now);
        assert!(!unreachable.due(now));
        assert!(unreachable.due(now + WINDOW_RETRY));
        assert_eq!(unreachable.retry_at(), Some(now + WINDOW_RETRY));
        assert_eq!(AgentWindow::looked_up(Ok(None), now), AgentWindow::Missing);
        assert!(!AgentWindow::Missing.due(now + WINDOW_RETRY));
    }

    #[test]
    fn a_stop_with_no_turn_running_shows_nothing() {
        let now = Instant::now();
        let mut source = AgentSource::default();
        source.hear(report(AgentEvent::Finished), now);
        assert_eq!(source.sessions[0].phase, Phase::Idle);
    }
}
