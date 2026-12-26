//! Where the sound comes out, and how loud it is.
//!
//! PulseAudio says that, and PipeWire speaks its language too. What is needed of that is
//! little enough to do without their libraries. A thread waits for what they say.

mod pulse;

use crate::{Message, Proxy, breaks::Breaks, end::End};
use barrette_core::sound::Sound;
use pulse::{Client, Sink};
use std::{
    io,
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

/// Listens to the speakers until it is dropped.
pub(crate) struct Speakers {
    line: Arc<Line>,
}

#[derive(Default)]
struct Line {
    stream: Mutex<Option<UnixStream>>,
    /// Nobody wants to know any more.
    end: End,
}

impl Speakers {
    pub fn start(proxy: Proxy) -> Self {
        Self::at(places(|name| std::env::var(name).ok()), proxy)
    }

    /// Listens to the first server that there is in these places.
    fn at(places: Vec<PathBuf>, proxy: Proxy) -> Self {
        let line = Arc::<Line>::default();
        let speakers = Self { line: line.clone() };
        if places.is_empty() {
            return speakers;
        }
        let work = move || {
            let (mut told, mut breaks) = (None, Breaks::new());
            // At login, the server may start after this program. It may start again, too.
            while let Err(error) = listen(&line, &places, &proxy, &mut told) {
                let pause = breaks.next("cannot hear of the volume", &error.to_string());
                if !line.end.rest(pause) {
                    return;
                }
            }
        };
        let thread = thread::Builder::new().name("volume".into());
        thread.spawn(work).ok();
        speakers
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        self.line.end.tell();
        let stream = self.line.stream.lock();
        if let Some(stream) = &*stream.unwrap_or_else(PoisonError::into_inner) {
            // This wakes the thread.
            stream.shutdown(Shutdown::Both).ok();
        }
    }
}

/// Tells what the speakers do, until nobody wants to know any more or the connection is
/// lost.
fn listen(
    line: &Line,
    places: &[PathBuf],
    proxy: &Proxy,
    told: &mut Option<Sound>,
) -> io::Result<()> {
    let stream = connect(places)?;
    *line.stream.lock().unwrap_or_else(PoisonError::into_inner) = Some(stream.try_clone()?);
    if line.end.is_near() {
        return Ok(());
    }
    let result = Client::new(stream).and_then(|mut client| {
        loop {
            let sound = client.sink()?.map(sound);
            if let Some(sound) = sound.filter(|sound| told.as_ref() != Some(sound)) {
                *told = Some(sound.clone());
                proxy.send(Message::Sound(sound));
            }
            client.wait()?;
        }
    });
    if line.end.is_near() { Ok(()) } else { result }
}

/// Reaches the server where its own programs would.
fn connect(places: &[PathBuf]) -> io::Result<UnixStream> {
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for path in places {
        match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Where the server may be. One on another computer is not asked.
fn places(variable: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    if let Some(servers) = variable("PULSE_SERVER").filter(|servers| !servers.is_empty()) {
        // Each may have the name of a computer in front.
        let servers = servers.split_whitespace();
        let servers = servers.map(|server| server.rsplit('}').next().unwrap_or(server));
        let paths = servers.map(|server| server.strip_prefix("unix:").unwrap_or(server));
        return paths
            .filter(|path| path.starts_with('/'))
            .map(PathBuf::from)
            .collect();
    }
    let own = variable("PULSE_RUNTIME_PATH").map(|folder| PathBuf::from(folder).join("native"));
    let usual =
        variable("XDG_RUNTIME_DIR").map(|folder| PathBuf::from(folder).join("pulse/native"));
    own.into_iter().chain(usual).collect()
}

/// What people need to know of a device.
fn sound(sink: Sink) -> Sound {
    // The speakers and headphones of a computer are often one device with two ports, and its
    // name says little. Others are better known by their own name.
    let is_built_in = |port: &&String| {
        let port = port.to_lowercase();
        !sink.name.starts_with("bluez") && (port.contains("speaker") || port.contains("headphone"))
    };
    let port = sink.port.as_ref().filter(is_built_in);
    Sound {
        device: port.unwrap_or(&sink.description).clone(),
        volume: Some(sink.volume),
        muted: sink.muted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::net::UnixListener, time::Duration};

    #[test]
    fn a_server_may_start_later() {
        let path = std::env::temp_dir().join(format!("barrette-sound-{}", std::process::id()));
        fs::remove_file(&path).ok();
        let speakers = Speakers::at(vec![path.clone()], Proxy::new(|_| {}));
        thread::sleep(Duration::from_millis(200));
        let server = UnixListener::bind(&path).unwrap();
        server.set_nonblocking(true).unwrap();
        let came = (0..1000).any(|_| {
            thread::sleep(Duration::from_millis(10));
            server.accept().is_ok()
        });
        assert!(came);
        drop(speakers);
        fs::remove_file(path).ok();
    }

    #[test]
    fn the_server_is_where_the_variables_say() {
        let with = |all: &[(&str, &str)]| {
            places(|name| {
                let found = all.iter().find(|(known, _)| *known == name);
                found.map(|(_, value)| (*value).to_owned())
            })
        };
        let usual = ("XDG_RUNTIME_DIR", "/run/user/1000");
        assert!(with(&[]).is_empty());
        assert_eq!(
            with(&[usual]),
            [PathBuf::from("/run/user/1000/pulse/native")]
        );
        for server in [
            "unix:/mnt/wslg/PulseServer",
            "{1a2b}unix:/mnt/wslg/PulseServer",
        ] {
            let found = with(&[usual, ("PULSE_SERVER", server)]);
            assert_eq!(found, [PathBuf::from("/mnt/wslg/PulseServer")]);
        }
        let far = with(&[usual, ("PULSE_SERVER", "tcp:music.local")]);
        assert!(far.is_empty(), "that one is somewhere else");
    }

    #[test]
    fn devices_have_the_names_that_people_know() {
        let sink = |name: &str, port: Option<&str>| Sink {
            name: name.into(),
            description: "Its own name".into(),
            port: port.map(str::to_owned),
            volume: 0.5,
            muted: false,
        };
        let name = |name, port| sound(sink(name, port)).device;
        let inside = "alsa_output.pci-0000_00_1f.3.analog-stereo";
        assert_eq!(name(inside, Some("Speakers")), "Speakers");
        assert_eq!(name(inside, Some("Headphones")), "Headphones");
        assert_eq!(name(inside, Some("Line Out")), "Its own name");
        assert_eq!(name("bluez_output.AC", Some("Headphone")), "Its own name");
        assert_eq!(name("null", None), "Its own name");
    }
}
