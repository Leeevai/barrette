//! Files that are written a while after what they keep has changed.

use crate::disk::Disk;
use barrette_core::later::{self, Rest};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// How often to try to read a file, and how long to wait in between. On Windows, whoever
/// looks into it keeps others from it for a moment.
const TRIES: usize = 5;
const MOMENT: Duration = Duration::from_millis(50);

/// Makes a folder that only its owner can look into, unless it is there already.
pub fn make_folder(path: &Path) -> io::Result<()> {
    let mut maker = fs::DirBuilder::new();
    maker.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker.create(path)
}

/// FNV-1a: quick, and the same from one run to the next.
pub fn digest(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Writes a file, and makes its folder if there is none. What was in the file
/// stays whole until the new text is complete. This waits for the disk, 4 ms on a Mac and
/// less than 1 ms on other systems.
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let path = &target(path);
    if let Some(folder) = path.parent() {
        make_folder(folder)?;
    }
    let fresh = named(path, ".new");
    let written = File::create(&fresh).and_then(|mut file| {
        file.write_all(text.as_ref())?;
        // Otherwise the new name can be on the disk before the text is. Without power in
        // between, there would be neither the old one nor the new one.
        file.sync_all()
    });
    let done = written.and_then(|()| fs::rename(&fresh, path));
    done.inspect_err(|_| {
        fs::remove_file(&fresh).ok();
    })
}

/// Where a file really is. Some people keep their settings elsewhere, with a link in this
/// place.
fn target(path: &Path) -> PathBuf {
    let mut place = path.to_owned();
    // More than that lead in a circle.
    for _ in 0..32 {
        let Ok(to) = fs::read_link(&place) else {
            break;
        };
        place = place.parent().map_or(to.clone(), |folder| folder.join(&to));
    }
    place
}

/// The path with something more at its end.
fn named(path: &Path, end: &str) -> PathBuf {
    let mut name = path.to_owned().into_os_string();
    name.push(end);
    name.into()
}

/// What is in a file, if there is one. It is an error if there may be one that cannot be
/// read right now.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut tries = 1;
    loop {
        match fs::read(path) {
            Ok(bytes) => return Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return if is_away(path) { Err(error) } else { Ok(None) };
            }
            Err(error) if tries == TRIES => return Err(error),
            Err(_) => thread::sleep(MOMENT),
        }
        tries += 1;
    }
}

/// Whether a file or its folder is a link to a place that is not there, such as one on a
/// drive that is not connected.
fn is_away(path: &Path) -> bool {
    let is_there = |folder: &Path| fs::metadata(folder).is_ok();
    let is_link = |folder: &&Path| fs::symlink_metadata(folder).is_ok();
    let place = target(path);
    let is_elsewhere = place != path && !place.parent().is_some_and(is_there);
    let mut folders = path.ancestors().skip(1);
    is_elsewhere
        || folders
            .find(is_link)
            .is_some_and(|folder| !is_there(folder))
}

/// A file that something is written to only once it is known what was in it.
#[derive(Clone)]
pub struct Document {
    path: PathBuf,
    /// Whether there is something in it that nobody could read, or not all of it.
    unread: Arc<AtomicBool>,
}

impl Document {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            unread: Arc::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether there is something in it that nobody could read.
    pub fn is_unread(&self) -> bool {
        self.unread.load(Ordering::Relaxed)
    }

    /// Reads it, if it is there and makes sense.
    pub fn load<T>(&self, read: impl FnOnce(&str) -> Result<T, String>) -> Option<T> {
        let bytes = self::read(&self.path).map_err(|error| error.to_string());
        let loaded = bytes.and_then(|bytes| {
            let Some(bytes) = bytes else {
                return Ok((None, true));
            };
            let text = String::from_utf8_lossy(&bytes);
            Ok((Some(read(&text)?), text.as_bytes() == bytes))
        });
        let (loaded, whole) = loaded.unwrap_or_else(|why| {
            report!("barrette: cannot read {}: {why}", self.path.display());
            (None, false)
        });
        self.unread.store(!whole, Ordering::Relaxed);
        loaded
    }

    /// Writes it. What nobody could read is put aside before.
    pub fn write(&self, text: &str) -> io::Result<()> {
        self.put_aside()?;
        write(&self.path, text)
    }

    /// Has what nobody could read go to a place where it stays, so that whoever wrote it can
    /// repair it.
    pub fn put_aside(&self) -> io::Result<()> {
        if self.is_unread() {
            self.set_aside()?;
            self.unread.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    fn set_aside(&self) -> io::Result<()> {
        let is_there = |path: &PathBuf| fs::symlink_metadata(path).is_ok();
        let there = [target(&self.path), self.path.clone()];
        let Some(path) = there.into_iter().find(is_there) else {
            return Ok(());
        };
        let more = (2..).map(|number| named(&path, &format!(".broken-{number}")));
        let mut names = std::iter::once(named(&path, ".broken")).chain(more);
        let aside = names.find(|name| !is_there(name)).unwrap_or_default();
        fs::rename(&path, &aside)?;
        report!("barrette: what could not be read is in {}", aside.display());
        Ok(())
    }
}

/// Something that is kept in a file of its own.
pub struct Kept {
    file: Document,
    /// What this version does not know in it.
    rest: Rest,
    /// Who writes it.
    disk: Disk,
    /// When it is to be written, if it changed.
    due: Option<f64>,
}

impl Kept {
    pub fn new(path: PathBuf, disk: &Disk) -> Self {
        Self {
            file: Document::new(path),
            rest: Rest::default(),
            disk: disk.clone(),
            due: None,
        }
    }

    /// Reads it, if it is there and makes sense. What it says that nobody knows here goes
    /// into it again.
    pub fn load<T: DeserializeOwned + Serialize>(&mut self) -> Option<T> {
        let (loaded, rest) = self.file.load(later::read)?;
        self.rest = rest;
        Some(loaded)
    }

    /// Reads it in another way.
    pub fn load_with<T>(&self, read: impl FnOnce(&str) -> Result<T, String>) -> Option<T> {
        self.file.load(read)
    }

    /// Whether there is something in it that nobody could read.
    pub fn is_unread(&self) -> bool {
        self.file.is_unread()
    }

    /// Forgets what it says that nobody knows here.
    pub fn forget_rest(&mut self) {
        self.rest = Rest::default();
    }

    /// Has it written at a time. More changes until then are written with it.
    pub fn changed(&mut self, due: f64) {
        self.due.get_or_insert(due);
    }

    /// When it has to be written.
    pub fn due(&self) -> Option<f64> {
        self.due
    }

    /// Has it written if it is time to.
    pub fn save<T: Serialize>(&mut self, now: f64, what: impl FnOnce() -> T) {
        let rest = std::mem::take(&mut self.rest);
        self.save_text(now, || later::write(&what(), &rest));
        self.rest = rest;
    }

    /// Has a text written if it is time to.
    pub fn save_text(&mut self, now: f64, text: impl FnOnce() -> serde_json::Result<String>) {
        if self.due.take_if(|due| *due <= now).is_none() {
            return;
        }
        let file = self.file.clone();
        match text() {
            Ok(text) => self.disk.change(file.path(), {
                let file = file.clone();
                move || file.write(&text)
            }),
            Err(error) => report!("barrette: {} stays as it was: {error}", file.path.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn folder(name: &str) -> PathBuf {
        let name = format!("barrette-files-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::remove_dir_all(&folder).ok();
        folder
    }

    #[test]
    fn changes_are_written_together_after_a_while() {
        let folder = folder("kept");
        let path = folder.join("deep/kept.json");
        let mut kept = Kept::new(path.clone(), &Disk::at_once());
        assert_eq!(kept.load::<Value>(), None);
        assert!(!kept.is_unread(), "there is none");
        kept.save_text(9.0, || unreachable!("nothing changed"));
        kept.changed(2.0);
        kept.changed(5.0);
        kept.save_text(1.0, || unreachable!("it is too early"));
        assert_eq!(kept.due(), Some(2.0), "the first change counts");
        kept.save(2.0, || "one");
        assert_eq!(kept.load(), Some(json!("one")));
        assert_eq!(kept.due(), None);
        let left = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(left, 1, "nothing else is left behind");
        fs::remove_dir_all(folder).ok();
    }

    /// Reads a file, and then writes something else to it.
    fn pass(path: &Path) -> Option<Value> {
        let mut kept = Kept::new(path.to_owned(), &Disk::at_once());
        let loaded = kept.load();
        kept.changed(0.0);
        kept.save(0.0, || "new");
        assert_eq!(fs::read_to_string(path).unwrap(), "\"new\"");
        loaded
    }

    #[test]
    fn what_cannot_be_read_is_set_aside_before_something_is_written() {
        let folder = folder("aside");
        let path = folder.join("kept.json");
        write(&path, "{\"panel\"").unwrap();
        assert!(
            Document::new(path.clone())
                .load(later::read::<Value>)
                .is_none()
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{\"panel\"",
            "it can be repaired"
        );
        assert_eq!(pass(&path), None);
        let aside = |end: &str| fs::read(named(&path, end));
        assert_eq!(aside(".broken").unwrap(), b"{\"panel\"");

        // Some of it can be read, but would not be the same when it is written again.
        fs::write(&path, b"[\"caf\xE9\"]").unwrap();
        assert_eq!(pass(&path), Some(json!(["caf\u{fffd}"])));
        assert_eq!(aside(".broken-2").unwrap(), b"[\"caf\xE9\"]");

        // What is fine is written over.
        assert_eq!(pass(&path), Some(json!("new")));
        assert!(aside(".broken-3").is_err());

        // Nobody can read a folder like that.
        fs::remove_file(&path).unwrap();
        fs::create_dir_all(path.join("inside")).unwrap();
        assert!(read(&path).is_err());
        assert_eq!(pass(&path), None);
        assert!(named(&path, ".broken-3").join("inside").is_dir());
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn what_cannot_be_written_leaves_nothing_behind() {
        let folder = folder("left");
        let path = folder.join("full");
        fs::create_dir_all(path.join("inside")).unwrap();
        assert!(write(&path, "text").is_err());
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_look_into_new_folders() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("private");
        write(&folder.join("deep/file"), "secret").unwrap();
        for folder in [folder.join("deep"), folder.clone()] {
            let mode = fs::metadata(&folder).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{}", folder.display());
        }
        // One that is there already belongs to somebody who knows why.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        write(&folder.join("other"), "text").unwrap();
        let mode = fs::metadata(&folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn links_to_files_stay_links() {
        let folder = folder("links");
        let (real, link) = (folder.join("real"), folder.join("link"));
        write(&real, "one").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, "two").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "two");
        // It may be there before the file, and say where that is from its own place.
        let early = folder.join("early");
        std::os::unix::fs::symlink("deep", folder.join("folder")).unwrap();
        fs::create_dir(folder.join("deep")).unwrap();
        std::os::unix::fs::symlink("folder/file", &early).unwrap();
        assert!(read(&early).unwrap().is_none());
        write(&early, "three").unwrap();
        assert_eq!(
            fs::read_to_string(folder.join("deep/file")).unwrap(),
            "three"
        );
        // What makes no sense there is set aside there, and the link still leads to it.
        fs::write(&early, "[").unwrap();
        pass(&early);
        assert_eq!(
            fs::read_to_string(folder.join("deep/file.broken")).unwrap(),
            "["
        );
        assert!(fs::symlink_metadata(&early).unwrap().is_symlink());
        fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_drive_that_is_away_is_not_a_file_that_is_missing() {
        use std::os::unix::fs::symlink;
        let folder = folder("away");
        let drive = folder.join("drive");
        make_folder(&drive.join("barrette")).unwrap();
        write(&drive.join("barrette/one"), "\"mine\"").unwrap();
        symlink(drive.join("barrette/one"), folder.join("one")).unwrap();
        symlink(drive.join("barrette"), folder.join("all")).unwrap();
        let (one, all) = (folder.join("one"), folder.join("all/one"));
        for path in [&one, &all] {
            assert!(read(path).unwrap().is_some());
        }
        assert!(read(&folder.join("all/other")).unwrap().is_none());
        fs::rename(&drive, folder.join("gone")).unwrap();
        for path in [&one, &all] {
            assert!(read(path).is_err(), "{}", path.display());
        }
        pass(&one);
        fs::rename(folder.join("gone"), &drive).unwrap();
        assert_eq!(
            fs::read_to_string(&all).unwrap(),
            "\"mine\"",
            "nobody touched it"
        );
        let aside = folder.join("one.broken");
        assert_eq!(
            fs::read_to_string(aside).unwrap(),
            "\"mine\"",
            "the link is there"
        );
        fs::remove_dir_all(folder).ok();
    }
}
