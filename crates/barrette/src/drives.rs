//! Looks at the files on the shelf, some of which may be on a drive that is not there now.

use crate::disk::Disk;
use barrette_platform::{Found, Message, Proxy, Seen};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

/// Where systems put drives that come and go, each in a folder of its own, and how many
/// folders are in between. Linux often has one for each person.
const PLACES: [(&str, usize); 4] = [
    ("/Volumes", 0),
    ("/mnt", 0),
    ("/media", 1),
    ("/run/media", 1),
];

/// Who looks at files, each at those on one drive. One that does not answer holds up nobody
/// but itself.
#[derive(Default)]
pub struct Drives(HashMap<PathBuf, Disk>);

impl Drives {
    /// Has files looked at. What there is to say comes as [`Message::Seen`], for each drive
    /// on its own. Only for the `first` time, files can be gone for good. Later, a program may
    /// be about to write one anew.
    pub fn look(&mut self, paths: Vec<String>, first: bool, proxy: &Proxy) {
        let mut drives: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for path in paths {
            // This may also tell apart two folders of one drive, which does no harm.
            let drive = Path::new(&path).components().take(3).collect();
            drives.entry(drive).or_default().push(path);
        }
        for (drive, paths) in drives {
            let (disk, proxy) = (self.0.entry(drive.clone()).or_default(), proxy.clone());
            // As with a file that is written, only the last time counts of those that wait.
            disk.change(&drive, move || {
                proxy.send(Message::Seen(see(&paths, first)));
                Ok(())
            });
        }
    }

    /// Waits until all of them have looked.
    #[cfg(test)]
    pub fn finish(&self) {
        self.0.values().for_each(Disk::finish);
    }
}

fn see(paths: &[String], first: bool) -> Seen {
    let mut seen = Seen::default();
    for path in paths {
        let (size, is_dir) = match fs::metadata(path) {
            Ok(about) => (about.len(), about.is_dir()),
            // It is there, whatever it is.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => (0, false),
            Err(error) => {
                let is_gone = error.kind() == io::ErrorKind::NotFound && !may_be_away(path);
                let list = if first && is_gone {
                    &mut seen.gone
                } else {
                    &mut seen.away
                };
                list.push(path.clone());
                continue;
            }
        };
        let path = path.clone();
        seen.here.push(Found { path, size, is_dir });
    }
    seen
}

/// Whether a file that was not found may come back with its drive. That is so unless its
/// drive is there and has everything else.
fn may_be_away(path: &str) -> bool {
    // Links are there even when they lead nowhere.
    let is_there = |path: &&Path| path.symlink_metadata().is_ok();
    let Some(there) = Path::new(path).ancestors().find(is_there) else {
        return true;
    };
    let depth = |path: &Path| path.components().count();
    let has_no_drive = PLACES.iter().any(|&(place, between)| {
        Path::new(path).starts_with(place) && depth(there) <= depth(Path::new(place)) + between
    });
    // Elsewhere, what a drive goes into is an empty folder without it.
    has_no_drive || fs::read_dir(there).map_or(true, |mut files| files.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn what_may_only_be_away_is_not_gone() {
        let root = std::env::temp_dir().join(format!("barrette-drives-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("home/folder")).unwrap();
        fs::create_dir_all(root.join("drive")).unwrap();
        fs::write(root.join("home/here"), "text").unwrap();
        let path = |name: &str| root.join(name).to_string_lossy().into_owned();
        let names = [
            "home/here",
            "home/folder",
            "home/gone",
            "home/other/gone",
            // Nothing is connected there.
            "drive/file",
            "drive/deep/file",
        ];
        let mut paths = names.map(path).to_vec();
        for (place, _) in PLACES {
            paths.push(format!("{place}/barrette-none/file"));
        }
        let mut drives = Drives::default();
        let mut look = |first| {
            let (sender, said) = channel();
            let proxy = Proxy::new(move |message| sender.send(message).unwrap());
            drives.look(paths.clone(), first, &proxy);
            drives.finish();
            drop(proxy);
            let mut all = Seen::default();
            for message in said.try_iter() {
                let Message::Seen(mut seen) = message else {
                    panic!("nothing else is said");
                };
                all.here.append(&mut seen.here);
                all.away.append(&mut seen.away);
                all.gone.append(&mut seen.gone);
            }
            all
        };
        let seen = look(true);
        let here = |at: usize, size, is_dir| Found {
            path: paths[at].clone(),
            size,
            is_dir,
        };
        assert_eq!(seen.here.len(), 2, "{seen:?}");
        assert_eq!(seen.here[0], here(0, 4, false));
        assert!(seen.here[1].is_dir);
        assert_eq!(seen.gone, paths[2..4]);
        assert_eq!(seen.away.len(), 6, "{seen:?}");
        let seen = look(false);
        assert_eq!((seen.gone.len(), seen.away.len()), (0, 8), "{seen:?}");
        fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_may_lead_to_a_drive() {
        let root = std::env::temp_dir().join(format!("barrette-links-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        for name in ["file", "folder"] {
            std::os::unix::fs::symlink(root.join("drive"), root.join(name)).unwrap();
        }
        for path in ["file", "folder/file"] {
            assert!(may_be_away(&root.join(path).to_string_lossy()), "{path}");
        }
        assert!(!may_be_away(&root.join("other").to_string_lossy()));
        fs::remove_dir_all(root).ok();
    }
}
