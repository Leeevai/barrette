//! Other words that people look for settings with, such as those of other apps.

/// The words by the key of a setting, or by the id of a section for all of its settings.
/// What is in the name of a setting already does not need to be here.
const OTHERS: &[(&str, &str)] = &[
    (
        "general.launch_at_login",
        "startup autostart boot launch automatically",
    ),
    ("general.tray_icon", "tray menubar status dock taskbar"),
    ("general.clock", "clock region locale"),
    ("general.dates", "region locale"),
    ("general.numbers", "decimal separator region locale"),
    ("general.haptics", "vibration trackpad"),
    ("general.look_for_updates", "upgrade version automatic"),
    ("appearance.background", "wallpaper"),
    ("appearance.opacity", "transparency transparent translucent"),
    ("appearance.accent_from", "highlight"),
    ("appearance.accent", "highlight"),
    ("appearance.corner_radius", "rounded"),
    ("appearance.font", "typeface"),
    ("appearance.font_size", "font zoom scale bigger larger"),
    ("appearance.contrast", "readability"),
    ("appearance.motion", "animations effects"),
    ("appearance.motion_speed", "animations"),
    ("appearance.opening", "animations"),
    ("appearance.closing", "animations"),
    ("appearance.turning", "animations transition"),
    ("panel.screen", "monitor display"),
    ("panel.position", "left right center"),
    ("panel.width", "size"),
    ("panel.height", "size"),
    ("panel.idle_width", "size"),
    ("panel.idle_height", "size"),
    ("panel.gap", "margin floating"),
    ("panel.closed_left", "widgets"),
    ("panel.closed_right", "widgets"),
    ("panel.open_on", "hover click"),
    ("panel.hide_idle", "autohide invisible"),
    ("panel.hide_fullscreen", "fullscreen video games"),
    ("panel.pages", "tabs order"),
    ("panel.pinned", "favorites tabs"),
    ("panel.icons", "tabs toolbar"),
    ("panel.swipe", "gestures"),
    ("panel.show_clock", "clock"),
    ("panel.announce_power", "notifications battery"),
    ("panel.announce_messages", "notifications scripts progress"),
    ("panel.announce_volume", "notifications sound"),
    ("panel.low_battery", "notifications warning"),
    ("panel.very_low_battery", "notifications warning"),
    ("player", "music media"),
    ("player.closed_artwork", "cover album"),
    ("player.visualizer", "equalizer animations"),
    ("player.announce", "notifications song"),
    ("player.artwork_shape", "cover album"),
    ("player.artwork_glow", "cover album"),
    ("player.seek_buttons", "skip rewind forward"),
    ("player.seek_seconds", "skip rewind forward"),
    ("player.ignore_apps", "exclude block"),
    ("clipboard", "copy paste"),
    ("clipboard.keep", "delete expire"),
    ("clipboard.limit", "maximum"),
    ("clipboard.images", "images screenshots"),
    ("clipboard.skip_secrets", "privacy private"),
    ("clipboard.ignore_apps", "exclude block privacy private"),
    ("clipboard.announce", "notifications"),
    ("clipboard.plain_text", "formatting"),
    ("stats", "performance activity usage"),
    ("stats.interval", "refresh update"),
    ("stats.closed_interval", "refresh update"),
    ("stats.home", "widgets"),
    ("stats.processes", "processes tasks"),
    ("shelf", "airdrop"),
    ("shelf.badge", "badge"),
    ("launcher", "search spotlight"),
    ("launcher.pinned", "favorites applications"),
    ("launcher.icons", "applications"),
    ("launcher.names", "applications labels"),
    ("calendar", "events agenda"),
    ("calendar.links", "subscribe online"),
    ("calendar.refresh", "update"),
    ("calendar.remind", "notifications alert"),
    ("calendar.sound", "mute"),
    ("notes", "memo"),
    ("notes.folder", "directory location"),
    ("notes.size", "font zoom"),
    ("timers", "pomodoro stopwatch countdown alarm"),
    ("timers.sound", "mute"),
    ("timers.rounds", "rounds sessions cycles"),
    ("timers.goes_on", "automatically"),
    ("counters", "habits goals"),
    ("counters.remind", "notifications"),
    ("translate", "language translation"),
    ("translate.key", "password token"),
    ("translate.size", "font zoom"),
    ("mirror", "camera webcam"),
    ("mirror.flipped", "flip mirrored"),
    ("mirror.zoom", "closer"),
    ("shortcuts", "hotkeys keyboard keybindings"),
    ("themes", "themes dark light mode skin scheme"),
    ("changed", "reset restore defaults"),
];

/// Other words for a setting or a section, with spaces between them. Two things that are no
/// setting are here as well: the `themes`, and what was `changed` and can be reset.
pub(crate) fn others(place: &str) -> &'static str {
    let mut all = OTHERS.iter();
    all.find(|(key, _)| *key == place)
        .map_or("", |(_, words)| words)
}

/// Whether the words of `query` mean this place, and nothing else. A few letters are not
/// enough for that.
pub(crate) fn mean(query: &str, place: &str) -> bool {
    let query = plain(query);
    let fits = |typed: &str| others(place).split(' ').any(|word| word.starts_with(typed));
    query.trim().len() > 2 && query.split_whitespace().all(fits)
}

/// Small letters, and one spelling for words that Americans write in another way.
pub(crate) fn plain(text: &str) -> String {
    let mut text = text.to_lowercase();
    for (british, american) in [
        ("colour", "color"),
        ("grey", "gray"),
        ("centre", "center"),
        ("favourite", "favorite"),
        ("analogue", "analog"),
    ] {
        if text.contains(british) {
            text = text.replace(british, american);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{SECTIONS, entries};

    #[test]
    fn the_words_belong_to_something_and_are_found() {
        for (place, words) in OTHERS {
            let is_section = SECTIONS.iter().any(|section| section.id == *place);
            let is_entry = entries().any(|entry| entry.key == *place);
            assert!(
                is_section || is_entry || ["themes", "changed"].contains(place),
                "{place}"
            );
            assert_eq!(others(place), *words, "{place} is there twice");
            assert_eq!(plain(words), *words, "{place}");
        }
    }

    #[test]
    fn a_few_letters_mean_no_place() {
        for text in ["theme", "Dark mode", "ski"] {
            assert!(mean(text, "themes"), "{text}");
        }
        for text in ["", "  ", "da", "darkness", "dark colour"] {
            assert!(!mean(text, "themes"), "{text}");
        }
    }

    #[test]
    fn both_spellings_are_the_same() {
        assert_eq!(plain("Grey Colours"), plain("gray colors"));
    }
}
