// Installed by `crownbar install`. Forwards opencode's lifecycle to the
// CrownOS bar under Claude Code's hook names, which crownbar reads.
const EXE = "{exe}";
const BLOCKED = 2;

const LIFECYCLE = {
  "session.created": "SessionStart",
  "session.idle": "Stop",
  "session.error": "StopFailure",
  "session.compacted": "PreCompact",
  "session.deleted": "SessionEnd",
  "permission.asked": "PermissionRequest",
  "permission.replied": "PostToolUse",
};

export const CrownbarLive = async ({ $, directory }) => {
  const report = (session, name, extra = {}) =>
    $`${EXE} hook opencode ${JSON.stringify({
      session_id: session ?? "opencode",
      cwd: directory,
      hook_event_name: name,
      ...extra,
    })}`
      .quiet()
      .nothrow();

  return {
    "chat.message": async (input) => report(input?.sessionID, "UserPromptSubmit"),
    // crownbar holds the call while the user has taken over the agent, and
    // exits with BLOCKED when the user stops the task.
    "tool.execute.before": async (input, output) => {
      const answer = await report(input?.sessionID, "PreToolUse", {
        tool_name: input?.tool,
        tool_input: output?.args ?? {},
      });
      if (answer.exitCode === BLOCKED) throw new Error(answer.stderr.toString().trim());
    },
    "tool.execute.after": async (input) => report(input?.sessionID, "PostToolUse"),
    event: async ({ event }) => {
      const name = LIFECYCLE[event.type];
      if (!name) return;
      const session = event.properties?.sessionID ?? event.properties?.info?.id;
      await report(session, name);
    },
  };
};
