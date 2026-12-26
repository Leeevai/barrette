//! A bus of its own, with programs that are as slow as a test wants to have them.

use super::*;
use crate::Message;
use futures_util::{StreamExt, future::try_join};
use std::{collections::HashMap, os::unix::net::UnixStream};
use zbus::{Guid, Variant, message::Type::MethodCall};

const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PORTAL: &str = "org.freedesktop.portal.Desktop";

/// A program that others ask. Its place in the list is what the bus calls it.
struct Program {
    name: &'static str,
    /// Does not answer, like one that was stopped.
    is_frozen: bool,
    title: &'static str,
}

/// Everybody on the bus, and what they were told.
#[derive(Default)]
struct World {
    programs: Vec<Program>,
    told: Vec<String>,
}

struct Bus {
    conn: Connection,
    world: Arc<Mutex<World>>,
    _answers: Watch,
}

impl Bus {
    /// A bus with these programs, and the connection of somebody who goes to it.
    async fn new(programs: Vec<Program>) -> (Self, Connection) {
        let (one, other) = UnixStream::pair().unwrap();
        let bus = Builder::unix_stream(one).server(Guid::generate()).p2p();
        let own = connect(Builder::unix_stream(other).p2p());
        let (conn, own) = try_join(bus.build(), own).await.unwrap();
        let told = Vec::new();
        let world = Arc::new(Mutex::new(World { programs, told }));
        let _answers = zruntime::spawn(answer(conn.clone(), world.clone()));
        let bus = Self {
            conn,
            world,
            _answers,
        };
        (bus, own)
    }

    fn told(&self) -> Vec<String> {
        lock(&self.world).told.clone()
    }

    /// Something about a program is different now.
    async fn change(&self, place: usize, change: impl FnOnce(&mut Program)) {
        change(&mut lock(&self.world).programs[place]);
        self.signal(place).await;
    }

    /// Has a program say that something about what it plays is different.
    async fn signal(&self, place: usize) {
        let interface = "org.freedesktop.DBus.Properties";
        let body = (PLAYER, HashMap::<&str, Variant>::new(), Vec::<&str>::new());
        let signal = zbus::Message::signal(PATH, interface, "PropertiesChanged");
        let signal = signal.sender(format!(":1.{place}")).build(&body).unwrap();
        self.conn.send(&signal).await.unwrap();
    }

    /// Another program comes.
    async fn add(&self, program: Program) {
        let name = program.name;
        let place = {
            let mut world = lock(&self.world);
            world.programs.push(program);
            world.programs.len() - 1
        };
        let (bus, body) = ("org.freedesktop.DBus", (name, "", format!(":1.{place}")));
        let signal = zbus::Message::signal("/org/freedesktop/DBus", bus, "NameOwnerChanged");
        let signal = signal.sender(bus).build(&body).unwrap();
        self.conn.send(&signal).await.unwrap();
    }
}

/// Answers for the bus, and for all programs that are not frozen.
async fn answer(conn: Connection, world: Arc<Mutex<World>>) {
    let mut calls = zbus::MessageStream::from(&conn);
    while let Some(Ok(call)) = calls.next().await {
        if call.message_type() != MethodCall {
            continue;
        }
        let header = call.header();
        let to = header.destination().unwrap().to_string();
        let member = header.member().unwrap().to_string();
        let about = call.body().deserialize::<String>().unwrap_or_default();
        let place = |name: &str| {
            let world = lock(&world);
            world.programs.iter().position(|one| one.name == name)
        };
        let done = match member.as_str() {
            "ListNames" => {
                let names: Vec<_> = lock(&world).programs.iter().map(|one| one.name).collect();
                conn.reply(&header, &names).await
            }
            "NameHasOwner" => conn.reply(&header, &place(&about).is_some()).await,
            "GetNameOwner" => {
                let place = place(&about).unwrap();
                conn.reply(&header, &format!(":1.{place}")).await
            }
            _ => {
                let place = place(&to).unwrap();
                let (is_frozen, title) = {
                    let program = &lock(&world).programs[place];
                    (program.is_frozen, program.title)
                };
                if is_frozen {
                    continue;
                }
                match member.as_str() {
                    "GetAll" => conn.reply(&header, &playing(title)).await,
                    "ReadAll" => {
                        let light = Variant::from(2_u32);
                        let appearance = HashMap::from([("color-scheme", light)]);
                        let all = HashMap::from([("org.freedesktop.appearance", appearance)]);
                        conn.reply(&header, &all).await
                    }
                    _ => {
                        lock(&world).told.push(format!("{to} {member}"));
                        conn.reply(&header, &()).await
                    }
                }
            }
        };
        done.unwrap();
    }
}

/// What a player says about a track.
fn playing(title: &str) -> HashMap<&'static str, Variant<'static>> {
    let title = Variant::from(title.to_owned());
    let track: HashMap<&str, Variant> = HashMap::from([("xesam:title", title)]);
    HashMap::from([
        ("PlaybackStatus", Variant::from("Playing")),
        ("Metadata", track.into()),
    ])
}

fn player(name: &'static str, title: &'static str) -> Program {
    Program {
        name,
        is_frozen: false,
        title,
    }
}

fn frozen(name: &'static str) -> Program {
    Program {
        is_frozen: true,
        ..player(name, "Frozen")
    }
}

const ONE: &str = "org.mpris.MediaPlayer2.one";
const TWO: &str = "org.mpris.MediaPlayer2.two";

/// Waits until this is so, but not for long.
async fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let runtime = SharedRuntime::running().unwrap();
    for _ in 0..1000 {
        if is_so() {
            return;
        }
        runtime.sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} never happened");
}

/// Listens to the players. What plays is written down.
fn watch(conn: Connection) -> (Players, Arc<Mutex<Vec<String>>>, Watch) {
    let titles = Arc::new(Mutex::new(Vec::new()));
    let seen = titles.clone();
    let proxy = Proxy::new(move |message| {
        if let Message::Media { state, .. } = message {
            lock(&seen).push(state.title);
        }
    });
    let players = Players::new(conn);
    let watch = listen(players.clone().watch(proxy, false));
    (players, titles, watch)
}

fn last(titles: &Mutex<Vec<String>>) -> String {
    lock(titles).last().cloned().unwrap_or_default()
}

#[test]
fn a_frozen_player_holds_up_nobody() {
    zruntime::block_on(async {
        let (bus, conn) = Bus::new(vec![player(ONE, "One"), player(TWO, "Two")]).await;
        let (players, titles, _watch) = watch(conn);
        until("Two", || last(&titles) == "Two").await;
        lock(&bus.world).programs[0].is_frozen = true;
        // More than the queues of the bus hold.
        for _ in 0..200 {
            bus.signal(0).await;
        }
        bus.change(1, |two| two.title = "Next").await;
        until("Next", || last(&titles) == "Next").await;
        // What it is told has to wait, but not what others are told.
        players.raise("one");
        players.tell(MediaCommand::Pause);
        until("Pause", || bus.told() == [format!("{TWO} Pause")]).await;
    });
}

#[test]
fn a_player_that_goes_on_is_found() {
    zruntime::block_on(async {
        let (bus, conn) = Bus::new(vec![frozen(ONE)]).await;
        let (_players, titles, _watch) = watch(conn);
        let runtime = SharedRuntime::running().unwrap();
        runtime.sleep(PATIENCE + Duration::from_millis(100)).await;
        assert_eq!(last(&titles), "");
        lock(&bus.world).programs[0].is_frozen = false;
        until("Frozen", || last(&titles) == "Frozen").await;
    });
}

#[test]
fn players_that_run_already_are_shown_at_once() {
    zruntime::block_on(async {
        let (bus, conn) = Bus::new(vec![player(ONE, "One"), player(TWO, "Two")]).await;
        let (_players, titles, _watch) = watch(conn);
        until("Two", || last(&titles) == "Two").await;
        assert_eq!(*lock(&titles), ["Two"]);
        bus.add(player("org.mpris.MediaPlayer2.three", "Three"))
            .await;
        until("Three", || last(&titles) == "Three").await;
    });
}

#[test]
fn a_portal_may_come_later() {
    zruntime::block_on(async {
        let (bus, conn) = Bus::new(Vec::new()).await;
        let taste = Arc::new(Mutex::new(Taste::default()));
        let (icon, wishes) = mpmc::unbounded();
        let _watch = listen(portal::watch_taste(conn, taste.clone(), icon));
        let runtime = SharedRuntime::running().unwrap();
        runtime.sleep(Duration::from_millis(100)).await;
        assert!(!lock(&taste).light);
        bus.add(player(PORTAL, "")).await;
        until("a light desktop", || lock(&taste).light).await;
        assert!(matches!(wishes.try_recv(), Ok(Wish::Paint)));
    });
}
