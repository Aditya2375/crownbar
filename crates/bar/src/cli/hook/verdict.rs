//! What the hook tells the agent about the tool call it holds, in the form
//! that each agent reads.

use crownbar_integrations::live::wire::AgentTool;
use crownos_computer_use_protocol::PauseState;
use serde_json::json;

/// What the agent reads when the user stops its task.
pub const STOPPED_REASON: &str =
    "The user stopped this task. Tell the user what you finished and what is left.";

/// The opencode plugin shim blocks the tool call on this exit code and gives
/// the agent the text on stderr, as the other agents do.
const BLOCK_EXIT_CODE: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
}

impl Verdict {
    /// The verdict for `state`, or `None` while the agent must wait.
    pub const fn of(state: PauseState) -> Option<Self> {
        match state {
            PauseState::Running => Some(Self::Allow),
            PauseState::Paused => None,
            PauseState::Stopped => Some(Self::Block),
        }
    }
}

/// What the hook writes and how it exits.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub stdout: Option<String>,
    pub stderr: Option<&'static str>,
    pub exit_code: u8,
}

impl Reply {
    const fn silent() -> Self {
        Self {
            stdout: None,
            stderr: None,
            exit_code: 0,
        }
    }

    fn json(value: serde_json::Value) -> Self {
        Self {
            stdout: Some(value.to_string()),
            ..Self::silent()
        }
    }
}

/// The reply of `tool` for `verdict`. Codex and Gemini read stdout as JSON,
/// so an allowed call gets an empty object: silence is not valid there.
pub fn reply(tool: AgentTool, verdict: Verdict) -> Reply {
    match (verdict, tool) {
        (Verdict::Allow, AgentTool::Codex | AgentTool::Gemini) => Reply::json(json!({})),
        (Verdict::Allow, AgentTool::ClaudeCode | AgentTool::OpenCode) => Reply::silent(),
        (Verdict::Block, AgentTool::ClaudeCode | AgentTool::Codex) => Reply::json(json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": STOPPED_REASON,
            }
        })),
        (Verdict::Block, AgentTool::Gemini) => Reply::json(json!({
            "decision": "deny",
            "reason": STOPPED_REASON,
        })),
        (Verdict::Block, AgentTool::OpenCode) => Reply {
            stdout: None,
            stderr: Some(STOPPED_REASON),
            exit_code: BLOCK_EXIT_CODE,
        },
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn stdout_json(reply: &Reply) -> Value {
        reply
            .stdout
            .as_deref()
            .and_then(|stdout| serde_json::from_str(stdout).ok())
            .unwrap_or(Value::Null)
    }

    #[test]
    fn only_a_paused_agent_waits() {
        assert_eq!(Verdict::of(PauseState::Running), Some(Verdict::Allow));
        assert_eq!(Verdict::of(PauseState::Paused), None);
        assert_eq!(Verdict::of(PauseState::Stopped), Some(Verdict::Block));
    }

    #[test]
    fn an_allowed_call_replies_as_each_agent_expects() {
        for tool in [AgentTool::ClaudeCode, AgentTool::OpenCode] {
            assert_eq!(reply(tool, Verdict::Allow), Reply::silent(), "{tool:?}");
        }
        for tool in [AgentTool::Codex, AgentTool::Gemini] {
            let allowed = reply(tool, Verdict::Allow);
            assert_eq!(allowed.stdout.as_deref(), Some("{}"), "{tool:?}");
            assert_eq!(allowed.exit_code, 0);
        }
    }

    #[test]
    fn claude_code_and_codex_get_a_denied_permission_decision() {
        for tool in [AgentTool::ClaudeCode, AgentTool::Codex] {
            let blocked = reply(tool, Verdict::Block);
            let output = &stdout_json(&blocked)["hookSpecificOutput"];
            assert_eq!(output["hookEventName"], "PreToolUse", "{tool:?}");
            assert_eq!(output["permissionDecision"], "deny");
            assert_eq!(output["permissionDecisionReason"], STOPPED_REASON);
            assert_eq!(blocked.exit_code, 0);
        }
    }

    #[test]
    fn gemini_gets_a_deny_decision() {
        let blocked = reply(AgentTool::Gemini, Verdict::Block);
        let output = stdout_json(&blocked);
        assert_eq!(output["decision"], "deny");
        assert_eq!(output["reason"], STOPPED_REASON);
        assert_eq!(blocked.exit_code, 0);
    }

    #[test]
    fn opencode_s_shim_gets_the_block_exit_code_and_the_reason() {
        let blocked = reply(AgentTool::OpenCode, Verdict::Block);
        assert_eq!(blocked.stdout, None);
        assert_eq!(blocked.stderr, Some(STOPPED_REASON));
        assert_eq!(blocked.exit_code, BLOCK_EXIT_CODE);
    }
}
