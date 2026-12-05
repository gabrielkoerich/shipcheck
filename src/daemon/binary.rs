//! The daemon's own binary on disk, which an upgrade replaces while the service runs the old one

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A file's device, inode, modification time and size, read through any symlink
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stamp(u64, u64, i64, u64);

/// The binary this daemon runs, as it was on disk when the daemon started
#[derive(Debug)]
pub(super) struct Binary {
    path: Option<PathBuf>,
    started: Option<Stamp>,
}

impl Binary {
    pub(super) fn running() -> Self {
        let path = path();
        let started = path.as_deref().and_then(stamp);
        Binary { path, started }
    }

    /// Ends the daemon when an upgrade replaced its binary, so the service manager, which always
    /// starts it again, runs the new version. Its runs are processes of their own and go on
    pub(super) fn exit_if_replaced(&self) {
        let now = self.path.as_deref().and_then(stamp);

        if replaced(self.started.as_ref(), now.as_ref()) {
            println!("shipcheck changed on disk, restarting on the new version");
            std::process::exit(0);
        }
    }
}

/// The path the service started this process with, which Homebrew points at each new version.
/// Not `current_exe` first, which on Linux names the replaced file itself, gone after an upgrade
fn path() -> Option<PathBuf> {
    std::env::args_os()
        .next()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::current_exe().ok())
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() > 0)
        .then(|| Stamp(meta.dev(), meta.ino(), meta.mtime(), meta.len()))
}

/// Whether another binary is at the path now. A path with no file, as in the middle of an upgrade,
/// is no answer yet
fn replaced(started: Option<&Stamp>, now: Option<&Stamp>) -> bool {
    matches!((started, now), (Some(a), Some(b)) if a != b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_binary_replaced_or_relinked_is_seen_and_a_missing_one_is_no_answer() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new, link) = (
            dir.path().join("0.3.0"),
            dir.path().join("0.3.1"),
            dir.path().join("shipcheck"),
        );
        fs::write(&old, "old").unwrap();
        fs::write(&new, "newer").unwrap();
        symlink(&old, &link).unwrap();
        let started = stamp(&link);
        assert!(started.is_some());
        assert!(!replaced(started.as_ref(), stamp(&link).as_ref()));

        // Homebrew points the link at the new version's file
        fs::remove_file(&link).unwrap();
        assert!(
            !replaced(started.as_ref(), stamp(&link).as_ref()),
            "mid-upgrade"
        );
        symlink(&new, &link).unwrap();
        assert!(replaced(started.as_ref(), stamp(&link).as_ref()));

        // `cargo install` renames a new file over the old one
        let started = stamp(&new);
        fs::write(dir.path().join("tmp"), "newest").unwrap();
        fs::rename(dir.path().join("tmp"), &new).unwrap();
        assert!(replaced(started.as_ref(), stamp(&new).as_ref()));
        assert!(
            !replaced(None, stamp(&new).as_ref()),
            "a start with no stamp never restarts"
        );
    }
}
