use std::path::Path;

use serde_json::json;

use crate::cli::install::{
    Change, Integration,
    hooks::{BEFORE_TOOL_TIMEOUT, command, groups},
};

const SETTINGS_FILE: &str = ".gemini/settings.json";
const BEFORE_TOOL: &str = "BeforeTool";
const EVENTS: [&str; 8] = [
    "SessionStart",
    "BeforeAgent",
    BEFORE_TOOL,
    "AfterTool",
    "Notification",
    "PreCompress",
    "AfterAgent",
    "SessionEnd",
];
/// Gemini waits for its hooks, so this is how long a turn can be held up by
/// a bar that is down or slow.
const TIMEOUT_MS: u32 = 2000;

pub struct Gemini;

impl Integration for Gemini {
    fn name(&self) -> &'static str {
        "Gemini CLI"
    }

    fn detected(&self, home: &Path) -> bool {
        home.join(".gemini").is_dir()
    }

    fn changes(&self, home: &Path, exe: &str) -> Vec<Change> {
        vec![Change::MergeHooks {
            path: home.join(SETTINGS_FILE),
            hooks: groups(&EVENTS, &command(exe, "gemini"), |event| {
                let timeout = match event {
                    BEFORE_TOOL => {
                        u64::try_from(BEFORE_TOOL_TIMEOUT.as_millis()).unwrap_or(u64::MAX)
                    }
                    _ => u64::from(TIMEOUT_MS),
                };
                json!({ "name": "crownbar-live", "timeout": timeout })
            }),
        }]
    }

    fn removals(&self, home: &Path) -> Vec<Change> {
        vec![Change::StripHooks {
            path: home.join(SETTINGS_FILE),
        }]
    }
}
