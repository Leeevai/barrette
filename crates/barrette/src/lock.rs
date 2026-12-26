//! Sees to it that only one Barrette writes to its files.
//!
//! The socket that commands go through cannot do that. It is gone as soon as Barrette begins to
//! end, while it still writes, and some tools that clean up take it away before.

use crate::files;
use barrette_platform::Said;
use std::{
    fs::{File, TryLockError},
    path::Path,
    thread,
    time::{Duration, Instant},
};

/// How long one that ends may take to write everything.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long to wait before looking again.
const STEP: Duration = Duration::from_millis(50);

/// Something that only one program can have at a time. The system takes it back when that
/// program ends, however it does.
pub struct Lock {
    _file: Option<File>,
}

impl Lock {
    /// Waits until no other Barrette has it, or until that one answers what `ask` asks: it may
    /// have begun only now. If this system knows nothing like that, nobody has to wait.
    pub fn take(folder: &Path, ask: impl Fn() -> Option<Said>) -> Result<Self, Said> {
        Self::take_within(PATIENCE, folder, ask)
    }

    fn take_within(
        patience: Duration,
        folder: &Path,
        ask: impl Fn() -> Option<Said>,
    ) -> Result<Self, Said> {
        let path = folder.join("lock");
        let mut options = File::options();
        options.write(true).create(true).truncate(false);
        let file = files::make_folder(folder).and_then(|()| options.open(&path));
        let file = match file {
            Ok(file) => file,
            Err(error) => return Ok(Self::without(&path, &error)),
        };
        let begin = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: Some(file) }),
                Err(TryLockError::Error(error)) => return Ok(Self::without(&path, &error)),
                Err(TryLockError::WouldBlock) => {}
            }
            if let Some(said) = ask() {
                return Err(said);
            }
            if begin.elapsed() >= patience {
                return Err(Err("it runs already, but does not answer".into()));
            }
            thread::sleep(STEP);
        }
    }

    fn without(path: &Path, error: &std::io::Error) -> Self {
        report!("barrette: cannot lock {}: {error}", path.display());
        Self { _file: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs};

    #[test]
    fn only_one_has_it() {
        let folder = std::env::temp_dir().join(format!("barrette-lock-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        let take = |patience| Lock::take_within(patience, &folder, || None);
        let first = take(Duration::ZERO).unwrap();
        assert!(take(STEP).is_err_and(|said| said.is_err()));
        // It has only begun, and answers soon.
        let asked = Cell::new(0);
        let answer = || {
            asked.set(asked.get() + 1);
            (asked.get() == 3).then(|| Ok("done".into()))
        };
        let said = Lock::take_within(100 * PATIENCE, &folder, answer).err();
        assert_eq!(said, Some(Ok("done".into())));
        let next = {
            let folder = folder.clone();
            thread::spawn(move || Lock::take_within(100 * PATIENCE, &folder, || None).is_ok())
        };
        thread::sleep(2 * STEP);
        assert!(!next.is_finished(), "it waits until the first one is done");
        drop(first);
        assert!(next.join().unwrap());

        // Something is better than nothing.
        let file = folder.join("file");
        fs::write(&file, "").unwrap();
        assert!(Lock::take(&file, || None).is_ok());
        fs::remove_dir_all(folder).ok();
    }
}
