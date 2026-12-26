//! What Barrette itself has to offer in its launcher: settings, themes and commands.

use super::Hit;
use crate::{
    fuzzy,
    settings::{
        Page, SECTIONS,
        words::{others, plain},
    },
    themes::THEMES,
};

/// The most of them that are offered for one text.
const MOST: usize = 4;
/// Fewer letters than this have to be the whole first word. They are the beginning of an
/// application more often.
const LETTERS: usize = 4;
/// How much worse they are than an application that is called the same.
const LESS: i32 = 60;

/// Finds what is called `text`, also in other apps, with how well that fits. Every word has
/// to begin one of the name, or one that says where it belongs, as in `theme snow`.
pub(super) fn find(text: &str) -> Vec<(i32, Hit)> {
    let typed: Vec<String> = text.split_whitespace().map(plain).collect();
    let mut found: Vec<(i32, Hit)> = Vec::new();
    let mut add = |name: &str, belongs: &str, hit: Hit| {
        let score = score(&typed, name, belongs);
        if let Some(score) = score.filter(|_| found.iter().all(|(_, known)| *known != hit)) {
            found.push((score - LESS, hit));
        }
    };
    for (name, belongs, hit) in [
        ("Settings", "Barrette", Hit::Settings("")),
        ("Barrette", "Settings", Hit::Settings("")),
        ("Preferences", "Barrette", Hit::Settings("")),
        ("Hide Barrette", "", Hit::Hide),
        ("Quit Barrette", "", Hit::Quit),
        ("Exit", "Barrette", Hit::Quit),
    ] {
        add(name, belongs, hit);
    }
    for (place, belongs, hit) in [
        ("themes", "Theme", "appearance"),
        ("changed", "Settings", ""),
    ] {
        for (word, belongs) in also(place, belongs) {
            add(word, &belongs, Hit::Settings(hit));
        }
    }
    for theme in THEMES {
        add(theme.name, "Theme", Hit::Theme(theme));
    }
    let says = |word: &str| typed.iter().any(|typed| word.starts_with(&**typed));
    for section in SECTIONS {
        // Most sections are called like a page, and that is meant.
        let is_page = Page::ALL.iter().any(|page| page.label() == section.title);
        if !is_page || says("settings") {
            add(section.title, "Settings", Hit::Settings(section.id));
            for (word, belongs) in also(section.id, "Settings") {
                add(word, &belongs, Hit::Settings(section.id));
            }
        }
        // There is a shortcut for nearly everything else in this list.
        if section.id == "shortcuts" && !says("shortcuts") {
            continue;
        }
        let belongs = format!("{} Settings", section.title);
        for entry in section.entries {
            // The first one of many sections is called the same.
            if entry.works_here() && entry.name() != section.title {
                add(entry.name(), &belongs, Hit::Settings(entry.key));
                let belongs = format!("{} {belongs}", entry.name());
                for (word, belongs) in also(entry.key, &belongs) {
                    add(word, &belongs, Hit::Settings(entry.key));
                }
            }
        }
    }
    found.sort_by_key(|(score, _)| -score);
    found.truncate(MOST);
    found
}

/// How well another word for a page fits, such as `pomodoro` for the timers.
pub(super) fn page(text: &str, page: Page) -> Option<i32> {
    let section = SECTIONS
        .iter()
        .find(|section| section.title == page.label())?;
    let typed: Vec<String> = text.split_whitespace().map(plain).collect();
    let scores = also(section.id, "").filter_map(|(word, all)| score(&typed, word, &all));
    scores.max().map(|score| score - LESS)
}

/// Each of the other words for something, with the rest of them and where it belongs.
fn also(place: &str, belongs: &str) -> impl Iterator<Item = (&'static str, String)> {
    let all = others(place);
    all.split_whitespace()
        .map(move |word| (word, format!("{all} {belongs}")))
}

fn score(typed: &[String], name: &str, belongs: &str) -> Option<i32> {
    let (name, belongs) = (plain(name), plain(belongs));
    let fits = |typed: &str, words: &str| words.split(' ').any(|word| word.starts_with(typed));
    let (own, others): (Vec<&str>, Vec<&str>) = typed
        .iter()
        .map(String::as_str)
        .partition(|word| fits(word, &name));
    let first = own.first()?;
    let letters: usize = typed.iter().map(|word| word.chars().count()).sum();
    let is_enough = letters >= LETTERS || name.split(' ').next() == Some(first);
    if !is_enough || !others.iter().all(|word| fits(word, &belongs)) {
        return None;
    }
    // In another order, the words have no score together.
    fuzzy::score(&own.concat(), &name).or_else(|| fuzzy::score(first, &name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is found, in words.
    fn found(text: &str) -> Vec<&'static str> {
        let words = |(_, hit)| match hit {
            Hit::Settings(place) => place,
            Hit::Theme(theme) => theme.name,
            Hit::Hide => "hide",
            Hit::Quit => "quit",
            other => panic!("{other:?}"),
        };
        find(text).into_iter().map(words).collect()
    }

    #[test]
    fn settings_are_found_by_their_names() {
        for (text, first) in [
            ("settings", ""),
            ("Barrette settings", ""),
            ("preferences", ""),
            ("closed width", "panel.idle_width"),
            ("width closed", "panel.idle_width"),
            ("panel wid", "panel.width"),
            ("time format", "general.clock"),
            ("stats interval", "stats.interval"),
            ("accent color", "appearance.accent"),
            ("Background colour", "appearance.background_color"),
            ("shortcut mirror", "shortcuts.mirror"),
            ("cpu", "stats.cpu_color"),
        ] {
            assert_eq!(found(text).first(), Some(&first), "{text}");
        }
    }

    #[test]
    fn settings_are_found_by_the_words_of_other_apps() {
        for (text, place) in [
            ("color", "appearance.artwork_strength"),
            ("font", "appearance.font"),
            ("font size", "appearance.font_size"),
            ("theme", "appearance"),
            ("dark mode", "appearance"),
            ("startup", "general.launch_at_login"),
            ("clock", "general.clock"),
            ("hotkey", "shortcuts"),
            ("keyboard", "shortcuts"),
            ("animation", "appearance.motion"),
            ("monitor", "panel.screen"),
            ("transparency", "appearance.opacity"),
            ("zoom", "mirror.zoom"),
            ("text zoom", "appearance.font_size"),
            ("reset", ""),
            ("reset settings", ""),
            ("pomodoro settings", "timers"),
        ] {
            assert!(found(text).contains(&place), "{text}: {:?}", found(text));
        }
    }

    #[test]
    fn pages_are_found_by_the_words_of_other_apps() {
        assert!(page("pomodoro", Page::Timers).is_some());
        assert!(page("webcam", Page::Mirror).is_some());
        for (text, meant) in [
            ("pom", Page::Timers),
            ("webcam", Page::Notes),
            ("", Page::Notes),
        ] {
            assert_eq!(page(text, meant), None, "{text}");
        }
    }

    #[test]
    fn sections_are_found_unless_a_page_is_meant() {
        assert_eq!(found("appearance"), ["appearance"]);
        assert_eq!(found("themes"), ["appearance"]);
        assert_eq!(found("notes settings")[0], "notes");
        assert!(!found("notes").contains(&"notes"));
    }

    #[test]
    fn themes_and_commands_are_found() {
        for text in ["snow", "theme snow", "Snow theme"] {
            assert_eq!(found(text), ["Snow"], "{text}");
        }
        assert_eq!(found("quit"), ["quit"]);
        assert_eq!(found("exit"), ["quit"]);
        assert_eq!(found("hide")[0], "hide");
        assert_eq!(found("barrette"), ["", "hide", "quit"]);
    }

    #[test]
    fn a_few_letters_mean_something_else() {
        for text in ["", "s", "set", "clo", "wid", "the", "tide", "closed door"] {
            assert!(found(text).is_empty(), "{text}: {:?}", found(text));
        }
        assert!(found("show").len() <= MOST);
    }
}
