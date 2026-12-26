//! How one Barrette reaches the other that runs already on macOS and Linux: through a
//! socket in a folder that only the same person can open.

use crate::{line, paths::NAME};
use std::{
    fs::{self, DirBuilder, Permissions},
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

/// Reaches the Barrette that runs. If there is none, that fails.
pub(crate) fn connect(name: &str, folder: &Path) -> io::Result<UnixStream> {
    patient(UnixStream::connect(path(name, folder))?, line::WAIT)
}

/// Waits for those who connect.
pub(crate) struct Listener {
    socket: UnixListener,
}

impl Listener {
    /// Makes the socket. This fails if somebody answers there already.
    pub fn new(folder: &Path) -> io::Result<Self> {
        if connect(NAME, folder).is_ok() {
            return Err(ErrorKind::AddrInUse.into());
        }
        // One that nobody answers was left behind by a program that was killed.
        close(folder);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let path = path(NAME, folder);
        let socket = UnixListener::bind(&path)?;
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        Ok(Self { socket })
    }

    /// Waits until somebody connects. What they say can be read, and what is
    /// written is the answer.
    pub fn accept(&mut self) -> io::Result<UnixStream> {
        patient(self.socket.accept()?.0, line::TURN)
    }
}

/// Whether there is no socket.
pub(crate) fn is_gone(folder: &Path) -> bool {
    path(NAME, folder)
        .symlink_metadata()
        .is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

/// Takes the socket away, so that nobody tries to connect to it.
pub(crate) fn close(folder: &Path) {
    fs::remove_file(path(NAME, folder)).ok();
}

/// Waits so long for every part of what the other end says, and until it listens.
fn patient(stream: UnixStream, patience: Duration) -> io::Result<UnixStream> {
    stream.set_read_timeout(Some(patience))?;
    stream.set_write_timeout(Some(patience))?;
    Ok(stream)
}

fn path(name: &str, folder: &Path) -> PathBuf {
    folder.join(format!("{}.sock", name.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_listens() {
        // The whole path of a socket has to fit into about a hundred letters.
        let folder = PathBuf::from(format!("/tmp/barrette-socket-{}", std::process::id()));
        assert!(connect(NAME, &folder).is_err());
        let first = Listener::new(&folder).unwrap();
        let mode = fs::metadata(path(NAME, &folder))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let second = Listener::new(&folder).err().map(|error| error.kind());
        assert_eq!(second, Some(ErrorKind::AddrInUse));
        drop(first);
        assert!(
            path(NAME, &folder).exists(),
            "it stays when a program is killed"
        );
        // A program that another test starts has it open too, until it really runs.
        let mut tries = 0..500;
        while connect(NAME, &folder).is_ok() && tries.next().is_some() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(connect(NAME, &folder).is_err());
        assert!(Listener::new(&folder).is_ok());
        close(&folder);
        assert!(!path(NAME, &folder).exists());
        fs::remove_dir(&folder).unwrap();
    }
}
