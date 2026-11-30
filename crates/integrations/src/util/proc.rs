use std::{fs, path::Path};

/// How far up the process tree a walk goes before it stops.
const MAX_ANCESTORS: usize = 64;

/// Whether process `pid` still exists.
pub fn alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

/// `comm` and parent pid, from `/proc/<pid>/stat`. The name is the text
/// between the first `(` and the last `)`, since it may hold either.
pub fn stat(pid: u32) -> Option<(String, u32)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let comm = stat.get(open + 1..close)?.to_owned();
    let parent = stat.get(close + 2..)?.split(' ').nth(1)?.parse().ok()?;
    Some((comm, parent))
}

/// `pid`, its parent, and so on up to the first process.
pub fn lineage(pid: u32) -> Vec<u32> {
    let mut lineage = vec![pid];
    while lineage.len() < MAX_ANCESTORS {
        match lineage.last().and_then(|&last| stat(last)) {
            Some((_, parent)) if parent > 0 && !lineage.contains(&parent) => lineage.push(parent),
            _ => break,
        }
    }
    lineage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_reads_its_own_parent() {
        let parent = stat(std::process::id()).map(|(_, parent)| parent);
        assert_eq!(parent, Some(std::os::unix::process::parent_id()));
    }

    #[test]
    fn a_lineage_starts_at_the_process_and_climbs() {
        let lineage = lineage(std::process::id());
        assert_eq!(lineage.first(), Some(&std::process::id()));
        assert_eq!(lineage.get(1), Some(&std::os::unix::process::parent_id()));
    }
}
