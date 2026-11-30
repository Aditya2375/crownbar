use std::os::unix::process::parent_id;

use crownbar_integrations::proc::stat;

/// Programs an agent wraps a hook in, which die with the hook rather than
/// with the agent.
const SHELLS: [&str; 6] = ["sh", "bash", "dash", "zsh", "fish", "env"];
const MAX_HOPS: usize = 4;

/// The process that ran this hook, past any shell it went through.
pub fn agent_pid() -> u32 {
    let mut pid = parent_id();
    for _ in 0..MAX_HOPS {
        match stat(pid) {
            Some((comm, parent)) if SHELLS.contains(&comm.as_str()) && parent > 1 => pid = parent,
            _ => break,
        }
    }
    pid
}
