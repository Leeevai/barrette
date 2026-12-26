//! Work with files that nothing waits for.
//!
//! A slow disk or a virus scanner can take a second for a few lines of text, and the panel
//! must not stand still for that long.

use crate::files;
use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    slice,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// How long the end of the program waits for a disk that does not answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long the end waits before it tries something for the last time. On Windows, whoever
/// looks into a file keeps others from it for a moment.
const MOMENT: Duration = Duration::from_millis(100);
/// How long to wait before something is written again that could not be, at first and at
/// most. Every time, the wait is twice as long.
const AGAIN: (Duration, Duration) = if cfg!(test) {
    (Duration::from_millis(20), Duration::from_millis(80))
} else {
    (Duration::from_secs(30), Duration::from_secs(15 * 60))
};

/// Does one thing after another, in the order in which they were asked for, but erases
/// first. What cannot be written is tried again after a while. Its thread is only there
/// while there is something to do.
#[derive(Clone, Default)]
pub struct Disk(Arc<Shared>);

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    /// Told whenever the thread is done with something.
    done: Condvar,
    /// Told when there is more to do while the thread rests.
    more: Condvar,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Task>,
    /// The file that the thread is about to change, until something newer is to happen to it.
    now: Option<PathBuf>,
    /// What could not be written, when that is tried again, and how often it was.
    failed: Vec<Task>,
    again: Option<Instant>,
    tries: u32,
    /// Whether the thread waits for that time.
    rests: bool,
    /// Since when the thread does what it does right now, if there is one.
    works: Option<Instant>,
    /// Whether the end of the program has to wait for that.
    matters: bool,
    /// Which thread it is. An earlier one may still wait for an answer that nobody needs.
    turn: u64,
    /// Whether the program begins to end, and whether this is the last try then.
    closes: bool,
    last: bool,
    /// Whether the program ends.
    ends: bool,
    /// Whether the disk did not answer then.
    hangs: bool,
}

struct Task {
    /// The file, if this is only about what is in one.
    file: Option<PathBuf>,
    /// Whether nothing that waits may come before it.
    first: bool,
    /// Whether it has to be done before the program ends.
    matters: bool,
    work: Work,
}

/// What is to be done. If it is about a file and does not work, it is done once more later.
type Work = Box<dyn FnMut() -> io::Result<()> + Send>;

/// Something that is done once, whatever comes of it.
fn once(work: impl FnOnce() + Send + 'static) -> Work {
    let mut work = Some(work);
    Box::new(move || {
        if let Some(work) = work.take() {
            work();
        }
        Ok(())
    })
}

impl Queue {
    /// Forgets what did not work, since something newer is to happen to these files.
    fn give_up(&mut self, files: &[PathBuf]) {
        let about = |file: &Option<PathBuf>| file.as_ref().is_some_and(|f| files.contains(f));
        self.failed.retain(|task| !about(&task.file));
        self.now.take_if(|now| files.contains(now));
    }

    /// Has everything done once more that did not work.
    fn try_again(&mut self) {
        self.waiting.extend(std::mem::take(&mut self.failed));
    }

    /// Takes in that something did not work.
    fn fail(&mut self, task: Task, error: &io::Error) {
        let Some(file) = &task.file else {
            return;
        };
        report!("barrette: could not write {}: {error}", file.display());
        if self.now.take().is_some() {
            self.failed.push(task);
            let wait = AGAIN.0 * (1 << self.tries.min(10));
            let next = Instant::now() + wait.min(AGAIN.1);
            self.again.get_or_insert(next);
        }
    }
}

impl Disk {
    /// One that does everything at once, for tests that look at files.
    #[cfg(test)]
    pub fn at_once() -> Self {
        let disk = Self::default();
        disk.finish();
        disk
    }

    /// Keeps it busy until somebody sends a word. Returns once it is.
    #[cfg(test)]
    pub fn hold(&self, matters: bool) -> std::sync::mpsc::Sender<()> {
        use std::sync::mpsc::channel;
        const LONG: Duration = Duration::from_secs(20);
        let (go, waits) = channel::<()>();
        let (begin, begun) = channel();
        let work = move || {
            begin.send(()).ok();
            waits.recv_timeout(LONG).ok();
        };
        if matters {
            self.later(work);
        } else {
            self.meanwhile(work);
        }
        begun.recv_timeout(LONG).unwrap();
        go
    }

    /// Writes a file. If the same one still waits to be written, only the new text is.
    pub fn write(&self, path: &Path, text: String) {
        let file = path.to_owned();
        self.change(path, move || files::write(&file, &text));
    }

    /// Changes what is in a file, unless that is changed once more or erased before. If it
    /// does not work, it is done again after a while.
    pub fn change(&self, path: &Path, work: impl FnMut() -> io::Result<()> + Send + 'static) {
        self.add(Task {
            file: Some(path.to_owned()),
            first: false,
            matters: true,
            work: Box::new(work),
        });
    }

    /// Changes a file in the same way, but before anything else that waits, since something
    /// in it has to go.
    pub fn change_first(&self, path: &Path, work: impl FnMut() -> io::Result<()> + Send + 'static) {
        self.first(&[path.to_owned()], Some(path.to_owned()), Box::new(work));
    }

    /// Removes files before anything else that waits. What was still to be written to them
    /// never is.
    pub fn erase(&self, paths: Vec<PathBuf>) {
        let files = paths.clone();
        let erase = move || {
            for file in files {
                fs::remove_file(file).ok();
            }
        };
        self.first(&paths, None, once(erase));
    }

    fn first(&self, files: &[PathBuf], file: Option<PathBuf>, work: Work) {
        let mut queue = self.0.lock();
        let about = |task: &Task| task.file.as_ref().is_some_and(|file| files.contains(file));
        queue.waiting.retain(|task| !about(task));
        queue.give_up(files);
        queue.waiting.push_front(Task {
            file,
            first: true,
            matters: true,
            work,
        });
        self.begin(queue);
    }

    /// Does something that has to be done before the program ends.
    pub fn later(&self, work: impl FnOnce() + Send + 'static) {
        self.add(Task {
            file: None,
            first: false,
            matters: true,
            work: once(work),
        });
    }

    /// Does something that is of no use any more once the program ends.
    pub fn meanwhile(&self, work: impl FnOnce() + Send + 'static) {
        self.add(Task {
            file: None,
            first: false,
            matters: false,
            work: once(work),
        });
    }

    /// Waits until everything that matters is done, unless the disk does not answer. From
    /// then on, there is no thread, and whoever asks for something waits for it.
    pub fn finish(&self) {
        let mut queue = self.0.lock();
        queue.closes = true;
        queue.waiting.retain(|task| task.matters);
        queue.try_again();
        if !queue.matters {
            // Another thread does the rest, however long this one still takes.
            queue.works = None;
            if !queue.waiting.is_empty() {
                self.begin(queue);
                queue = self.0.lock();
            }
        }
        while let Some(since) = queue.works {
            let left = PATIENCE.saturating_sub(since.elapsed());
            if left.is_zero() {
                report!("barrette: the disk does not answer, so nobody waits for it");
                queue.hangs = true;
                break;
            }
            let woken = self.0.done.wait_timeout(queue, left);
            queue = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        queue.ends = true;
    }

    fn add(&self, task: Task) {
        let mut queue = self.0.lock();
        if let Some(file) = &task.file {
            queue.give_up(slice::from_ref(file));
            // Whatever comes in between may need the file as it was then.
            let is_change = |other: &&Task| other.file.is_some() && !other.first;
            let writes = queue.waiting.iter().rev().take_while(is_change);
            let first = queue.waiting.len() - writes.count();
            let mut later = queue.waiting.split_off(first);
            later.retain(|other| other.file != task.file);
            queue.waiting.append(&mut later);
        }
        queue.waiting.push_back(task);
        self.begin(queue);
    }

    /// Sees to it that somebody does what waits.
    fn begin(&self, mut queue: MutexGuard<'_, Queue>) {
        if queue.hangs {
            // It would only wait for the same disk.
            return queue.waiting.clear();
        }
        if !queue.ends {
            if queue.works.is_some() {
                return;
            }
            if std::mem::take(&mut queue.rests) {
                (queue.works, queue.matters) = (Some(Instant::now()), true);
                self.0.more.notify_all();
                return;
            }
            queue.turn += 1;
            let (shared, turn) = (self.0.clone(), queue.turn);
            let thread = thread::Builder::new().name("files".into());
            if thread.spawn(move || shared.work(turn)).is_ok() {
                (queue.works, queue.matters) = (Some(Instant::now()), true);
                return;
            }
        }
        let all = std::mem::take(&mut queue.waiting);
        drop(queue);
        for mut task in all {
            if let (Err(error), Some(file)) = ((task.work)(), &task.file) {
                report!("barrette: could not write {}: {error}", file.display());
            }
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Does what waits, until nothing does or another thread does it. While something did not
    /// work, it stays to try that again.
    fn work(&self, turn: u64) {
        let mut queue = self.lock();
        while queue.turn == turn {
            let task = queue.waiting.pop_front();
            queue.works = task.is_some().then(Instant::now);
            queue.matters = task.as_ref().is_some_and(|task| task.matters);
            queue.now = task.as_ref().and_then(|task| task.file.clone());
            self.done.notify_all();
            let Some(mut task) = task else {
                if queue.failed.is_empty() {
                    (queue.again, queue.tries) = (None, 0);
                    return;
                }
                if !queue.closes {
                    queue = self.rest(queue);
                    continue;
                }
                if std::mem::replace(&mut queue.last, true) {
                    return;
                }
                queue.works = Some(Instant::now());
                drop(queue);
                thread::sleep(MOMENT);
                queue = self.lock();
                queue.try_again();
                continue;
            };
            drop(queue);
            let done = (task.work)();
            queue = self.lock();
            if let Err(error) = done
                && queue.turn == turn
            {
                queue.fail(task, &error);
            }
        }
    }

    /// Waits until there is something new to do, or until it is time to try again what did
    /// not work.
    fn rest<'a>(&'a self, mut queue: MutexGuard<'a, Queue>) -> MutexGuard<'a, Queue> {
        queue.rests = true;
        let left = queue.again.map(|again| again - Instant::now());
        let left = left.unwrap_or_default();
        let woken = self
            .more
            .wait_timeout_while(queue, left, |queue| queue.rests);
        let mut queue = woken.unwrap_or_else(PoisonError::into_inner).0;
        if std::mem::take(&mut queue.rests) {
            (queue.again, queue.tries) = (None, queue.tries + 1);
            queue.try_again();
        }
        queue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, channel},
    };

    /// How long the tests wait for what should not take any time.
    const LONG: Duration = Duration::from_secs(20);

    fn folder(name: &str) -> PathBuf {
        let name = format!("barrette-disk-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::remove_dir_all(&folder).ok();
        folder
    }

    /// Notes what is done, in this order.
    fn note(disk: &Disk, notes: &Sender<String>, what: &str) {
        let (notes, what) = (notes.clone(), what.to_owned());
        disk.later(move || notes.send(what).unwrap());
    }

    fn all(notes: &Receiver<String>) -> Vec<String> {
        notes.try_iter().collect()
    }

    #[test]
    fn nobody_waits_and_the_order_stays() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let go = disk.hold(true);
        for number in 0..50 {
            note(&disk, &notes, &number.to_string());
        }
        assert!(all(&seen).is_empty(), "this went on although it is busy");
        go.send(()).unwrap();
        disk.finish();
        let order: Vec<_> = (0..50).map(|number| number.to_string()).collect();
        assert_eq!(all(&seen), order);
    }

    #[test]
    fn of_what_waits_for_a_file_only_the_last_is_written() {
        let folder = folder("last");
        let (one, two) = (folder.join("one"), folder.join("two"));
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let go = disk.hold(true);
        for text in ["a", "b"] {
            let notes = notes.clone();
            disk.change(&folder.join("three"), move || {
                notes.send(text.into()).unwrap();
                Ok(())
            });
        }
        disk.write(&one, "first".into());
        disk.write(&two, "other".into());
        let (from, notes) = (one.clone(), notes.clone());
        disk.later(move || notes.send(fs::read_to_string(from).unwrap()).unwrap());
        disk.write(&one, "second".into());
        disk.write(&one, "third".into());
        go.send(()).unwrap();
        disk.finish();
        assert_eq!(all(&seen), ["b", "first"], "what is between counts");
        assert_eq!(fs::read_to_string(&one).unwrap(), "third");
        assert_eq!(fs::read_to_string(&two).unwrap(), "other");
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn the_end_waits_for_what_matters_and_for_nothing_else() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        // As if a folder far away did not answer.
        let far = disk.hold(false);
        note(&disk, &notes, "written");
        let read = notes.clone();
        disk.meanwhile(move || read.send("read".into()).unwrap());
        note(&disk, &notes, "removed");
        disk.finish();
        assert_eq!(all(&seen), ["written", "removed"]);
        note(&disk, &notes, "late");
        assert_eq!(all(&seen), ["late"], "it is done at once now");
        far.send(()).unwrap();
    }

    #[test]
    fn what_has_to_go_comes_first() {
        let folder = folder("first");
        let [old, new, list] = ["old", "new", "list"].map(|name| folder.join(name));
        let (disk, (notes, seen)) = (Disk::default(), channel());
        disk.write(&old, "a secret".into());
        disk.write(&list, "a secret, and more".into());
        let go = disk.hold(true);
        let look = |what: &str| {
            let (notes, what) = (notes.clone(), what.to_owned());
            let (old, list) = (old.clone(), list.clone());
            disk.later(move || {
                let list = fs::read_to_string(list).unwrap();
                let there = if old.exists() { "there" } else { "gone" };
                notes.send(format!("{what}: {there}, {list}")).unwrap();
            });
        };
        look("one");
        disk.write(&new, "written too late".into());
        disk.write(&list, "a secret, and even more".into());
        look("two");
        disk.erase(vec![old.clone(), new.clone()]);
        let file = list.clone();
        disk.change_first(&list, move || files::write(&file, "more"));
        go.send(()).unwrap();
        disk.finish();
        assert_eq!(all(&seen), ["one: gone, more", "two: gone, more"]);
        assert!(!new.exists(), "it was erased before it was there");
        fs::remove_dir_all(folder).ok();
    }

    /// Something about a file that only works once somebody lets it. Says whenever it is tried.
    fn stubborn(works: &Arc<AtomicBool>, notes: &Sender<String>, what: &str) -> Work {
        let (works, notes, what) = (works.clone(), notes.clone(), what.to_owned());
        Box::new(move || {
            notes.send(what.clone()).unwrap();
            if works.load(Ordering::Relaxed) {
                return Ok(());
            }
            Err(io::ErrorKind::StorageFull.into())
        })
    }

    #[test]
    fn what_could_not_be_written_is_tried_again() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let works = Arc::new(AtomicBool::new(false));
        let next = || seen.recv_timeout(LONG).unwrap();
        let file = Path::new("/one");
        disk.change(file, stubborn(&works, &notes, "old"));
        let begin = Instant::now();
        assert_eq!([next(), next(), next()], ["old", "old", "old"]);
        assert!(begin.elapsed() >= 3 * AGAIN.0, "it waits, and then longer");
        // Another file does not have to wait for that.
        note(&disk, &notes, "other");
        while next() != "other" {}
        // What is newer takes its place, wherever that was.
        disk.change(file, stubborn(&works, &notes, "new"));
        while next() != "new" {}
        assert_eq!([next(), next()], ["new", "new"]);
        works.store(true, Ordering::Relaxed);
        disk.finish();
        drop((disk, notes));
        let last: Vec<_> = seen.iter().collect();
        assert!(last.iter().all(|what| what == "new"), "{last:?}");
    }

    #[test]
    fn what_was_erased_is_not_written_later() {
        let folder = folder("erased");
        let file = folder.join("file");
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let works = Arc::new(AtomicBool::new(false));
        disk.change(&file, stubborn(&works, &notes, "a secret"));
        for _ in 0..2 {
            assert_eq!(seen.recv_timeout(LONG).unwrap(), "a secret");
        }
        disk.erase(vec![file]);
        note(&disk, &notes, "erased");
        while seen.recv_timeout(LONG).unwrap() != "erased" {}
        thread::sleep(3 * AGAIN.1);
        assert!(all(&seen).is_empty());
        fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn what_fails_while_it_is_erased_is_not_written_later() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let (begin, begun) = channel();
        let (go, waits) = channel::<()>();
        let file = PathBuf::from("/one");
        disk.change(&file, move || {
            notes.send("a secret".to_owned()).unwrap();
            begin.send(()).unwrap();
            waits.recv_timeout(LONG).ok();
            Err(io::ErrorKind::StorageFull.into())
        });
        begun.recv_timeout(LONG).unwrap();
        disk.erase(vec![file]);
        go.send(()).unwrap();
        thread::sleep(3 * AGAIN.1);
        assert_eq!(all(&seen), ["a secret"]);
        disk.finish();
        assert!(all(&seen).is_empty());
    }

    #[test]
    fn the_end_tries_once_more() {
        // Something else had the file open, but only for a moment.
        let folder = folder("moment");
        let (file, disk) = (folder.join("file"), Disk::default());
        let (path, mut tries) = (file.clone(), 0);
        disk.change(&file, move || {
            tries += 1;
            if tries == 1 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            files::write(&path, "all of it")
        });
        disk.finish();
        assert_eq!(fs::read_to_string(&file).unwrap(), "all of it");
        fs::remove_dir_all(folder).ok();

        let (disk, (notes, seen)) = (Disk::default(), channel());
        let works = Arc::new(AtomicBool::new(false));
        for name in ["one", "two"] {
            disk.change(Path::new(name), stubborn(&works, &notes, name));
        }
        disk.finish();
        let tried = all(&seen);
        let count = |name| tried.iter().filter(|tried| *tried == name).count();
        assert!(count("one") > 0 && count("two") > 0, "{tried:?}");
        note(&disk, &notes, "late");
        assert_eq!(all(&seen), ["late"], "it does not go on for ever");
    }

    #[test]
    fn the_end_gives_up_on_a_disk_that_does_not_answer() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let go = disk.hold(true);
        note(&disk, &notes, "waits");
        let begin = Instant::now();
        disk.finish();
        let took = begin.elapsed();
        assert!(took > PATIENCE / 2 && took < LONG - PATIENCE, "{took:?}");
        note(&disk, &notes, "late");
        assert!(all(&seen).is_empty());
        go.send(()).ok();
    }

    #[test]
    fn the_end_waits_for_what_has_begun() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        let (begin, begun) = channel();
        let slow = notes.clone();
        disk.later(move || {
            begin.send(()).unwrap();
            thread::sleep(Duration::from_millis(80));
            slow.send("slow".into()).unwrap();
        });
        begun.recv_timeout(LONG).unwrap();
        note(&disk, &notes, "next");
        disk.finish();
        assert_eq!(all(&seen), ["slow", "next"]);
    }

    #[test]
    fn the_thread_ends_when_there_is_nothing_to_do() {
        let (disk, (notes, seen)) = (Disk::default(), channel());
        for round in ["one", "two"] {
            note(&disk, &notes, round);
            assert_eq!(seen.recv_timeout(LONG).unwrap(), round);
            let mut queue = disk.0.lock();
            while queue.works.is_some() {
                let (woken, late) = disk.0.done.wait_timeout(queue, LONG).unwrap();
                assert!(!late.timed_out(), "it is still there");
                queue = woken;
            }
        }
        drop(notes);
        // Nobody else holds what they share, so there is no thread any more.
        let gone = (0..400).any(|_| {
            thread::sleep(Duration::from_millis(5));
            Arc::strong_count(&disk.0) == 1
        });
        assert!(gone);
    }
}
