//! How one Barrette reaches the other that runs already: through a pipe that only the
//! same person can open.

use crate::{line, paths::NAME};
use std::{
    ffi::c_void,
    fs::OpenOptions,
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY,
            ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, WAIT_TIMEOUT, WIN32_ERROR,
        },
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
            PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
                PIPE_UNLIMITED_INSTANCES, WaitNamedPipeW,
            },
            Threading::{CreateEventW, GetCurrentProcess, INFINITE, OpenProcessToken},
        },
    },
    core::{HSTRING, Owned, PWSTR, Result},
};

/// How long to wait for the other end, in milliseconds.
const WAIT: u32 = line::WAIT.as_millis() as u32;
const TURN: u32 = line::TURN.as_millis() as u32;
/// How much fits into the pipe while the other end is not reading, in bytes.
const ROOM: u32 = 4096;

/// One end of the pipe. It waits for the other one, but not for ever.
#[derive(Debug)]
pub(crate) struct End {
    pipe: OwnedHandle,
    /// Where the system says that something is done.
    done: OwnedHandle,
    /// How long to wait each time, in milliseconds.
    patience: u32,
}

impl End {
    fn new(pipe: OwnedHandle, patience: u32) -> io::Result<Self> {
        let done = unsafe {
            let done = CreateEventW(None, true, false, None)?;
            OwnedHandle::from_raw_handle(done.0)
        };
        Ok(Self {
            pipe,
            done,
            patience,
        })
    }

    /// Has the system start something, and waits until it is done. Returns how many
    /// bytes it was about.
    fn wait(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> Result<()>) -> io::Result<usize> {
        let pipe = HANDLE(self.pipe.as_raw_handle());
        let mut work = OVERLAPPED {
            hEvent: HANDLE(self.done.as_raw_handle()),
            ..Default::default()
        };
        match start(pipe, &mut work).map_err(plain) {
            Err(error) if !is(&error, ERROR_IO_PENDING) => return Err(error),
            _ => {}
        }
        let mut size = 0;
        let done = unsafe { GetOverlappedResultEx(pipe, &work, &mut size, self.patience, false) };
        match done.map_err(plain) {
            Err(error) if is(&error, WIN32_ERROR(WAIT_TIMEOUT.0)) => unsafe {
                // The system still has the buffer, until it says that it let go of it.
                CancelIoEx(pipe, Some(&work)).ok();
                let done = GetOverlappedResult(pipe, &work, &mut size, true);
                done.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
            },
            done => done?,
        }
        Ok(size as usize)
    }
}

impl Read for End {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let read = self.wait(|pipe, work| unsafe { ReadFile(pipe, Some(to), None, Some(work)) });
        match read {
            // The other end is gone, and has said everything.
            Err(error) if is(&error, ERROR_BROKEN_PIPE) => Ok(0),
            read => read,
        }
    }
}

impl Write for End {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.wait(|pipe, work| unsafe { WriteFile(pipe, Some(bytes), None, Some(work)) })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// An error with the number that everybody else has for it, too.
fn plain(error: windows::core::Error) -> io::Error {
    let number = WIN32_ERROR::from_error(&error);
    number.map_or(error.into(), |number| {
        io::Error::from_raw_os_error(number.0 as i32)
    })
}

fn is(error: &io::Error, number: WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(number.0 as i32)
}

/// Reaches the Barrette that runs. If there is none, it is not found.
pub(crate) fn connect(name: &str) -> io::Result<End> {
    reach(&path(name, &person()?), WAIT)
}

fn reach(path: &str, patience: u32) -> io::Result<End> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    options.custom_flags(FILE_FLAG_OVERLAPPED.0);
    // Whoever made the pipe may see who is there, but not act in their name.
    options.security_qos_flags(SECURITY_IDENTIFICATION.0);
    loop {
        match options.open(path) {
            Err(error) if is(&error, ERROR_PIPE_BUSY) => {
                let path = HSTRING::from(path);
                if !unsafe { WaitNamedPipeW(&path, patience) }.as_bool() {
                    return Err(error);
                }
            }
            pipe => return End::new(pipe?.into(), patience),
        }
    }
}

/// Waits for those who connect.
pub(crate) struct Listener {
    path: HSTRING,
    /// Who may connect, in the language that the system has for this.
    rules: HSTRING,
    /// What the next one connects to.
    next: Option<End>,
}

impl Listener {
    /// Makes the pipe. This fails if there is one already.
    pub fn new() -> io::Result<Self> {
        let person = person()?;
        Self::open(&path(NAME, &person), &person)
    }

    fn open(path: &str, person: &str) -> io::Result<Self> {
        let mut listener = Self {
            path: HSTRING::from(path),
            // Everything is allowed for them, and nothing for anybody else.
            rules: HSTRING::from(format!("D:P(A;;GA;;;{person})")),
            next: None,
        };
        listener.next = Some(listener.end(FILE_FLAG_FIRST_PIPE_INSTANCE)?);
        Ok(listener)
    }

    /// Makes one more end for somebody to connect to.
    fn end(&self, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<End> {
        let (mut allowed, version) = (PSECURITY_DESCRIPTOR::default(), SDDL_REVISION_1);
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &self.rules,
                version,
                &mut allowed,
                None,
            )?;
            let _allowed = Owned::new(HLOCAL(allowed.0));
            let rules = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: allowed.0,
                bInheritHandle: false.into(),
            };
            let end = CreateNamedPipeW(
                &self.path,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | flags,
                PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                ROOM,
                ROOM,
                0,
                Some(&rules),
            );
            if end.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            End::new(OwnedHandle::from_raw_handle(end.0), INFINITE)
        }
    }

    /// Waits until somebody connects. What they say can be read, and what is written is
    /// the answer.
    pub fn accept(&mut self) -> io::Result<End> {
        let mut end = match self.next.take() {
            Some(end) => end,
            None => self.end(FILE_FLAGS_AND_ATTRIBUTES::default())?,
        };
        let come = end.wait(|pipe, work| unsafe { ConnectNamedPipe(pipe, Some(work)) });
        if let Err(error) = come {
            // They were here before, and may even be gone again.
            let early = [ERROR_PIPE_CONNECTED, ERROR_NO_DATA];
            if !early.iter().any(|early| is(&error, *early)) {
                return Err(error);
            }
        }
        // Somebody else may come while this one is answered.
        self.next = self.end(FILE_FLAGS_AND_ATTRIBUTES::default()).ok();
        end.patience = TURN;
        Ok(end)
    }
}

/// Where a program has its pipe for a person.
fn path(name: &str, person: &str) -> String {
    format!(r"\\.\pipe\{name}-{person}")
}

/// The number by which the system knows whoever runs this program.
fn person() -> io::Result<String> {
    // It fits: the struct points to the number, which is right behind it.
    let mut user = [0_usize; 32];
    let mut token = HANDLE::default();
    let mut text = PWSTR::null();
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = Owned::new(token);
        let to: *mut c_void = user.as_mut_ptr().cast();
        let mut size = size_of_val(&user) as u32;
        GetTokenInformation(*token, TokenUser, Some(to), size, &mut size)?;
        let user = &*to.cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let _text = Owned::new(HLOCAL(text.0.cast()));
        Ok(String::from_utf16_lossy(text.as_wide()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, ErrorKind, Read, Write},
        thread,
    };

    fn somewhere(what: &str) -> String {
        path(NAME, &format!("{what}-{}", std::process::id()))
    }

    #[test]
    fn what_is_said_is_answered() {
        let path = somewhere("answers");
        assert_eq!(reach(&path, WAIT).unwrap_err().kind(), ErrorKind::NotFound);
        let mut listener = Listener::open(&path, &person().unwrap()).unwrap();
        let words = ["toggle", "hide", "läuft"];
        let answers = thread::spawn(move || {
            for _ in words {
                let mut end = BufReader::new(listener.accept().unwrap());
                let mut said = String::new();
                end.read_line(&mut said).unwrap();
                let answer = said.to_uppercase();
                end.get_mut().write_all(answer.as_bytes()).unwrap();
            }
        });
        for word in words {
            let mut end = reach(&path, WAIT).unwrap();
            writeln!(end, "{word}").unwrap();
            let mut answer = String::new();
            end.read_to_string(&mut answer).unwrap();
            assert_eq!(answer, format!("{}\n", word.to_uppercase()));
        }
        answers.join().unwrap();
        assert_eq!(reach(&path, WAIT).unwrap_err().kind(), ErrorKind::NotFound);
    }

    #[test]
    fn nobody_waits_when_several_come_at_once() {
        let path = somewhere("several");
        let mut listener = Listener::open(&path, &person().unwrap()).unwrap();
        let first = reach(&path, WAIT).unwrap();
        // The first one leaves before it is noticed.
        drop(first);
        assert_eq!(listener.accept().unwrap().read(&mut [0; 8]).unwrap(), 0);
        let _second = reach(&path, WAIT).unwrap();
        let _answered = listener.accept().unwrap();
        let _third = reach(&path, WAIT).unwrap();
        listener.accept().unwrap();
    }

    #[test]
    fn nobody_waits_for_ever() {
        let path = somewhere("silent");
        let mut listener = Listener::open(&path, &person().unwrap()).unwrap();
        let mut silent = reach(&path, 100).unwrap();
        let mut end = listener.accept().unwrap();
        let late = |result: io::Result<usize>| result.unwrap_err().kind() == ErrorKind::TimedOut;
        // Neither of them says anything.
        assert!(late(end.read(&mut [0; 8])));
        assert!(late(silent.read(&mut [0; 8])));
        // Nor does anybody read, and there is only room for so much.
        let much = vec![0; 1 << 20];
        assert!(late(end.write_all(&much).map(|()| 0)));
        // What comes after that arrives as always.
        silent.write_all(b"next").unwrap();
        let mut said = [0; 8];
        assert_eq!(end.read(&mut said).unwrap(), 4);
        assert_eq!(&said[..4], b"next");
    }

    #[test]
    fn there_is_one_for_each_person() {
        let path = somewhere("one");
        let _listener = Listener::open(&path, &person().unwrap()).unwrap();
        assert!(Listener::open(&path, &person().unwrap()).is_err());
        assert!(person().unwrap().starts_with("S-1-"));
    }
}
