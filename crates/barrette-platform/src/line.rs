//! How a command such as `barrette next` gets to the Barrette that runs already.

use crate::{Folders, Message, Proxy, paths::NAME};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

#[cfg(unix)]
use crate::socket::Listener;
#[cfg(windows)]
use crate::windows::pipe::Listener;

/// How long the program has to do what it was asked for.
const PATIENCE: Duration = Duration::from_secs(5);
/// How long whoever connects has for every part of what they say. Others wait meanwhile.
pub(crate) const TURN: Duration = Duration::from_secs(3);
/// How long they wait for an answer. Somebody else may have had their turn before.
pub(crate) const WAIT: Duration = Duration::from_secs(12);
/// How many times that long the program may take to end, since it still writes what changed.
const ENDS: u32 = 5;
/// How long to wait after somebody could not be heard, at first and at most. If it
/// happens again and again, the wait gets longer each time.
const PAUSES: (Duration, Duration) = (Duration::from_millis(20), Duration::from_secs(60));
/// Nobody asks for something longer than this, in bytes.
const LONGEST: u64 = 4 << 20;
/// What ends the program.
const QUIT: &str = "quit";

/// What became of something that was asked for: what there is to say about it, or
/// why it could not be done.
pub type Said = Result<String, String>;

/// Asks the Barrette that runs. The error says that there is none.
pub fn ask(folders: &Folders, words: &[String]) -> io::Result<Said> {
    say(NAME, folders, words)
}

/// Asks the program with this name.
pub(crate) fn say(name: &str, folders: &Folders, words: &[String]) -> io::Result<Said> {
    talk(connect(name, &folders.runtime)?, words)
}

/// Says something, and returns what comes back.
fn talk(mut stream: impl Read + Write, words: &[String]) -> io::Result<Said> {
    let mut question = serde_json::to_vec(words)?;
    question.push(b'\n');
    stream.write_all(&question)?;
    let mut answer = String::new();
    let mut stream = BufReader::new(stream.take(LONGEST));
    stream.read_line(&mut answer)?;
    let quits = words == [QUIT];
    // The other end is open until the program is gone, and whatever comes next may need that,
    // such as an update.
    if quits && !closes(&mut stream) {
        return Ok(Err("it is about to end, but a disk does not answer".into()));
    }
    match answer.is_empty() {
        // It was gone before it could say so.
        true if quits => Ok(Ok(answer)),
        // It was about to end, and has done nothing any more.
        true => Err(io::ErrorKind::UnexpectedEof.into()),
        false => Ok(serde_json::from_str(&answer)?),
    }
}

/// Waits until the other end closes a stream, for some time. Returns whether it did.
fn closes(stream: &mut impl Read) -> bool {
    (0..ENDS).any(|_| match io::copy(stream, &mut io::sink()) {
        Err(error) => !matches!(
            error.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ),
        Ok(_) => true,
    })
}

/// Reaches the program with this name, if it runs.
#[cfg(unix)]
pub(crate) fn connect(name: &str, folder: &Path) -> io::Result<impl Read + Write + use<>> {
    crate::socket::connect(name, folder)
}

#[cfg(unix)]
fn listener(folder: &Path) -> io::Result<Listener> {
    Listener::new(folder)
}

/// Pipes are not in a folder. The system has one place for all of them.
#[cfg(windows)]
pub(crate) fn connect(name: &str, _: &Path) -> io::Result<impl Read + Write + use<>> {
    crate::windows::pipe::connect(name)
}

#[cfg(windows)]
fn listener(_: &Path) -> io::Result<Listener> {
    // The system does not let anybody else make a pipe that is there already.
    let taken = |error: io::Error| match error.kind() {
        io::ErrorKind::PermissionDenied => io::ErrorKind::AddrInUse.into(),
        _ => error,
    };
    Listener::new().map_err(taken)
}

/// Where others can ask this program for something.
pub struct Line {
    listener: Option<Listener>,
    /// Where the socket is.
    #[cfg(unix)]
    folder: std::path::PathBuf,
}

/// Takes the answer to whoever asked.
#[derive(Debug)]
pub struct Answer(Sender<Said>);

impl Answer {
    /// An answer, and the place where it arrives.
    pub fn new() -> (Self, Receiver<Said>) {
        let (sender, arrives) = channel();
        (Self(sender), arrives)
    }

    /// Answers.
    pub fn give(self, said: Said) {
        self.0.send(said).ok();
    }
}

impl Line {
    /// Opens the line. This fails if another Barrette has it.
    pub fn open(folders: &Folders) -> io::Result<Self> {
        Ok(Self {
            listener: Some(listener(&folders.runtime)?),
            #[cfg(unix)]
            folder: folders.runtime.clone(),
        })
    }

    /// Makes the socket anew if somebody took it away, as tools that clean up do.
    pub fn repair(&mut self, proxy: Proxy) {
        #[cfg(unix)]
        if self.listener.is_none() && crate::socket::is_gone(&self.folder) {
            match listener(&self.folder) {
                Ok(listener) => self.listener = Some(listener),
                Err(error) => report!("barrette: commands cannot reach this one: {error}"),
            }
            self.listen(proxy);
        }
        // The system keeps pipes, and nobody else can take one away.
        #[cfg(windows)]
        drop(proxy);
    }

    /// Sends everything that is asked for as a [`Message::Words`], until the
    /// program ends.
    pub fn listen(&mut self, proxy: Proxy) {
        let Some(mut listener) = self.listener.take() else {
            return;
        };
        let work = move || {
            let mut pause = PAUSES.0;
            loop {
                match listener.accept() {
                    Ok(stream) => {
                        pause = PAUSES.0;
                        if let Err(error) = answer(stream, &proxy) {
                            report!("barrette: could not answer a command: {error}");
                        }
                    }
                    // Often, whoever it was is just gone already.
                    Err(_) => {
                        thread::sleep(pause);
                        pause = (pause * 2).min(PAUSES.1);
                    }
                }
            }
        };
        thread::Builder::new().name("line".into()).spawn(work).ok();
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        #[cfg(unix)]
        crate::socket::close(&self.folder);
    }
}

/// Hands on what somebody asks for, and takes the answer back to them.
fn answer(stream: impl Read + Write, proxy: &Proxy) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    let mut question = String::new();
    stream.by_ref().take(LONGEST).read_line(&mut question)?;
    // Who says nothing only wanted to know whether somebody is here.
    if question.is_empty() {
        return Ok(());
    }
    let words: Vec<String> = serde_json::from_str(&question)?;
    let quits = words == [QUIT];
    let (answer, arrives) = Answer::new();
    proxy.send(Message::Words { words, answer });
    let said = arrives.recv_timeout(PATIENCE);
    let said = said.unwrap_or_else(|_| Err("Barrette is busy and did not answer".into()));
    let ends = quits && said.is_ok();
    let mut said = serde_json::to_vec(&said)?;
    said.push(b'\n');
    stream.get_mut().write_all(&said)?;
    if ends {
        // The end of the program closes the stream.
        loop {
            thread::park();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// There is only one pipe for all tests on Windows, which has a test of its own.
    #[cfg(unix)]
    #[test]
    fn whoever_says_nothing_does_not_keep_others_from_an_answer() {
        let root = format!("/tmp/barrette-silent-{}", std::process::id());
        let folders = Folders::under(Path::new(&root));
        let mut line = Line::open(&folders).unwrap();
        line.listen(Proxy::new(|message| {
            if let Message::Words { answer, .. } = message {
                answer.give(Ok("here".into()));
            }
        }));
        let _silent = connect(NAME, &folders.runtime).unwrap();
        let said = ask(&folders, &["next".to_owned()]).unwrap();
        assert_eq!(said, Ok("here".into()));
        drop(line);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The other end, which has an answer and closes the stream after it.
    struct Other {
        says: io::Cursor<Vec<u8>>,
        was_closed: bool,
    }

    impl Read for &mut Other {
        fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
            let count = self.says.read(to)?;
            self.was_closed |= count == 0;
            Ok(count)
        }
    }

    impl Write for &mut Other {
        fn write(&mut self, from: &[u8]) -> io::Result<usize> {
            Ok(from.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn only_who_asks_it_to_quit_waits_until_it_is_gone() {
        for (words, waits) in [("quit", true), ("next", false)] {
            let mut other = Other {
                says: io::Cursor::new(b"{\"Ok\":\"\"}\n".to_vec()),
                was_closed: false,
            };
            let said = talk(&mut other, &[words.to_owned()]).unwrap();
            assert_eq!(
                (said, other.was_closed),
                (Ok(String::new()), waits),
                "{words}"
            );
        }
    }

    #[test]
    fn one_that_ends_without_an_answer_has_only_done_what_ends_it() {
        for (words, done) in [("quit", true), ("next", false)] {
            let mut other = Other {
                says: io::Cursor::default(),
                was_closed: false,
            };
            let said = talk(&mut other, &[words.to_owned()]);
            assert_eq!(said.ok(), done.then(|| Ok(String::new())), "{words}");
        }
    }

    /// The other end of one that takes a while to go.
    struct Slow(u32);

    impl Read for Slow {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            let left = self.0;
            self.0 = left.saturating_sub(1);
            match left {
                0 => Ok(0),
                _ if left % 2 == 0 => Err(io::ErrorKind::TimedOut.into()),
                _ => Err(io::ErrorKind::WouldBlock.into()),
            }
        }
    }

    #[test]
    fn one_that_still_writes_is_waited_for_but_not_for_ever() {
        assert!(closes(&mut Slow(0)) && closes(&mut Slow(ENDS - 1)));
        assert!(!closes(&mut Slow(ENDS)));
    }

    #[test]
    fn words_go_there_and_an_answer_comes_back() {
        let root = format!("/tmp/barrette-line-{}", std::process::id());
        let folders = Folders::under(Path::new(&root));
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert!(ask(&folders, &words("next")).is_err(), "nobody is there");
        let mut line = Line::open(&folders).unwrap();
        let second = Line::open(&folders).err().map(|error| error.kind());
        assert_eq!(second, Some(io::ErrorKind::AddrInUse), "there is only one");
        let proxy = Proxy::new(|message| {
            let Message::Words { words, answer } = message else {
                panic!("nothing else is sent");
            };
            match words[0].as_str() {
                "fail" => answer.give(Err("it could not\nbe done".into())),
                "quit" => drop(answer),
                _ => answer.give(Ok(words.join("+"))),
            }
        });
        line.listen(proxy.clone());
        let said = |text: &str| ask(&folders, &words(text)).unwrap();
        assert_eq!(said("set a.b c\nd"), Ok("set+a.b+c\nd".into()));
        assert_eq!(said("fail"), Err("it could not\nbe done".into()));
        assert!(said("quit").is_err(), "it did not answer");
        if cfg!(unix) {
            std::fs::remove_dir_all(&folders.runtime).unwrap();
            assert!(ask(&folders, &words("next")).is_err());
        }
        line.repair(proxy);
        assert_eq!(said("next"), Ok("next".into()));
        drop(line);
        // The system takes a pipe away when the program is gone, and not before.
        if cfg!(unix) {
            assert!(ask(&folders, &words("next")).is_err());
            std::fs::remove_dir_all(root).unwrap();
        }
    }
}
