mod pause;
mod verdict;

use std::{
    borrow::Cow,
    io::{Read, Write},
    path::Path,
    process::ExitCode,
};

use crownbar_integrations::live::wire::{AgentEvent, AgentReport, AgentTool, ToolVerb};
use serde::Deserialize;
use serde_json::Value;

use crate::{cli::bar::Bar, util::ancestry};
use verdict::{Reply, Verdict, reply};

const SUBJECT_CHARS: usize = 64;
/// The computer-use tool that starts a task. The daemon keeps a stopped
/// agent stopped until it starts a new task, so this call is never held.
const COMPUTER_USE_SERVER: &str = "crownos-computer-use";
const BEGIN_TASK: &str = "begin_task";
const SUBJECT_KEYS: [&str; 7] = [
    "file_path",
    "absolute_path",
    "path",
    "command",
    "pattern",
    "url",
    "query",
];

/// The fields every agent's hooks share. Claude Code and Codex name their
/// events alike; Gemini's names differ but never collide, so one table reads
/// them all, and opencode's plugin shim speaks Claude's names.
#[derive(Deserialize)]
struct Hook<'a> {
    #[serde(borrow)]
    session_id: Cow<'a, str>,
    #[serde(borrow, default)]
    cwd: Cow<'a, str>,
    #[serde(borrow)]
    hook_event_name: Cow<'a, str>,
    #[serde(borrow, default)]
    tool_name: Option<Cow<'a, str>>,
    #[serde(default)]
    tool_input: Value,
    #[serde(borrow, default)]
    notification_type: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    message: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    error: Option<Cow<'a, str>>,
}

impl Hook<'_> {
    fn event(&self) -> Option<AgentEvent> {
        Some(match self.hook_event_name.as_ref() {
            "SessionStart" => AgentEvent::Opened,
            "UserPromptSubmit" | "BeforeAgent" => AgentEvent::Prompted,
            "PreToolUse" | "BeforeTool" => self.tool(),
            "PostToolUse" | "PostToolUseFailure" | "AfterTool" => AgentEvent::ToolDone,
            "PermissionRequest" => self.waiting(),
            "Notification" => match self.notification_type.as_deref()? {
                "permission_prompt" | "elicitation_dialog" | "agent_needs_input"
                | "ToolPermission" => self.waiting(),
                _ => return None,
            },
            "PreCompact" | "PreCompress" => AgentEvent::Compacting,
            "Stop" | "AfterAgent" => AgentEvent::Finished,
            "StopFailure" => AgentEvent::Failed {
                reason: self.error.as_deref().unwrap_or("Stopped").to_owned(),
            },
            "SessionEnd" => AgentEvent::Closed,
            _ => return None,
        })
    }

    fn tool(&self) -> AgentEvent {
        let name = self.tool_name.as_deref().unwrap_or_default();
        AgentEvent::Tool {
            verb: ToolVerb::classify(name),
            subject: subject(&self.tool_input).unwrap_or_else(|| tool_label(name).to_owned()),
            summary: summary(&self.tool_input),
        }
    }

    fn waiting(&self) -> AgentEvent {
        AgentEvent::Waiting {
            reason: self
                .message
                .as_deref()
                .unwrap_or("Needs your approval")
                .to_owned(),
        }
    }
}

/// What a tool call is about, short enough for a chip: a file's name, a
/// command's first line.
fn subject(input: &Value) -> Option<String> {
    let value = SUBJECT_KEYS
        .iter()
        .find_map(|key| input.get(key)?.as_str())?;
    let line = value.lines().next()?.trim();
    let short = match Path::new(line).file_name() {
        Some(name) if line.starts_with('/') => name.to_str()?,
        _ => line,
    };
    Some(short.chars().take(SUBJECT_CHARS).collect())
}

/// What the agent says a call is for: a command's description, a subagent's
/// task, or the to-do it is working on.
fn summary(input: &Value) -> Option<String> {
    let in_progress = || {
        input
            .get("todos")?
            .as_array()?
            .iter()
            .find(|todo| todo.get("status").and_then(Value::as_str) == Some("in_progress"))?
            .get("activeForm")?
            .as_str()
    };
    input
        .get("description")
        .and_then(Value::as_str)
        .or_else(in_progress)
        .map(str::to_owned)
}

/// A tool's name without the MCP server in front of it.
fn tool_label(name: &str) -> &str {
    name.rsplit("__").next().unwrap_or(name)
}

/// Whether `name` is `begin_task` of the computer-use server, as each agent
/// names an MCP tool: `mcp__<server>__begin_task` for Claude Code and Codex,
/// `<server>__begin_task` for Gemini, `<server>_begin_task` for opencode.
fn starts_task(name: &str) -> bool {
    name.strip_suffix(BEGIN_TASK).is_some_and(|server| {
        server.ends_with('_')
            && server
                .trim_end_matches('_')
                .strip_suffix(COMPUTER_USE_SERVER)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('_'))
    })
}

/// Whether a tool call waits while the user has taken over the agent.
/// `begin_task` of the computer-use server does not: it starts the task that
/// the user can take over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    Applies,
    Exempt,
}

/// What the bar hears after the hold ends.
#[derive(Debug, PartialEq, Eq)]
enum AfterHold {
    Nothing,
    /// The call runs after a pause, so the bar shows the tool again.
    ToolAgain,
    /// The call does not run, so no `PostToolUse` hook ends it.
    ToolDone,
}

const fn after_hold(paused: bool, verdict: Verdict) -> AfterHold {
    match (paused, verdict) {
        (false, Verdict::Allow) => AfterHold::Nothing,
        (true, Verdict::Allow) => AfterHold::ToolAgain,
        (_, Verdict::Block) => AfterHold::ToolDone,
    }
}

fn report(tool: AgentTool, hook: Hook, pid: u32) -> Option<AgentReport> {
    Some(AgentReport {
        tool,
        event: hook.event()?,
        session: hook.session_id.into_owned(),
        cwd: hook.cwd.into_owned(),
        pid,
    })
}

/// Reports the hook to the bar. Before a tool call, it also holds the call
/// while the user has taken over the agent, and the bar shows the agent as
/// paused meanwhile.
fn verdict(bar: &mut Bar, report: Option<AgentReport>, hold: Hold) -> Verdict {
    let Some(report) = report else {
        return Verdict::Allow;
    };
    if hold == Hold::Exempt || !matches!(report.event, AgentEvent::Tool { .. }) {
        bar.send(|bar| bar.report_agent(report));
        return Verdict::Allow;
    }
    bar.send(|bar| bar.report_agent(report.clone()));
    let mut paused = false;
    let verdict = pause::wait(report.pid, || {
        paused = true;
        bar.send(|bar| bar.report_agent(with_event(&report, AgentEvent::Paused)));
    });
    match after_hold(paused, verdict) {
        AfterHold::Nothing => {}
        AfterHold::ToolAgain => bar.send(|bar| bar.report_agent(report)),
        AfterHold::ToolDone => {
            bar.send(|bar| bar.report_agent(with_event(&report, AgentEvent::ToolDone)));
        }
    }
    verdict
}

fn with_event(report: &AgentReport, event: AgentEvent) -> AgentReport {
    AgentReport {
        event,
        ..report.clone()
    }
}

fn answer(reply: &Reply) -> ExitCode {
    if let Some(stdout) = &reply.stdout {
        println!("{stdout}");
    }
    if let Some(stderr) = reply.stderr {
        let _ = writeln!(std::io::stderr(), "{stderr}");
    }
    ExitCode::from(reply.exit_code)
}

pub fn run(tool: AgentTool, argument: Option<&str>) -> ExitCode {
    let mut stdin = String::new();
    let payload = match argument {
        Some(payload) => payload,
        None => {
            let _ = std::io::stdin().read_to_string(&mut stdin);
            &stdin
        }
    };
    let hook = serde_json::from_str::<Hook>(payload).ok();
    let hold = if hook
        .as_ref()
        .and_then(|hook| hook.tool_name.as_deref())
        .is_some_and(starts_task)
    {
        Hold::Exempt
    } else {
        Hold::Applies
    };
    let report = hook.and_then(|hook| report(tool, hook, ancestry::agent_pid()));
    let verdict = verdict(&mut Bar::connect(), report, hold);
    answer(&reply(tool, verdict))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(payload: &str) -> Option<AgentEvent> {
        let hook = serde_json::from_str(payload).ok()?;
        report(AgentTool::ClaudeCode, hook, 1).map(|report| report.event)
    }

    #[test]
    fn only_the_computer_use_begin_task_goes_through_unheld() {
        for name in [
            "mcp__crownos-computer-use__begin_task",
            "mcp__plugin_crownos_crownos-computer-use__begin_task",
            "crownos-computer-use__begin_task",
            "crownos-computer-use_begin_task",
        ] {
            assert!(starts_task(name), "{name}");
        }
        for name in [
            "mcp__crownos-computer-use__act",
            "mcp__other__begin_task",
            "mcp__xcrownos-computer-use__begin_task",
            "begin_task",
            "mcp__crownos-computer-use__begin_tasks",
        ] {
            assert!(!starts_task(name), "{name}");
        }
    }

    #[test]
    fn a_blocked_call_always_ends_its_tool() {
        assert_eq!(after_hold(false, Verdict::Allow), AfterHold::Nothing);
        assert_eq!(after_hold(true, Verdict::Allow), AfterHold::ToolAgain);
        assert_eq!(after_hold(true, Verdict::Block), AfterHold::ToolDone);
        assert_eq!(after_hold(false, Verdict::Block), AfterHold::ToolDone);
    }

    #[test]
    fn a_claude_edit_names_the_file() {
        let payload = r#"{"session_id":"s1","cwd":"/e/CrownOS/crownbar","hook_event_name":"PreToolUse",
            "tool_name":"Edit","tool_input":{"file_path":"/e/CrownOS/crownbar/src/ui/bar.rs","old_string":"a"}}"#;
        assert_eq!(
            event(payload),
            Some(AgentEvent::Tool {
                verb: ToolVerb::Edit,
                subject: "bar.rs".into(),
                summary: None,
            })
        );
    }

    #[test]
    fn a_command_keeps_its_first_line() {
        let payload = r#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash",
            "tool_input":{"command":"cargo test\necho done"}}"#;
        assert_eq!(
            event(payload),
            Some(AgentEvent::Tool {
                verb: ToolVerb::Run,
                subject: "cargo test".into(),
                summary: None,
            })
        );
    }

    #[test]
    fn a_described_call_carries_the_agent_s_summary() {
        let payload = r#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash",
            "tool_input":{"command":"cargo test","description":"Run the bar's tests"}}"#;
        assert!(matches!(
            event(payload),
            Some(AgentEvent::Tool { summary: Some(summary), .. }) if summary == "Run the bar's tests"
        ));
    }

    #[test]
    fn a_to_do_list_carries_the_to_do_in_progress() {
        let payload = r#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"TodoWrite",
            "tool_input":{"todos":[
                {"content":"Add icons","status":"completed","activeForm":"Adding icons"},
                {"content":"Tint the pill","status":"in_progress","activeForm":"Tinting the pill"}]}}"#;
        assert!(matches!(
            event(payload),
            Some(AgentEvent::Tool { summary: Some(summary), .. }) if summary == "Tinting the pill"
        ));
    }

    #[test]
    fn an_mcp_tool_goes_by_its_own_name() {
        let payload = r#"{"session_id":"s1","hook_event_name":"PreToolUse",
            "tool_name":"mcp__crownos-computer-use__screenshot","tool_input":{"window":"w1"}}"#;
        assert!(matches!(
            event(payload),
            Some(AgentEvent::Tool { subject, .. }) if subject == "screenshot"
        ));
    }

    #[test]
    fn a_permission_prompt_waits_and_an_idle_prompt_is_ignored() {
        let prompt = r#"{"session_id":"s1","hook_event_name":"Notification",
            "notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}"#;
        assert!(matches!(event(prompt), Some(AgentEvent::Waiting { .. })));
        let idle = r#"{"session_id":"s1","hook_event_name":"Notification","notification_type":"idle_prompt"}"#;
        assert_eq!(event(idle), None);
    }

    #[test]
    fn gemini_names_map_onto_the_same_lifecycle() {
        for (name, expected) in [
            ("BeforeAgent", AgentEvent::Prompted),
            ("AfterAgent", AgentEvent::Finished),
            ("PreCompress", AgentEvent::Compacting),
            ("SessionEnd", AgentEvent::Closed),
        ] {
            let payload = format!(r#"{{"session_id":"g","hook_event_name":"{name}"}}"#);
            assert_eq!(event(&payload), Some(expected), "{name}");
        }
    }

    #[test]
    fn garbage_reports_nothing() {
        assert_eq!(event("not json"), None);
        assert_eq!(
            event(r#"{"session_id":"s","hook_event_name":"Unheard"}"#),
            None
        );
    }
}
