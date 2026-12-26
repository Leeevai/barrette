//! Links in the text of an event.

/// Where calls take place.
const CALLS: &[&str] = &[
    "zoom.us",
    "zoomgov.com",
    "meet.google.com",
    "teams.microsoft.com",
    "teams.live.com",
    "webex.com",
    "whereby.com",
    "meet.jit.si",
    "gotomeeting.com",
    "chime.aws",
    "discord.gg",
    "facetime.apple.com",
];

/// Where an event leads to: to a call, wherever its link was put, or else to its
/// own link. Anybody can send an invitation, so not every link is good.
pub fn link(own: &str, place: &str, about: &str) -> String {
    let call = [place, own, about].into_iter().find_map(call);
    let own = Some(own).filter(|own| leads_somewhere(own));
    call.or(own).unwrap_or_default().to_owned()
}

/// Whether text is a link, and nothing that would open a file or start a program right
/// away: systems open all of them in the same way.
pub fn leads_somewhere(link: &str) -> bool {
    let Some((scheme, _)) = link.split_once(':') else {
        return false;
    };
    // A single letter is a drive.
    scheme.len() > 1
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && !["file", "shell"].contains(&scheme.to_ascii_lowercase().as_str())
}

/// The first link to a call in some text.
pub(super) fn call(text: &str) -> Option<&str> {
    links(text).find(|link| {
        let host = link.split('/').nth(2).unwrap_or_default();
        let is_part = |known: &&str| {
            let before = host.strip_suffix(*known);
            before.is_some_and(|before| before.is_empty() || before.ends_with('.'))
        };
        CALLS.iter().any(is_part)
    })
}

fn links(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("https://").map(|(start, _)| {
        let rest = &text[start..];
        let is_over = |sign: char| sign.is_whitespace() || "<>\"'()[]{}|\\^`".contains(sign);
        let link = &rest[..rest.find(is_over).unwrap_or(rest.len())];
        link.trim_end_matches(['.', ',', ';', ':', '!', '?'])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_found_in_text() {
        let text =
            "Agenda: https://example.com/a.\nJoin <https://us02web.zoom.us/j/123?pwd=a.b>, or call";
        assert_eq!(call(text), Some("https://us02web.zoom.us/j/123?pwd=a.b"));
        assert_eq!(
            call("(https://meet.google.com/abc-defg-hij)."),
            Some("https://meet.google.com/abc-defg-hij")
        );
        assert_eq!(
            call("https://notzoom.us/j/1 and https://zoom.us.example.com"),
            None
        );
        assert_eq!(call("Room 4, https://"), None);
    }

    #[test]
    fn files_and_programs_are_no_links() {
        for link in ["https://example.com", "mailto:a@example.com", "zoommtg://x"] {
            assert!(leads_somewhere(link), "{link}");
        }
        for other in [
            r"C:\Windows\notepad.exe",
            "calc.exe",
            "/usr/bin/true",
            "file:///C:/Windows/notepad.exe",
            "File:///System/Applications/Calculator.app",
            "Shell:AppsFolder",
            "two words: more",
            "",
        ] {
            assert!(!leads_somewhere(other), "{other}");
            assert_eq!(link(other, "Room 4", ""), "");
        }
    }

    #[test]
    fn a_call_comes_before_other_links() {
        let (own, call) = ("https://example.com/event", "https://meet.jit.si/tea");
        assert_eq!(link(own, "Room 4", ""), own);
        assert_eq!(link(own, "Room 4", &format!("Join: {call}")), call);
        assert_eq!(link("", call, ""), call);
        assert_eq!(link("", "Room 4", "See https://example.com"), "");
    }
}
