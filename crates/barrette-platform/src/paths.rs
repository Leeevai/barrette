//! Where settings and data go on each system.

use std::{
    io,
    path::{Path, PathBuf},
};

/// Where this program really is. What comes with it is beside it, and not beside a link
/// that somebody has made to it.
pub fn program() -> io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    // On Windows, this would only add a mark that some programs cannot read.
    if cfg!(windows) {
        return Ok(path);
    }
    without_mark(path).canonicalize()
}

/// Linux marks the path of a program that an update has replaced while it runs. The new one
/// is at the place of the old one.
fn without_mark(path: PathBuf) -> PathBuf {
    let plain = path
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"));
    match plain {
        Some(plain) if !path.exists() => plain.into(),
        _ => path,
    }
}

/// What the program is called. Its folders, and the way to the one that runs, are called
/// like this, too.
pub(crate) const NAME: &str = "Barrette";
/// What it was called until version 0.3.1.
pub(crate) const FORMER: &str = "Oriel";

/// The folders that belong to the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    /// Settings, which people may edit.
    pub settings: PathBuf,
    /// What the program keeps for itself.
    pub data: PathBuf,
    /// What can be lost without harm.
    pub cache: PathBuf,
    /// What is only there while the program runs.
    pub runtime: PathBuf,
}

impl Folders {
    /// The folders on this system.
    pub fn find() -> Self {
        Self::of(NAME)
    }

    /// The folders on this system from when the program had another name.
    pub fn former() -> Self {
        Self::of(FORMER)
    }

    fn of(name: &str) -> Self {
        // On Linux, folders are in small letters.
        let small = &*name.to_lowercase();
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let home = var("HOME").or_else(|| var("USERPROFILE"));
        let under = |name: &str, fallback: &[&str]| {
            var(name).unwrap_or_else(|| {
                let mut path = home.clone().unwrap_or_else(|| PathBuf::from("."));
                path.extend(fallback);
                path
            })
        };
        if cfg!(target_os = "macos") {
            let support = under("", &["Library", "Application Support"]).join(name);
            Self {
                settings: support.clone(),
                data: support,
                cache: under("", &["Library", "Caches"]).join(name),
                runtime: under("", &["Library", "Caches"]).join(name),
            }
        } else if cfg!(windows) {
            let local = under("LOCALAPPDATA", &["AppData", "Local"]).join(name);
            Self {
                settings: under("APPDATA", &["AppData", "Roaming"]).join(name),
                data: local.clone(),
                cache: local.join("cache"),
                runtime: local.join("cache"),
            }
        } else {
            Self {
                settings: under("XDG_CONFIG_HOME", &[".config"]).join(small),
                data: under("XDG_DATA_HOME", &[".local", "share"]).join(small),
                cache: under("XDG_CACHE_HOME", &[".cache"]).join(small),
                runtime: under("XDG_RUNTIME_DIR", &[".cache", small]),
            }
        }
    }

    /// Folders under one root, for tests and for trying things out.
    pub fn under(root: &Path) -> Self {
        Self {
            settings: root.join("settings"),
            data: root.join("data"),
            cache: root.join("cache"),
            runtime: root.join("runtime"),
        }
    }

    /// The folder with the clipboard history.
    pub fn clips(&self) -> PathBuf {
        self.data.join("clipboard")
    }

    /// The folder with the notes: the one that was chosen, or one of its own.
    pub fn notes(&self, chosen: &str) -> PathBuf {
        match chosen.trim() {
            "" => self.data.join("notes"),
            chosen => Self::expand(chosen),
        }
    }

    /// A path that a person wrote, in which `~` stands for the home folder.
    pub fn expand(path: &str) -> PathBuf {
        match path.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
                let home = PathBuf::from(home.unwrap_or_default());
                home.join(rest.trim_start_matches(['/', '\\']))
            }
            _ => PathBuf::from(path),
        }
    }

    /// The settings file.
    pub fn settings_file(&self) -> PathBuf {
        self.settings.join("settings.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_named_after_the_program() {
        for (folders, wanted) in [(Folders::find(), "barrette"), (Folders::former(), "oriel")] {
            for folder in [&folders.settings, &folders.data, &folders.cache] {
                let name = folder.to_string_lossy().to_lowercase();
                assert!(name.contains(wanted), "{name}");
            }
        }
    }

    #[test]
    fn a_program_is_found_after_an_update_has_replaced_it() {
        let folder = std::env::temp_dir();
        let there = folder.join(format!("barrette-odd-{} (deleted)", std::process::id()));
        std::fs::write(&there, "").unwrap();
        assert_eq!(without_mark(there.clone()), there, "that is its name");
        std::fs::remove_file(&there).unwrap();
        let gone = PathBuf::from("/opt/barrette/barrette (deleted)");
        assert_eq!(without_mark(gone), Path::new("/opt/barrette/barrette"));
        let plain = PathBuf::from("/opt/barrette/barrette");
        assert_eq!(without_mark(plain.clone()), plain);
    }

    #[test]
    fn notes_can_be_anywhere() {
        let folders = Folders::under(Path::new("/tmp/x"));
        assert_eq!(folders.notes(" "), Path::new("/tmp/x/data/notes"));
        assert_eq!(folders.notes("/tmp/notes"), Path::new("/tmp/notes"));
        let home = folders.notes("~");
        assert!(home.is_absolute(), "{home:?}");
        assert_eq!(folders.notes("~/a b/c"), home.join("a b/c"));
        assert_eq!(folders.notes("~someone"), Path::new("~someone"));
    }

    #[test]
    fn test_folders_stay_under_their_root() {
        let folders = Folders::under(Path::new("/tmp/x"));
        assert_eq!(
            folders.settings_file(),
            Path::new("/tmp/x/settings/settings.json")
        );
    }
}
