//! Taking over what Oriel kept, which is what this program was called until version 0.3.1.

use crate::files;
use barrette_core::settings::Settings;
use barrette_platform::Folders;
use std::{fs, io, path::Path};

/// What is in the folder with the data.
const DATA: [&str; 6] = [
    "notes",
    "clipboard",
    "shelf.json",
    "timers.json",
    "counters.json",
    "launcher.json",
];
/// What is in the one that can be lost.
const CACHE: [&str; 2] = ["calendars", "newest"];

/// What is in a file, or nothing.
fn text(path: &Path) -> String {
    let bytes = files::read(path).ok().flatten().unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Whether Oriel has kept something that nobody has taken over yet.
pub fn has_left(from: &Folders, to: &Folders) -> bool {
    let is_new = matches!(files::read(&to.settings_file()), Ok(None));
    // Other programs are called Oriel, too, and theirs stays where it is.
    is_new && Settings::are_own(&text(&from.settings_file()))
}

/// Moves everything that Oriel kept to where it is now. Returns whether there was something.
pub fn take_over(from: &Folders, to: &Folders) -> bool {
    if !has_left(from, to) {
        return false;
    }
    let bring = |name: &str, from: &Path, to: &Path| {
        let (from, to) = (from.join(name), to.join(name));
        if !from.exists() || to.exists() {
            return;
        }
        let made = to.parent().map_or(Ok(()), files::make_folder);
        if let Err(error) = made.and_then(|()| carry(&from, &to)) {
            report!("barrette: could not take over {}: {error}", from.display());
        }
    };
    for name in DATA {
        bring(name, &from.data, &to.data);
    }
    for name in CACHE {
        bring(name, &from.cache, &to.cache);
    }
    // Once these are there, everything is.
    bring("settings.json", &from.settings, &to.settings);
    // They stay if there is something else in them.
    for folder in [&from.cache, &from.data, &from.settings] {
        fs::remove_dir(folder).ok();
    }
    true
}

/// Moves a file or a folder. Between two disks, that takes a copy.
fn carry(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if !from.is_dir() {
        fs::copy(from, to)?;
        return fs::remove_file(from);
    }
    files::make_folder(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        carry(&entry.path(), &to.join(entry.file_name()))?;
    }
    fs::remove_dir(from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// The folders of both programs, with these settings in the former one.
    fn folders(name: &str, settings: &str) -> (PathBuf, Folders, Folders) {
        let root =
            std::env::temp_dir().join(format!("barrette-former-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        let [from, to] = ["from", "to"].map(|name| Folders::under(&root.join(name)));
        files::write(&from.settings_file(), settings).unwrap();
        files::write(&from.data.join("notes/a.md"), "a note").unwrap();
        files::write(&from.data.join("clipboard/forever.json"), "[]").unwrap();
        files::write(&from.data.join("shelf.json"), "[\"/a\"]").unwrap();
        files::write(&from.cache.join("newest"), "1 0.3.1").unwrap();
        (root, from, to)
    }

    #[test]
    fn everything_is_at_its_new_place_and_only_there() {
        let (root, from, to) = folders("all", r#"{"version": "0.3.1"}"#);
        assert!(has_left(&from, &to) && take_over(&from, &to));
        assert_eq!(text(&to.data.join("notes/a.md")), "a note");
        assert_eq!(text(&to.data.join("clipboard/forever.json")), "[]");
        assert_eq!(text(&to.data.join("shelf.json")), "[\"/a\"]");
        assert_eq!(text(&to.cache.join("newest")), "1 0.3.1");
        assert!(text(&to.settings_file()).contains("0.3.1"));
        for folder in [&from.settings, &from.data, &from.cache] {
            assert!(!folder.exists(), "{}", folder.display());
        }
        assert!(!has_left(&from, &to) && !take_over(&from, &to), "only once");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_belongs_to_another_program_stays() {
        let (root, from, to) = folders("other", r#"{"version": "2", "windowBounds": {}}"#);
        assert!(!take_over(&from, &to));
        assert!(from.data.join("notes/a.md").exists() && !to.data.exists());

        // It is ours, but has a mistake that somebody can repair at the new place.
        let mistake = r#"{"version": "0.3.1", "panel": {"width": 612,,}}"#;
        files::write(&from.settings_file(), mistake).unwrap();
        assert!(take_over(&from, &to));
        assert_eq!(text(&to.settings_file()), mistake);
        assert!(to.data.join("notes/a.md").exists());
        fs::remove_dir_all(&to.settings).unwrap();
        fs::remove_dir_all(&to.data).unwrap();
        files::write(&from.data.join("notes/a.md"), "a note").unwrap();

        // Both have something in the same folders.
        files::write(&from.settings_file(), "{}").unwrap();
        files::write(&from.data.join("theirs.db"), "x").unwrap();
        assert!(take_over(&from, &to));
        assert!(from.data.join("theirs.db").exists());
        assert!(!from.data.join("notes").exists() && to.data.join("notes/a.md").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_that_are_there_already_win() {
        let (root, from, to) = folders("both", "{}");
        files::write(&to.settings_file(), r#"{"panel": {"width": 612}}"#).unwrap();
        assert!(!take_over(&from, &to));
        assert!(text(&to.settings_file()).contains("612"));
        assert!(from.settings_file().exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folders_that_cannot_be_moved_at_once_are_moved_file_by_file() {
        let (root, from, to) = folders("slow", "{}");
        // A folder cannot take the place of one that has something in it.
        files::write(&to.data.join("notes/b.md"), "another").unwrap();
        carry(&from.data.join("notes"), &to.data.join("notes")).unwrap();
        let read = |name: &str| text(&to.data.join("notes").join(name));
        assert_eq!(read("a.md"), "a note");
        assert_eq!(read("b.md"), "another");
        assert!(!from.data.join("notes").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
