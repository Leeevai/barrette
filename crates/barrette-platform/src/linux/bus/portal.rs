//! The portal, where programs ask the desktop for things: how it should look, and
//! shortcuts in Wayland sessions.

use super::{Taste, Watch, has_owner, insist, listen, lock, new_owner, owners, tray::Wish};
use crate::{Message, Proxy, Request, linux::ID};
use barrette_core::{keys::Chord, media::MediaCommand, settings::Page};
use barrette_ui::View;
use futures_util::{StreamExt, stream::select};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use zbus::{
    Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant,
    message::{Body, Type::Signal},
};
use zruntime::mpmc;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const GNOME: &str = "org.gnome.desktop.interface";
const KDE: &str = "org.kde.kdeglobals.KDE";
const APPEARANCE: &str = "org.freedesktop.appearance";

type Options<'a> = HashMap<&'a str, Variant<'a>>;
type Values = HashMap<String, OwnedVariant>;

/// What can happen to the portal.
enum News {
    /// A setting changed.
    Set(zbus::Result<zbus::Message>),
    /// The portal came or went.
    Moved(zbus::Result<zbus::Message>),
}

/// Finds out how the desktop is set up, now and whenever that changes.
pub(crate) async fn watch_taste(
    conn: Connection,
    taste: Arc<Mutex<Taste>>,
    icon: mpmc::Sender<Wish>,
) -> zbus::Result<()> {
    let set = MatchRule::builder()
        .msg_type(Signal)
        .interface(SETTINGS)
        .member("SettingChanged")
        .build()?;
    let set = MessageStream::for_match_rule(set, &conn, None).await?;
    let moved = owners(&conn, PORTAL).await?;
    let mut news = select(set.map(News::Set), moved.map(News::Moved));
    let read = || listen(read_taste(conn.clone(), taste.clone(), icon.clone()));
    // At login, the portal may start after this program. Asking would start it, but where
    // there is none that takes long.
    let mut _reads: Option<Watch> = has_owner(&conn, PORTAL).await?.then(read);
    while let Some(news) = news.next().await {
        match news {
            News::Set(change) => {
                let change = change?;
                let change = change
                    .body()
                    .deserialize::<(String, String, OwnedVariant)>();
                if let Ok((space, key, value)) = &change {
                    learn(&taste, &icon, [(&**space, &**key, &**value)]);
                }
            }
            News::Moved(message) => {
                if !new_owner(&message?)?.is_empty() {
                    _reads = Some(read());
                }
            }
        }
    }
    Ok(())
}

/// Reads all settings that matter here.
async fn read_taste(
    conn: Connection,
    taste: Arc<Mutex<Taste>>,
    icon: mpmc::Sender<Wish>,
) -> zbus::Result<()> {
    let spaces = &[GNOME, KDE, APPEARANCE][..];
    let ask = || conn.call_method(Some(PORTAL), PATH, Some(SETTINGS), "ReadAll", &spaces);
    let all = insist(ask).await?;
    let all: HashMap<String, Values> = all.body().deserialize()?;
    let all = all.iter().flat_map(|(space, values)| {
        let values = values.iter();
        values.map(move |(key, value)| (&**space, &**key, &**value))
    });
    learn(&taste, &icon, all);
    Ok(())
}

/// Takes in settings, and has the icon in the tray follow them.
fn learn<'a>(
    taste: &Mutex<Taste>,
    icon: &mpmc::Sender<Wish>,
    settings: impl IntoIterator<Item = (&'a str, &'a str, &'a Variant<'a>)>,
) {
    let mut taste = lock(taste);
    let was_light = taste.light;
    for (space, key, value) in settings {
        taste.learn(space, key, value);
    }
    if taste.light != was_light {
        icon.try_send(Wish::Paint).ok();
    }
}

impl Taste {
    /// Takes in one setting, if it matters here.
    fn learn(&mut self, space: &str, key: &str, value: &Variant<'_>) {
        match (space, key, value) {
            (_, _, Variant::Variant(value)) => self.learn(space, key, value),
            (GNOME, "enable-animations", Variant::Bool(on)) => self.reduce_motion = !on,
            (GNOME, "clock-format", Variant::Str(format)) => {
                self.twelve_hours = Some(format.as_str() == "12h");
            }
            (APPEARANCE, "reduced-motion", Variant::U32(reduce)) => {
                self.reduce_motion = *reduce == 1;
            }
            (APPEARANCE, "contrast", Variant::U32(contrast)) => {
                self.more_contrast = *contrast == 1;
            }
            (APPEARANCE, "color-scheme", Variant::U32(scheme)) => self.light = *scheme == 2,
            (KDE, "AnimationDurationFactor", Variant::Str(factor)) => {
                self.reduce_motion = factor.trim().parse() == Ok(0.0);
            }
            _ => {}
        }
    }
}

/// Registers shortcuts, and does so again when another portal takes over.
pub(crate) async fn shortcuts(
    conn: Connection,
    proxy: Proxy,
    wanted: Vec<(Request, Chord)>,
) -> zbus::Result<()> {
    let mut moved = owners(&conn, PORTAL).await?;
    let register = || listen(register(conn.clone(), proxy.clone(), wanted.clone()));
    let mut registers = Some(register());
    while let Some(message) = moved.next().await {
        if !new_owner(&message?)?.is_empty() {
            // The shortcuts of the last one end first.
            drop(registers.take());
            registers = Some(register());
        }
    }
    Ok(())
}

/// Registers shortcuts and tells the program when one is pressed.
async fn register(
    conn: Connection,
    proxy: Proxy,
    wanted: Vec<(Request, Chord)>,
) -> zbus::Result<()> {
    // Desktops only trust programs that they know. This tells them which one it is.
    let registry = Some("org.freedesktop.host.portal.Registry");
    let about = &(ID, Options::new());
    let introduce = || conn.call_method(Some(PORTAL), PATH, registry, "Register", about);
    // The bus hands all questions to a portal that starts late. This one can be asked twice.
    // A second session with the same name fails, so that has to wait for an answer.
    insist(introduce).await.ok();
    let pressed = MatchRule::builder()
        .msg_type(Signal)
        .interface(SHORTCUTS)
        .member("Activated")
        .build()?;
    let mut pressed = MessageStream::for_match_rule(pressed, &conn, None).await?;
    let options = Options::from([
        ("handle_token", "barrette_session".into()),
        ("session_handle_token", "barrette".into()),
    ]);
    let hint = "barrette: this desktop does not let programs register shortcuts. Its own \
                settings can run \"barrette toggle\" when keys are pressed";
    let options = (options,);
    let create = || ask(&conn, "barrette_session", "CreateSession", &options);
    let created = insist(create).await;
    let session = created.ok().flatten().and_then(|values| {
        let session = values.get("session_handle")?;
        match &**session {
            Variant::Str(path) => Some(path.to_string()),
            Variant::ObjectPath(path) => Some(path.to_string()),
            _ => None,
        }
    });
    let Some(session) = session else {
        report!("{hint}");
        return Ok(());
    };
    let session = Session {
        conn: conn.clone(),
        path: OwnedObjectPath::try_from(session)?,
    };
    let names: Vec<&str> = wanted.iter().map(|(request, _)| name(request)).collect();
    let list: Vec<(&str, Options)> = wanted
        .iter()
        .zip(&names)
        .map(|((_, chord), name)| {
            let about = Options::from([
                ("description", describe(name).into()),
                ("preferred_trigger", trigger(chord).into()),
            ]);
            (*name, about)
        })
        .collect();
    let options = Options::from([("handle_token", "barrette_bind".into())]);
    let body = (&session.path, list, "", options);
    let bind = || ask(&conn, "barrette_bind", "BindShortcuts", &body);
    if insist(bind).await?.is_none() {
        report!("barrette: the desktop did not register the shortcuts");
    }
    while let Some(press) = pressed.next().await {
        let press = press?;
        let (from, name, _, _): (OwnedObjectPath, String, u64, Values) =
            press.body().deserialize()?;
        let place = names.iter().position(|other| *other == name);
        if let Some(place) = place.filter(|_| from == session.path) {
            proxy.send(Message::Asked(wanted[place].0.clone()));
        }
    }
    Ok(())
}

/// Shortcuts belong to a session, and end with it.
struct Session {
    conn: Connection,
    path: OwnedObjectPath,
}

impl Drop for Session {
    fn drop(&mut self) {
        let (conn, path) = (self.conn.clone(), self.path.clone());
        let close = async move {
            let interface = Some("org.freedesktop.portal.Session");
            conn.call_method(Some(PORTAL), &path, interface, "Close", &())
                .await
                .ok();
        };
        zruntime::spawn(close).detach();
    }
}

/// Asks the portal for something that takes a while. The answer comes as a signal,
/// and is none if the person or the desktop said no.
async fn ask<B>(
    conn: &Connection,
    token: &str,
    method: &str,
    body: &B,
) -> zbus::Result<Option<Values>>
where
    B: serde::Serialize + zbus::DynamicType,
{
    let own = conn.unique_name().map(|name| name.to_string());
    let own = own.unwrap_or_default();
    let own = own.trim_start_matches(':').replace('.', "_");
    let path = format!("{PATH}/request/{own}/{token}");
    let answer = MatchRule::builder()
        .msg_type(Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .path(path)
        .build()?;
    let mut answers = MessageStream::for_match_rule(answer, conn, None).await?;
    conn.call_method(Some(PORTAL), PATH, Some(SHORTCUTS), method, body)
        .await?;
    let Some(answer) = answers.next().await else {
        return Ok(None);
    };
    let answer = answer?;
    let read = |body: Body| body.deserialize::<(u32, Values)>();
    let (code, values) = read(answer.body())?;
    Ok((code == 0).then_some(values))
}

/// What a request is called on the bus. Desktops keep the keys that somebody chose there
/// under this name, so none of them can ever change.
fn name(request: &Request) -> &'static str {
    match request {
        Request::Toggle => "toggle",
        Request::Open => "open",
        Request::Show(View::Page(page)) => match page {
            Page::Home => "show-page-home",
            Page::Shelf => "show-page-shelf",
            Page::Clipboard => "show-page-clipboard",
            Page::Launcher => "show-page-launcher",
            Page::Calendar => "show-page-calendar",
            Page::Notes => "show-page-notes",
            Page::Stats => "show-page-stats",
            Page::Timers => "show-page-timers",
            Page::Counters => "show-page-counters",
            Page::Translate => "show-page-translate",
            Page::Mirror => "show-page-mirror",
        },
        Request::Show(View::Settings) => "show-settings",
        Request::Show(View::Welcome) => "show-welcome",
        Request::Translate => "translate",
        Request::Hide => "hide",
        Request::Media(command) => match command {
            MediaCommand::Play => "media-play",
            MediaCommand::Pause => "media-pause",
            MediaCommand::Toggle => "media-toggle",
            MediaCommand::Next => "media-next",
            MediaCommand::Previous => "media-previous",
            MediaCommand::Seek { .. } => "media-seek",
        },
        Request::Quit => "quit",
    }
}

/// What people read in the settings of the desktop.
fn describe(name: &str) -> String {
    let words = name.replace('-', " ");
    let mut letters = words.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// Keys in the way that desktops agreed on.
fn trigger(chord: &Chord) -> String {
    let held = [
        (chord.control, "CTRL+"),
        (chord.alt, "ALT+"),
        (chord.shift, "SHIFT+"),
        (chord.command, "LOGO+"),
    ];
    let mut text: String = held
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
    text += match chord.key.as_str() {
        "Space" => "space",
        "Enter" => "Return",
        "Backspace" => "BackSpace",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "`" => "grave",
        "-" => "minus",
        "=" => "equal",
        "[" => "bracketleft",
        "]" => "bracketright",
        "\\" => "backslash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        letter if letter.chars().count() == 1 => return text + &letter.to_lowercase(),
        other => other,
    };
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_for_the_desktop() {
        let trigger = |text| trigger(&Chord::parse(text).unwrap());
        assert_eq!(trigger("Ctrl+Shift+Space"), "CTRL+SHIFT+space");
        assert_eq!(trigger("Super+Alt+V"), "ALT+LOGO+v");
        assert_eq!(trigger("F9"), "F9");
        assert_eq!(trigger("Ctrl+PageUp"), "CTRL+Page_Up");
        assert_eq!(trigger("Alt+/"), "ALT+slash");
    }

    #[test]
    fn requests_have_the_names_that_desktops_know() {
        // What version 0.2.2 registered, in the order of the settings.
        let known = [
            "toggle",
            "show-page-clipboard",
            "show-page-launcher",
            "translate",
            "show-page-notes",
            "show-page-calendar",
            "show-page-timers",
            "show-page-counters",
            "show-page-shelf",
            "show-page-stats",
            "show-page-mirror",
            "hide",
            "media-toggle",
            "media-next",
            "media-previous",
        ];
        let pages = Page::ALL.iter();
        let mut requests: Vec<_> = pages.map(|&page| Request::Show(View::Page(page))).collect();
        requests.extend([Request::Toggle, Request::Translate, Request::Hide]);
        let commands = [
            MediaCommand::Toggle,
            MediaCommand::Next,
            MediaCommand::Previous,
        ];
        requests.extend(commands.map(Request::Media));
        let names: Vec<_> = requests.iter().map(name).collect();
        for known in known {
            assert!(names.contains(&known), "{known}");
        }
        // Home has no keys of its own, and those of the translator ask for a translation.
        assert_eq!(names.len(), known.len() + 2);
        assert_eq!(describe("media-next"), "Media next");
    }

    #[test]
    fn settings_of_different_desktops_are_understood() {
        let mut taste = Taste::default();
        taste.learn(GNOME, "clock-format", &"12h".into());
        taste.learn(GNOME, "enable-animations", &false.into());
        taste.learn(APPEARANCE, "color-scheme", &2_u32.into());
        taste.learn(APPEARANCE, "contrast", &1_u32.into());
        let expected = Taste {
            twelve_hours: Some(true),
            reduce_motion: true,
            more_contrast: true,
            light: true,
        };
        assert_eq!(taste, expected);
        taste.learn(KDE, "AnimationDurationFactor", &"0.5".into());
        assert!(!taste.reduce_motion);
        taste.learn(KDE, "AnimationDurationFactor", &"0".into());
        assert!(taste.reduce_motion);
        taste.learn(GNOME, "font-name", &"Cantarell 11".into());
    }
}
