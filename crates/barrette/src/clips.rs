//! Keeps the clipboard history, and the pictures in it, as files.
//!
//! The history goes in a file named after the way it is kept: one for this
//! boot of the computer, or one for ever. Pictures go next to it, named by
//! what they contain, so the same picture is only kept once. So does the
//! formatting of text, named by the text.
//!
//! The history says where each of these files is, but only their names count, since the
//! folder may have come from another computer.

use crate::{
    disk::Disk,
    files::{self, Document},
};
use barrette_core::{
    clipboard::{ClipContent, ClipEntry, ClipboardHistory},
    later::{self, Rest},
    paths::file_name,
    settings::Keep,
};
use barrette_draw::Picture;
use barrette_platform::{Clip, Text};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

/// The longest side of the small copy of a picture, in pixels.
const THUMB_SIDE: usize = 100;
/// The longest side it is shown with.
const SHOWN_SIDE: usize = 96;
/// What every whole PNG ends with.
const PNG_END: &[u8] = b"IEND\xAE\x42\x60\x82";
/// The history that is kept for ever.
const FOREVER: &str = "forever.json";
/// What a history begins with that is kept for one start of the computer.
const BOOT: &str = "boot-";
/// What the names of files end with that go once no history has them. Others may be from a
/// later version.
const PARTS: [&str; 2] = [".png", ".styles"];

/// Whether there is a history in the folder that is kept for ever.
pub fn is_kept_forever(folder: &Path) -> bool {
    folder.join(FOREVER).exists()
}

/// Where the history and its pictures are kept. Whatever is done with the files there
/// happens one after the other, and nobody waits for it.
pub struct Store {
    folder: PathBuf,
    /// The file of the history, or none when it is not kept past this run.
    file: Option<Document>,
    /// The names of the files it may be in instead, because it was kept in another way or by
    /// an earlier version.
    others: Vec<String>,
    /// The names of histories of which even what makes no sense stays.
    spared: Vec<String>,
    /// What this version does not know in the history.
    rest: Rest,
    /// Whether there is a history that nobody could read.
    unread: bool,
    disk: Disk,
}

impl Store {
    /// A store that keeps nothing, for before the program knows where to keep things.
    pub fn nowhere() -> Self {
        Self {
            folder: PathBuf::new(),
            file: None,
            others: Vec::new(),
            spared: Vec::new(),
            rest: Rest::default(),
            unread: false,
            disk: Disk::default(),
        }
    }

    /// A store in `folder`, kept as `keep` says. `boots` are the names of this start of the
    /// computer. What an earlier version kept under another one goes on under the first.
    pub fn open(folder: &Path, keep: Keep, boots: &[String]) -> Self {
        let named = |boot: &str| format!("{BOOT}{}.json", safe(boot));
        let mut boots: Vec<String> = boots.iter().map(|boot| named(boot)).collect();
        if boots.is_empty() {
            boots.push(named("unknown"));
        }
        let forever = || String::from(FOREVER);
        let (names, spared) = match keep {
            Keep::Session => (Vec::new(), Vec::new()),
            Keep::Boot => ([boots.clone(), vec![forever()]].concat(), boots),
            Keep::Forever => {
                boots.insert(0, forever());
                (boots.clone(), boots)
            }
        };
        let mut names = names.into_iter();
        Self {
            folder: folder.to_path_buf(),
            file: names.next().map(|name| Document::new(folder.join(name))),
            others: names.collect(),
            spared,
            ..Self::nowhere()
        }
    }

    /// Has this one begin where another ends, as they have the same folder.
    pub fn after(mut self, other: &Self) -> Self {
        let path = |store: &Self| store.file.as_ref().map(|file| file.path().to_owned());
        if path(&self) == path(other) {
            // It is known already whether there is something in it that nobody could read.
            (self.file, self.unread) = (other.file.clone(), other.unread);
        } else if let Some(file) = other.file.clone() {
            // What was still to be written there goes into the file of this one.
            let path = file.path().to_owned();
            other.disk.change_first(&path, move || file.put_aside());
        }
        let rest = if self.file.is_some() {
            other.rest.clone()
        } else {
            // Nobody sees again what is not known here.
            Rest::default()
        };
        Self {
            rest,
            disk: other.disk.clone(),
            ..self
        }
    }

    /// Keeps the disk busy until somebody sends a word.
    #[cfg(test)]
    pub fn hold(&self) -> std::sync::mpsc::Sender<()> {
        self.disk.hold(true)
    }

    /// Waits until everything is written that has to be.
    pub fn finish(&self) {
        self.disk.finish();
    }

    /// Reads the history, or starts with none.
    pub fn load(&mut self) -> ClipboardHistory {
        let Some(file) = &self.file else {
            return ClipboardHistory::new(0);
        };
        let mut read: Option<(ClipboardHistory, Rest)> = file.load(later::read);
        self.unread = file.is_unread();
        let is_new = read.is_none() && !self.unread;
        if is_new {
            let others = self.others.iter();
            for other in others.map(|name| Document::new(self.folder.join(name))) {
                read = other.load(later::read);
                if other.is_unread() {
                    // Nothing is ever written there, and it goes once this one is.
                    self.unread = true;
                    let path = other.path().to_owned();
                    self.disk.change_first(&path, move || other.put_aside());
                }
                if read.is_some() {
                    break;
                }
            }
        }
        let Some((mut history, rest)) = read else {
            return ClipboardHistory::new(0);
        };
        self.rest = rest;
        history.rehash(&self.folder);
        if is_new {
            self.save(&history);
        }
        history
    }

    /// Writes the history, if it is kept at all. Something may have been deleted from it, so
    /// this does not wait for pictures.
    pub fn save(&self, history: &ClipboardHistory) {
        let Some(file) = &self.file else {
            return;
        };
        match later::write(history, &self.rest) {
            Ok(text) => {
                let to = file.clone();
                self.disk.change_first(file.path(), move || to.write(&text));
            }
            Err(error) => report!("barrette: could not save the clipboard history: {error}"),
        }
    }

    /// Removes the histories kept in other ways or for other boots, and the files that none
    /// of the entries has that are `kept`. As long as nobody could read a history, nothing
    /// goes, since it may have them.
    pub fn tidy<'a>(&self, kept: impl Iterator<Item = &'a ClipEntry>) {
        if self.unread {
            return;
        }
        let stored = kept.flat_map(|entry| entry.content.stored());
        let names = stored.chain(self.rest.texts()).map(file_name);
        let sweep = Sweep {
            folder: self.folder.clone(),
            file: self.file.as_ref().map(|file| file.path().to_owned()),
            others: self.others.clone(),
            spared: self.spared.clone(),
            names: names.collect(),
        };
        self.disk.later(move || sweep.run());
    }

    /// Removes what nobody can see here either: entries of later versions that are not
    /// pinned, and histories that nobody could read. Those that are `waiting` may still go
    /// back into the history.
    pub fn clear<'a>(
        &mut self,
        history: &'a ClipboardHistory,
        waiting: impl Iterator<Item = &'a ClipEntry>,
    ) {
        self.rest.retain_items(|entry| entry["pinned"] == true);
        self.save(history);
        self.unread = false;
        let spared = std::mem::take(&mut self.spared);
        self.tidy(history.iter().chain(waiting));
        self.spared = spared;
    }

    /// Keeps the formatting of text as a file, if it has any.
    pub fn add_text(&self, text: Text) -> ClipContent {
        let path = self.folder.join(format!(
            "{:016x}.styles",
            files::digest(text.plain.as_bytes())
        ));
        let has_styles = !text.styled.is_empty();
        let styles = has_styles.then(|| path.to_string_lossy().into_owned());
        self.disk.change(&path.clone(), move || {
            if has_styles {
                return write_styles(&path, &text.styled);
            }
            // There may be some from an earlier copy.
            match fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        });
        ClipContent::Text {
            text: text.plain,
            styles,
        }
    }

    /// Keeps a picture, and a small copy of it, as files. Then `done` gets what the history
    /// has to say about it, unless that did not work.
    pub fn add_image(
        &self,
        png: Vec<u8>,
        (width, height): (u32, u32),
        done: impl FnOnce(Option<ClipContent>) + Send + 'static,
    ) {
        let folder = self.folder.clone();
        // Not even the end leaves one of them half written.
        self.disk.later(move || {
            let content = write_image(&folder, &png, width, height);
            let content = content.inspect_err(|error| {
                report!("barrette: could not keep a copied picture: {error}");
            });
            done(content.ok());
        });
    }

    /// Reads small copies of pictures. `done` gets them with their files.
    pub fn read_thumbs(
        &self,
        paths: Vec<String>,
        done: impl FnOnce(Vec<(String, Option<Picture>)>) + Send + 'static,
    ) {
        self.disk.meanwhile(move || {
            let read = |path: String| {
                let picture = Picture::open(Path::new(&path), SHOWN_SIDE);
                (path, picture)
            };
            done(paths.into_iter().map(read).collect());
        });
    }

    /// What goes back on the clipboard. If that is in a file, there is nothing yet, and
    /// `done` gets it, unless it cannot be read.
    pub fn take_out(
        &self,
        content: &ClipContent,
        plain: bool,
        done: impl FnOnce(Option<Clip>) + Send + 'static,
    ) -> Option<Clip> {
        match content {
            ClipContent::Text {
                text,
                styles: Some(path),
            } if !plain => {
                let (plain, path) = (text.clone(), path.clone());
                self.disk.meanwhile(move || {
                    let styled = read_styles(&path);
                    done(Some(Clip::Text(Text { plain, styled })));
                });
                None
            }
            ClipContent::Text { text, .. } => Some(Clip::Text(text.clone().into())),
            ClipContent::Files { paths } => Some(Clip::Files(paths.clone())),
            &ClipContent::Image {
                ref path,
                width,
                height,
                ..
            } => {
                let path = path.clone();
                self.disk.meanwhile(move || {
                    let png = fs::read(path).inspect_err(|error| {
                        report!("barrette: could not read a kept picture: {error}");
                    });
                    done(png.ok().map(|png| Clip::Image { png, width, height }));
                });
                None
            }
        }
    }

    /// Removes the files of entries, unless one of those that are `kept` has them too.
    pub fn forget<'a>(&self, gone: &[ClipEntry], kept: impl Iterator<Item = &'a ClipEntry>) {
        let files = gone.iter().flat_map(|entry| entry.content.stored());
        let mut files: HashSet<&str> = files.collect();
        if files.is_empty() {
            return;
        }
        for file in kept.flat_map(|entry| entry.content.stored()) {
            files.remove(file);
        }
        for text in self.rest.texts() {
            let name = file_name(text);
            files.retain(|file| file_name(file) != name);
        }
        self.disk
            .erase(files.into_iter().map(PathBuf::from).collect());
    }
}

/// Goes through the folder and removes what is of no use any more.
struct Sweep {
    folder: PathBuf,
    /// See [`Store`] for these.
    file: Option<PathBuf>,
    others: Vec<String>,
    spared: Vec<String>,
    /// The files that the entries have.
    names: HashSet<String>,
}

impl Sweep {
    fn run(&self) {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let name = |file: &fs::DirEntry| file.file_name().to_string_lossy().into_owned();
        let files: Vec<_> = files.map(|file| (file.path(), name(&file))).collect();
        // Whatever is in a history that nobody could read may have them.
        let all_stay = files.iter().any(|(_, name)| self.is_spared(name));
        for (path, name) in files {
            let stays = if name.starts_with(BOOT) || name.starts_with(FOREVER) {
                self.is_history(&path, &name)
            } else if PARTS.iter().any(|end| name.ends_with(end)) {
                all_stay || self.names.contains(&name)
            } else {
                // Something kept it from being written to its end.
                !name.ends_with(".new")
            };
            if !stays {
                fs::remove_file(&path).ok();
            }
        }
    }

    /// Whether this was a history that made no sense.
    fn is_spared(&self, name: &str) -> bool {
        let ends = self
            .spared
            .iter()
            .filter_map(|of| name.strip_prefix(of.as_str()));
        ends.into_iter().any(|end| end.starts_with(".broken"))
    }

    fn is_history(&self, path: &Path, name: &str) -> bool {
        let Some(file) = &self.file else {
            return false;
        };
        // Everything is in one of the others until this one could be written.
        let is_other = || self.others.iter().any(|other| other == name);
        file == path || self.is_spared(name) || (is_other() && !file.exists())
    }
}

fn write_image(folder: &Path, png: &[u8], width: u32, height: u32) -> io::Result<ClipContent> {
    let digest = files::digest(png);
    let path = folder.join(format!("{digest:016x}.png"));
    let thumbnail = folder.join(format!("{digest:016x}.thumb.png"));
    // Earlier versions could leave half of one behind.
    if !fs::read(&thumbnail).is_ok_and(|small| small.ends_with(PNG_END)) {
        // This comes first, since one that is too large is not kept at all.
        let small = Picture::decode(png, THUMB_SIDE)
            .ok_or_else(|| io::Error::other("it is too large, or no picture"))?;
        files::write(&thumbnail, small.pixels().to_png())?;
    }
    if !fs::metadata(&path).is_ok_and(|about| about.len() == png.len() as u64) {
        files::write(&path, png)?;
    }
    Ok(ClipContent::Image {
        width,
        height,
        size: png.len() as u64,
        path: path.to_string_lossy().into_owned(),
        thumbnail: thumbnail.to_string_lossy().into_owned(),
        digest,
    })
}

/// The formatting that a file has, in each of its types.
fn read_styles(path: &str) -> Vec<(String, Vec<u8>)> {
    let read = fs::read(path).and_then(|file| {
        let styles: Vec<(String, String)> = serde_json::from_slice(&file)?;
        Ok(styles)
    });
    let styles = read.unwrap_or_else(|error| {
        report!("barrette: could not read the formatting: {error}");
        Vec::new()
    });
    let bytes = |text: String| text.chars().map(|c| c as u8).collect();
    styles
        .into_iter()
        .map(|(kind, text)| (kind, bytes(text)))
        .collect()
}

/// Writes formatting to a file. Each of its bytes becomes the character with that
/// number, since not all of it is text.
fn write_styles(path: &Path, styles: &[(String, Vec<u8>)]) -> io::Result<()> {
    let text = |bytes: &[u8]| bytes.iter().map(|&byte| char::from(byte)).collect();
    let styles: Vec<(&str, String)> = styles
        .iter()
        .map(|(kind, bytes)| (kind.as_str(), text(bytes)))
        .collect();
    files::write(path, &serde_json::to_string(&styles)?)
}

/// Letters, digits, dots and dashes only, so it can name a file.
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::mpsc::{Receiver, channel};

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("barrette-clips-{}-{name}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        folder
    }

    /// A store that is done with everything when it says so.
    fn open(folder: &Path, keep: Keep, boot: &str) -> Store {
        let store = Store::open(folder, keep, &[boot.to_owned()]);
        store.finish();
        store
    }

    fn text(text: &str) -> ClipContent {
        ClipContent::plain(text)
    }

    /// Has a picture kept, which is different for every `side`.
    fn picture(store: &Store, side: u32) -> Receiver<Option<ClipContent>> {
        let png = barrette_draw::Pixmap::new(side as usize, side as usize).to_png();
        let (kept, sent) = channel();
        store.add_image(png, (side, side), move |content| {
            kept.send(content).unwrap();
        });
        sent
    }

    #[test]
    fn what_was_deleted_can_be_copied_again_at_once() {
        let folder = folder("again");
        let store = Store::open(&folder, Keep::Forever, &[]);
        let styled = || Text {
            plain: "hello".into(),
            styled: vec![("html".into(), b"<b>hello</b>".to_vec())],
        };
        let mut history = ClipboardHistory::new(0);
        history.push(picture(&store, 3).recv().unwrap().unwrap(), None, 1);
        history.push(store.add_text(styled()), None, 2);
        let gone = history.clear(false);
        assert_eq!(gone.len(), 2);

        let slow = store.hold();
        store.forget(&gone, history.iter());
        let copied = picture(&store, 3);
        let text = store.add_text(styled());
        slow.send(()).unwrap();
        let picture = copied.recv().unwrap().unwrap();
        store.finish();
        for file in picture.stored().chain(text.stored()) {
            assert!(Path::new(file).exists(), "{file}");
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_history_comes_back_for_the_same_boot_and_goes_with_the_next() {
        let folder = folder("boot");
        let store = open(&folder, Keep::Boot, "2026-12-24 08:00");
        let mut history = ClipboardHistory::new(0);
        history.push(text("hello"), None, 1);
        store.save(&history);
        assert_eq!(
            open(&folder, Keep::Boot, "2026-12-24 08:00").load().len(),
            1
        );
        let mut later = open(&folder, Keep::Boot, "2026-12-25 09:00");
        assert!(later.load().is_empty());
        let history = later.load();
        later.tidy(history.iter());
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            0,
            "the old boot's file is gone"
        );
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_history_goes_on_under_a_better_name() {
        let folder = folder("renamed");
        let names = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        let mut history = ClipboardHistory::new(0);
        history.push(text("hello"), None, 1);
        let before = open(&folder, Keep::Boot, "1797908098");
        before.save(&history);
        before.finish();
        let both = names(&["24DF6410-8DEF", "1797908098"]);
        let mut store = Store::open(&folder, Keep::Boot, &both);
        assert_eq!(store.load().len(), 1);
        history.push(text("again"), None, 2);
        store.save(&history);
        store.tidy(history.iter());
        store.finish();
        // The clock was set right, which changes the old name and not the new one.
        let both = names(&["24DF6410-8DEF", "1797908099"]);
        let mut store = Store::open(&folder, Keep::Boot, &both);
        assert_eq!(store.load().len(), 2);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_session_keeps_nothing() {
        let folder = folder("session");
        let mut store = open(&folder, Keep::Session, "now");
        let mut history = ClipboardHistory::new(0);
        history.push(text("hello"), None, 1);
        store.save(&history);
        assert!(!folder.exists());
        assert!(store.load().is_empty());
    }

    #[test]
    fn a_picture_is_kept_as_files_until_its_last_entry_is_forgotten() {
        let folder = folder("picture");
        let store = open(&folder, Keep::Forever, "now");
        let content = picture(&store, 3).recv().unwrap().unwrap();
        let ClipContent::Image {
            path, thumbnail, ..
        } = &content
        else {
            panic!("not a picture");
        };
        assert!(Path::new(path).exists() && Path::new(thumbnail).exists());
        let mut history = ClipboardHistory::new(0);
        history.push(content.clone(), None, 1);
        history.push(text("between"), None, 2);
        let picture = [history.get(1).unwrap().clone()];
        store.forget(&picture, history.iter());
        assert!(Path::new(path).exists(), "an entry still shows it");
        history.remove(picture[0].id);
        store.forget(&picture, history.iter());
        assert!(!Path::new(path).exists() && !Path::new(thumbnail).exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn pictures_and_formatting_are_found_after_the_folder_was_moved() {
        let (before, after) = (folder("before"), folder("after"));
        let store = open(&before, Keep::Forever, "now");
        let mut history = ClipboardHistory::new(0);
        history.push(picture(&store, 3).recv().unwrap().unwrap(), None, 1);
        let styled = vec![("text/html".into(), b"<b>bold</b>".to_vec())];
        let plain = "bold".into();
        history.push(store.add_text(Text { plain, styled }), None, 2);
        store.save(&history);
        store.finish();
        fs::rename(&before, &after).unwrap();

        let mut store = open(&after, Keep::Forever, "now");
        let history = store.load();
        store.tidy(history.iter());
        store.finish();
        let stored = history.iter().flat_map(|entry| entry.content.stored());
        let stored: Vec<&Path> = stored.map(Path::new).collect();
        assert_eq!(stored.len(), 3, "the text, the picture and the small copy");
        for file in stored {
            assert!(file.starts_with(&after) && file.exists(), "{file:?}");
        }
        fs::remove_dir_all(&after).unwrap();
    }

    #[test]
    fn half_a_picture_is_not_used_again() {
        let folder = folder("half");
        let store = open(&folder, Keep::Forever, "now");
        let content = picture(&store, 8).recv().unwrap().unwrap();
        let whole: Vec<Vec<u8>> = content
            .stored()
            .map(|file| fs::read(file).unwrap())
            .collect();
        for (file, whole) in content.stored().zip(&whole) {
            fs::write(file, &whole[..whole.len() / 2]).unwrap();
        }
        let again = picture(&store, 8).recv().unwrap().unwrap();
        assert_eq!(again, content);
        for (file, whole) in content.stored().zip(&whole) {
            assert!(fs::read(file).unwrap() == *whole, "{file}");
        }
        assert_eq!(
            fs::read_dir(&folder).unwrap().count(),
            2,
            "and nothing else"
        );
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_cannot_be_shown_leaves_nothing_behind() {
        let folder = folder("unshown");
        let store = open(&folder, Keep::Forever, "now");
        let (kept, sent) = channel();
        let content = b"no picture".to_vec();
        store.add_image(content, (4, 4), move |content| kept.send(content).unwrap());
        assert_eq!(sent.recv().unwrap(), None);
        assert!(!folder.exists());
    }

    #[test]
    fn tidying_keeps_the_pictures_that_are_shown() {
        let folder = folder("tidy");
        let store = open(&folder, Keep::Forever, "now");
        let [shown, lost] = [2, 4].map(|side| picture(&store, side).recv().unwrap().unwrap());
        let mut history = ClipboardHistory::new(0);
        history.push(shown.clone(), None, 1);
        store.save(&history);
        store.tidy(history.iter());
        let exists = |content: &ClipContent| match content {
            ClipContent::Image { path, .. } => Path::new(path).exists(),
            _ => false,
        };
        assert!(exists(&shown) && !exists(&lost));
        assert!(folder.join("forever.json").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    /// The names of the files in the folder that begin like that.
    fn names(folder: &Path, begin: &str) -> Vec<String> {
        let files = fs::read_dir(folder).unwrap().flatten();
        let names = files.map(|file| file.file_name().to_string_lossy().into_owned());
        let mut names: Vec<_> = names.filter(|name| name.starts_with(begin)).collect();
        names.sort();
        names
    }

    fn json(file: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
    }

    /// What version 0.2.2 has written on another computer, with its files.
    fn old_history(folder: &Path) -> Value {
        let there = "/Users/sam/Library/Application Support/Barrette/clipboard";
        for file in [
            "00000000000000aa.png",
            "00000000000000aa.thumb.png",
            "00000000000000bb.styles",
        ] {
            files::write(&folder.join(file), "[]").unwrap();
        }
        json!({
            "entries": [
                {
                    "id": 3,
                    "content": {
                        "kind": "image", "width": 20, "height": 10, "size": 2,
                        "path": format!("{there}/00000000000000aa.png"),
                        "thumbnail": "C:\\Barrette\\clipboard\\00000000000000aa.thumb.png",
                        "digest": 170,
                    },
                    "created": 3, "lastUsed": 5, "pinned": true,
                    "sourceApp": "Preview", "preview": "Image 20×10",
                },
                {
                    "id": 2,
                    "content": {
                        "kind": "text", "text": "hello",
                        "styles": format!("{there}/00000000000000bb.styles"),
                    },
                    "created": 2, "lastUsed": 2, "pinned": false, "secret": true,
                    "sourceApp": null, "preview": "hello",
                },
                {
                    "id": 1,
                    "content": { "kind": "files", "paths": ["/Users/sam/a.txt"] },
                    "created": 1, "lastUsed": 1, "pinned": false,
                    "sourceApp": null, "preview": "a.txt",
                },
            ],
            "next_id": 4,
            "max_entries": 0,
        })
    }

    #[test]
    fn a_history_from_another_computer_has_its_pictures() {
        let folder = folder("moved");
        let mut old = old_history(&folder);
        files::write(&folder.join(FOREVER), old.to_string()).unwrap();
        let mut store = open(&folder, Keep::Forever, "now");
        let history = store.load();
        store.tidy(history.iter());
        assert_eq!(names(&folder, "0").len(), 3, "nothing is gone");
        let stored: Vec<_> = history
            .iter()
            .flat_map(|entry| entry.content.stored())
            .collect();
        assert_eq!(stored.len(), 3);
        assert!(
            stored.iter().all(|file| Path::new(file).exists()),
            "{stored:?}"
        );
        store.save(&history);
        let place = |name: &str| json!(folder.join(name).to_string_lossy());
        old["entries"][0]["content"]["path"] = place("00000000000000aa.png");
        old["entries"][0]["content"]["thumbnail"] = place("00000000000000aa.thumb.png");
        old["entries"][1]["content"]["styles"] = place("00000000000000bb.styles");
        assert_eq!(json(&folder.join(FOREVER)), old, "the rest is as it was");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_a_later_version_has_kept_stays_until_the_history_is_cleared() {
        let folder = folder("later");
        let mut file = old_history(&folder);
        for (name, id, pinned) in [("cc", 8, false), ("dd", 9, true)] {
            let name = format!("{name}.png");
            files::write(&folder.join(&name), "").unwrap();
            let drawing = json!({ "kind": "drawing", "picture": format!("/there/{name}") });
            let entry = json!({ "id": id, "content": drawing, "pinned": pinned });
            file["entries"].as_array_mut().unwrap().insert(1, entry);
        }
        files::write(&folder.join("ee.drawing"), "").unwrap();
        file["entries"][0]["colour"] = json!("red");
        file["groups"] = json!(["work"]);
        file["next_id"] = json!(10);
        files::write(&folder.join(FOREVER), file.to_string()).unwrap();

        let mut store = open(&folder, Keep::Forever, "now");
        let mut history = store.load();
        assert_eq!(history.len(), 3, "the others are fine");
        history.push(text("new"), None, 9);
        store.save(&history);
        store.tidy(history.iter());
        let after = json(&folder.join(FOREVER));
        let ids = |file: &Value| -> Vec<u64> {
            let entries = file["entries"].as_array().unwrap().iter();
            entries.map(|entry| entry["id"].as_u64().unwrap()).collect()
        };
        assert_eq!(ids(&after), [10, 3, 9, 8, 2, 1]);
        assert_eq!(after["entries"][1]["colour"], "red");
        assert_eq!(after["groups"], json!(["work"]));
        assert_eq!(names(&folder, "").len(), 7, "all of the files are there");

        let gone = history.clear(true);
        store.forget(&gone, history.iter());
        store.clear(&history, std::iter::empty());
        assert_eq!(ids(&json(&folder.join(FOREVER))), [3, 9]);
        let left = [
            "00000000000000aa.png",
            "00000000000000aa.thumb.png",
            "dd.png",
            "ee.drawing",
            FOREVER,
        ];
        assert_eq!(names(&folder, ""), left);
        let session = open(&folder, Keep::Session, "now").after(&store);
        session.tidy(std::iter::empty());
        assert_eq!(names(&folder, ""), ["ee.drawing"]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_history_that_makes_no_sense_costs_nothing() {
        let folder = folder("broken");
        old_history(&folder);
        let broken = "{\"entries\": [{\"id\": 1,";
        files::write(&folder.join(FOREVER), broken).unwrap();
        let mut store = open(&folder, Keep::Forever, "now");
        let mut history = store.load();
        store.tidy(history.iter());
        assert!(history.is_empty());
        assert_eq!(fs::read_to_string(folder.join(FOREVER)).unwrap(), broken);
        history.push(text("new"), None, 1);
        store.save(&history);

        // At the next start, too.
        let mut store = open(&folder, Keep::Forever, "now");
        let history = store.load();
        assert_eq!(history.len(), 1);
        store.tidy(history.iter());
        let aside = "forever.json.broken";
        assert_eq!(fs::read_to_string(folder.join(aside)).unwrap(), broken);
        assert_eq!(names(&folder, "0").len(), 3);

        // Somebody sets how it is kept to what it was, while the disk is busy.
        files::write(&folder.join(FOREVER), "[").unwrap();
        let mut store = Store::open(&folder, Keep::Forever, &[]);
        store.load();
        let go = store.hold();
        let mut store = Store::open(&folder, Keep::Forever, &[]).after(&store);
        store.save(&history);
        store.tidy(history.iter());
        go.send(()).unwrap();
        store.finish();
        assert_eq!(names(&folder, "f").len(), 3);
        assert_eq!(names(&folder, "0").len(), 3);

        // It may say whatever somebody wants to be gone.
        store.clear(&history, std::iter::empty());
        assert_eq!(names(&folder, ""), [FOREVER]);
        assert_eq!(store.load().len(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_history_goes_on_when_it_is_kept_in_another_way() {
        let folder = folder("ways");
        let old = old_history(&folder);
        let boot = "boot-now.json";
        for (from, to, keep) in [(boot, FOREVER, Keep::Forever), (FOREVER, boot, Keep::Boot)] {
            files::write(&folder.join(from), old.to_string()).unwrap();
            files::write(&folder.join("boot-before.json"), "{}").unwrap();
            let mut store = open(&folder, keep, "now");
            let history = store.load();
            store.tidy(history.iter());
            assert_eq!(history.len(), 3, "{to}");
            assert_eq!(names(&folder, "f").len() + names(&folder, "b").len(), 1);
            assert_eq!(json(&folder.join(to))["entries"][2], old["entries"][2]);
            assert_eq!(names(&folder, "0").len(), 3);
            fs::remove_file(folder.join(to)).unwrap();
        }

        // An earlier version has kept one under another name, and nobody can read it.
        files::write(&folder.join("boot-1797908098.json"), "[").unwrap();
        for _ in 0..2 {
            let names = ["now", "1797908098"].map(String::from);
            let mut store = Store::open(&folder, Keep::Boot, &names);
            let mut history = store.load();
            store.tidy(history.iter());
            history.push(text("new"), None, 1);
            store.save(&history);
            store.finish();
        }
        assert_eq!(
            names(&folder, "b"),
            ["boot-1797908098.json.broken", "boot-now.json"]
        );
        assert_eq!(names(&folder, "0").len(), 3);
        fs::remove_file(folder.join("boot-1797908098.json.broken")).unwrap();

        // While Barrette runs, and what is there makes no sense.
        files::write(&folder.join(boot), "[").unwrap();
        let mut first = open(&folder, Keep::Boot, "now");
        let history = first.load();
        let next = open(&folder, Keep::Forever, "now").after(&first);
        next.save(&history);
        next.tidy(history.iter());
        assert_eq!(names(&folder, "b"), ["boot-now.json.broken"]);
        assert_eq!(names(&folder, "0").len(), 3);
        // Then somebody wants none of it to be kept.
        let last = open(&folder, Keep::Session, "now").after(&next);
        last.save(&history);
        last.tidy(history.iter());
        assert!(names(&folder, "").is_empty());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_other_history_stays_until_this_one_is_written() {
        let folder = folder("unwritten");
        files::write(
            &folder.join("boot-now.json"),
            old_history(&folder).to_string(),
        )
        .unwrap();
        // Nobody can write to a folder like that.
        fs::create_dir_all(folder.join("forever.json.new/inside")).unwrap();
        let mut store = open(&folder, Keep::Forever, "now");
        let history = store.load();
        assert_eq!(history.len(), 3);
        store.tidy(history.iter());
        assert_eq!(names(&folder, "b"), ["boot-now.json"]);
        fs::remove_dir_all(&folder).unwrap();
    }
}
