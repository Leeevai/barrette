//! What programs on Linux tell each other over D-Bus: what plays, that the
//! computer sleeps, how things should look. A thread of its own listens to that.

mod atspi;
mod media;
mod portal;
mod reader;
mod session;
#[cfg(test)]
mod tests;
mod tray;

use super::files;
use crate::{Proxy, Request};
pub(crate) use atspi::Page;
use barrette_core::{keys::Chord, media::MediaCommand};
use media::Players;
use reader::{Desk, Reading};
use std::{
    io::ErrorKind::TimedOut,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tray::{Tray, Wish};
use zbus::{
    Connection, Error, MatchRule, MessageStream, connection::Builder, message::Type::Signal,
};
use zruntime::{Shared, SharedRuntime, Task, mpmc};

/// How long others have for an answer. Some only start when they are asked.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 25 });
/// The longest break before somebody is asked again who did not answer, in seconds.
const LONGEST_BREAK: u64 = 10;

/// Something to do on the bus.
pub(crate) enum Order {
    WatchMedia {
        on: bool,
        trace: bool,
    },
    Media(MediaCommand),
    /// Brings the player to the front that has this identifier.
    Raise(String),
    /// Shows a file in the file manager.
    Reveal(String),
    /// Shows the icon in the tray, or takes it away.
    Tray(bool),
    /// Registers shortcuts with the desktop.
    Shortcuts(Vec<(Request, Chord)>),
}

/// How the desktop is set up, as far as it says so.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Taste {
    pub twelve_hours: Option<bool>,
    pub reduce_motion: bool,
    pub more_contrast: bool,
    /// Whether things are dark on light.
    pub light: bool,
}

pub(crate) struct Bus {
    orders: mpmc::Sender<Order>,
    taste: Arc<Mutex<Taste>>,
    /// Whether screen readers want to know what is there, and where that goes.
    reading: Arc<Reading>,
    pages: mpmc::Sender<Page>,
}

impl Bus {
    pub fn new(proxy: Proxy) -> Self {
        let (orders, inbox) = mpmc::unbounded();
        let taste = Arc::new(Mutex::new(Taste::default()));
        let (pages, read) = mpmc::unbounded();
        let desk = Desk {
            proxy,
            reading: Arc::default(),
            pages: read,
        };
        let (known, reading) = (taste.clone(), desk.reading.clone());
        let work = move || {
            if let Err(error) = zruntime::block_on(work(&inbox, &known, &desk)) {
                report!("barrette: cannot talk to other programs: {error}");
            }
        };
        let thread = std::thread::Builder::new().name("bus".into());
        thread.spawn(work).ok();
        Self {
            orders,
            taste,
            reading,
            pages,
        }
    }

    pub fn send(&self, order: Order) {
        self.orders.try_send(order).ok();
    }

    pub fn taste(&self) -> Taste {
        *lock(&self.taste)
    }

    /// Whether a screen reader listens.
    pub fn is_read(&self) -> bool {
        self.reading.is_on()
    }

    /// Has screen readers find this in the window.
    pub fn read_out(&self, page: Page) {
        self.pages.try_send(page).ok();
    }
}

/// What two threads share. Nothing that could panic happens while it is locked.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A task that ends when it is dropped.
type Watch = Task<(), Shared>;

/// Runs a task that listens to something, and says so if that does not work.
fn listen(work: impl Future<Output = zbus::Result<()>> + Send + 'static) -> Watch {
    zruntime::spawn(async move {
        if let Err(error) = work.await {
            report!("barrette: cannot listen on the bus: {error}");
        }
    })
}

/// Goes to a bus, where nobody can keep this program waiting forever.
async fn connect(bus: Builder<'_>) -> zbus::Result<Connection> {
    bus.method_timeout(PATIENCE).build().await
}

/// Asks somebody until there is an answer, since programs can be frozen or slow to start.
async fn insist<T, F>(ask: impl Fn() -> F) -> zbus::Result<T>
where
    F: Future<Output = zbus::Result<T>>,
{
    let mut pause = 1;
    loop {
        let answer = ask().await;
        let is_late = matches!(&answer, Err(Error::InputOutput(why)) if why.kind() == TimedOut);
        let runtime = SharedRuntime::running().filter(|_| is_late);
        let Some(runtime) = runtime else {
            return answer;
        };
        runtime.sleep(Duration::from_secs(pause)).await;
        pause = (2 * pause).min(LONGEST_BREAK);
    }
}

/// Does what is asked for, until nobody asks any more.
async fn work(
    orders: &mpmc::Receiver<Order>,
    taste: &Arc<Mutex<Taste>>,
    desk: &Desk,
) -> zbus::Result<()> {
    let proxy = &desk.proxy;
    let conn = connect(Builder::session()).await?;
    let players = Players::new(conn.clone());
    let mut plays: Option<Watch> = None;
    let mut keys: Option<Watch> = None;
    let (icon, wishes) = mpmc::unbounded();
    let tray = Tray::new(proxy.clone(), taste.clone());
    let _others = [
        listen(session::watch(conn.clone(), proxy.clone())),
        listen(portal::watch_taste(
            conn.clone(),
            taste.clone(),
            icon.clone(),
        )),
        listen(reader::watch(conn.clone(), desk.clone())),
        zruntime::spawn(tray.serve(wishes)),
    ];
    while let Ok(order) = orders.recv().await {
        // Nothing here waits for other programs. One that is frozen would hold up everything.
        match order {
            Order::WatchMedia { on: false, .. } => {
                plays = None;
                players.forget();
            }
            Order::WatchMedia { on: true, trace } => {
                if plays.is_none() {
                    let watch = players.clone().watch(proxy.clone(), trace);
                    plays = Some(listen(watch));
                }
            }
            Order::Media(command) => players.tell(command),
            Order::Raise(id) => players.raise(&id),
            Order::Reveal(path) => zruntime::spawn(reveal(conn.clone(), path)).detach(),
            Order::Tray(on) => {
                icon.try_send(Wish::Show(on)).ok();
            }
            Order::Shortcuts(wanted) => {
                // Letting go of the session lets go of the shortcuts in it.
                drop(keys.take());
                if !wanted.is_empty() {
                    let watch = portal::shortcuts(conn.clone(), proxy.clone(), wanted);
                    keys = Some(listen(watch));
                }
            }
        }
    }
    Ok(())
}

/// Whether somebody on the bus has this name.
async fn has_owner(conn: &Connection, name: &str) -> zbus::Result<bool> {
    let (bus, path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
    let there = conn
        .call_method(Some(bus), path, Some(bus), "NameHasOwner", &name)
        .await?;
    there.body().deserialize()
}

/// Says whenever a name on a bus goes to another program, or to none.
async fn owners(conn: &Connection, name: &'static str) -> zbus::Result<MessageStream> {
    let rule = MatchRule::builder()
        .msg_type(Signal)
        .sender("org.freedesktop.DBus")
        .interface("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .arg(0, name);
    MessageStream::for_match_rule(rule.build()?, conn, None).await
}

/// Who has a name now, by what the bus says about it.
fn new_owner(message: &zbus::Message) -> zbus::Result<String> {
    let (_, _, owner) = message.body().deserialize::<(String, String, String)>()?;
    Ok(owner)
}

/// Shows a file in the file manager, or at least the folder it is in.
async fn reveal(conn: Connection, path: String) {
    const NAME: &str = "org.freedesktop.FileManager1";
    let uris = [super::formats::uri(&path)];
    let shown = conn
        .call_method(
            Some(NAME),
            "/org/freedesktop/FileManager1",
            Some(NAME),
            "ShowItems",
            &(&uris[..], ""),
        )
        .await;
    if shown.is_err()
        && let Some(folder) = std::path::Path::new(&path).parent()
    {
        files::open(&folder.to_string_lossy(), None);
    }
}
