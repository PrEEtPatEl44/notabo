//! Until December 2026 the app was called Porridge, and kept its notes and
//! recordings in a folder with that name. The first start under the new name
//! moves them.

use std::io;
use std::path::Path;

const APP: &str = "dev.notabo.app";
const OLD_APP: &str = "dev.porridge.app";
const OLD_DB: &str = "porridge.db";
pub const DB: &str = "notabo.db";

/// Brings over what the app saved under its old name. `dir` is this app's data
/// folder. Copies with another identifier (tests, trials) leave it alone.
pub fn bring_over_to(dir: &Path) -> io::Result<()> {
    if dir.file_name().is_none_or(|name| name != APP) {
        return Ok(());
    }
    bring_over(&dir.with_file_name(OLD_APP), dir)
}

/// Moves everything from `old` into `new`, and gives the database its new
/// name. Does nothing once that's done, or if there's nothing to move. A move
/// that was cut off halfway carries on at the next start.
///
/// Never replaces a file that's already there: two databases with notes in
/// them is for a person to sort out.
fn bring_over(old: &Path, new: &Path) -> io::Result<()> {
    if old.join(OLD_DB).exists() && new.join(DB).exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "there are notes in both {} and {}",
                old.display(),
                new.display()
            ),
        ));
    }
    if old.is_dir() {
        if new.exists() {
            // The side files hold the newest changes, so the database itself
            // goes last: until then it's still found in the old place.
            let mut names: Vec<_> = std::fs::read_dir(old)?
                .map(|e| e.map(|e| e.file_name()))
                .collect::<io::Result<_>>()?;
            names.sort_by_key(|n| n == OLD_DB);
            for name in names {
                rename(&old.join(&name), &new.join(&name))?;
            }
            std::fs::remove_dir(old)?;
        } else {
            std::fs::rename(old, new)?;
        }
    }
    if new.join(OLD_DB).exists() {
        for side in ["-wal", "-shm", ""] {
            let from = new.join(format!("{OLD_DB}{side}"));
            if from.exists() {
                rename(&from, &new.join(format!("{DB}{side}")))?;
            }
        }
    }
    Ok(())
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} is already there", to.display()),
        ));
    }
    std::fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use notabo_store::Store;
    use std::fs;

    /// The old folder as the app leaves it while running: a note that's only
    /// in the side file so far, and a recording.
    fn old_folder(at: &Path) {
        let live = at.with_extension("live");
        fs::create_dir_all(&live).unwrap();
        let store = Store::open(live.join(OLD_DB)).unwrap();
        store.set_setting("k", "kept").unwrap();
        fs::create_dir_all(at.join("recordings/1")).unwrap();
        fs::write(at.join("recordings/1/a.wav"), "sound").unwrap();
        for f in fs::read_dir(&live).unwrap().map(|f| f.unwrap()) {
            fs::copy(f.path(), at.join(f.file_name())).unwrap();
        }
        let side = at.join(format!("{OLD_DB}-wal"));
        assert!(fs::metadata(side).unwrap().len() > 0, "not in the db yet");
    }

    fn check(old: &Path, new: &Path) {
        assert!(!old.exists());
        let left: Vec<_> = fs::read_dir(new)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .filter(|f| f.contains("porridge"))
            .collect();
        assert_eq!(left, Vec::<String>::new());
        let store = Store::open(new.join(DB)).unwrap();
        assert_eq!(store.setting("k").unwrap().as_deref(), Some("kept"));
        let wav = fs::read_to_string(new.join("recordings/1/a.wav")).unwrap();
        assert_eq!(wav, "sound");
    }

    #[test]
    fn notes_and_recordings_move_once() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        bring_over(&old, &new).unwrap();
        assert!(!new.exists(), "a new user has nothing to move");

        old_folder(&old);
        bring_over(&old, &new).unwrap();
        bring_over(&old, &new).unwrap();
        check(&old, &new);
    }

    #[test]
    fn only_the_real_app_takes_the_notes() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join(OLD_APP);
        old_folder(&old);
        bring_over_to(&dir.path().join("dev.notabo.trial")).unwrap();
        assert!(old.join(OLD_DB).exists());
        let new = dir.path().join(APP);
        bring_over_to(&new).unwrap();
        check(&old, &new);
    }

    #[test]
    fn a_folder_that_is_already_there_is_filled() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        old_folder(&old);
        fs::create_dir_all(&new).unwrap();
        bring_over(&old, &new).unwrap();
        check(&old, &new);
    }

    #[test]
    fn a_move_cut_off_halfway_carries_on() {
        for step in 0..3 {
            let dir = tempfile::tempdir().unwrap();
            let (old, new) = (dir.path().join("old"), dir.path().join("new"));
            old_folder(&old);
            let wal = format!("{OLD_DB}-wal");
            if step == 0 {
                fs::create_dir_all(&new).unwrap();
                fs::rename(old.join(&wal), new.join(&wal)).unwrap();
            } else {
                fs::rename(&old, &new).unwrap();
            }
            if step == 2 {
                fs::rename(new.join(&wal), new.join(format!("{DB}-wal"))).unwrap();
            }
            bring_over(&old, &new).unwrap();
            check(&old, &new);
        }
    }

    #[test]
    fn never_replaces_notes_that_are_already_there() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        old_folder(&old);
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join(DB), "other notes").unwrap();
        assert!(bring_over(&old, &new).is_err());
        assert!(old.join(OLD_DB).exists());
        assert_eq!(fs::read_to_string(new.join(DB)).unwrap(), "other notes");
    }
}
