//! What other programs say at the notch, with `barrette say`.

use crate::paths::file_name;

/// The most characters of a text that are kept. There is no room for more.
const LONGEST: usize = 200;
/// The most characters of a link.
const LONGEST_LINK: usize = 2000;
/// The most things that are kept at once.
const MOST: usize = 20;
/// How long something can be read that is said once, in seconds.
pub const READ: f64 = 5.0;
/// How long a program can be silent about something that goes on. After that, nobody
/// believes it any more.
const SILENCE: f64 = 600.0;

/// Something that a program says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saying {
    /// What it is about. Whatever is said next about the same takes its place.
    pub name: String,
    pub text: String,
    /// How much is done, in percent, if this is about something that takes a while.
    pub progress: Option<f32>,
    /// The link or the file that a click opens.
    pub open: Option<String>,
}

impl Saying {
    /// Whether there is more to come. If not, this is the last word.
    pub fn goes_on(&self) -> bool {
        self.progress.is_some_and(|percent| percent < 100.0)
    }

    /// Where a click leads: the site of the link, or the name of the file.
    pub fn leads_to(&self) -> Option<String> {
        let open = self.open.as_deref()?;
        Some(site(open).map_or_else(|| line(&file_name(open)), line))
    }
}

/// The site that a link leads to, if it is one to a page on the web.
pub fn site(link: &str) -> Option<&str> {
    let (scheme, rest) = link.split_once("://")?;
    let web = ["https", "http"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    let odd = |sign: char| sign.is_control() || sign.is_whitespace();
    if !web || link.contains(odd) || link.chars().nth(LONGEST_LINK).is_some() {
        return None;
    }
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    // Before an @ stands who somebody is there, which can look like another site.
    let site = rest[..end].rsplit('@').next()?;
    let site = site.strip_prefix("www.").unwrap_or(site);
    (!site.is_empty()).then_some(site)
}

/// A text as one line that is not too long, without signs that nobody sees. Some of them
/// would turn around the order of what stands beside them.
pub fn line(text: &str) -> String {
    let unseen = |sign: &char| {
        matches!(
            sign,
            '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{feff}'
        )
    };
    let (mut line, mut count, mut space) = (String::new(), 0, false);
    for sign in text.chars().filter(|sign| !unseen(sign)) {
        if sign.is_whitespace() || sign.is_control() {
            space = count > 0;
            continue;
        }
        count += 1 + usize::from(space);
        if count > LONGEST {
            line.push('…');
            break;
        }
        if std::mem::take(&mut space) {
            line.push(' ');
        }
        line.push(sign);
    }
    line
}

/// Something that was said, for as long as it is there.
#[derive(Debug)]
struct Kept {
    saying: Saying,
    /// For how many seconds it still has to be seen, if it is the last word.
    left: f64,
    /// When it goes. The time of a last word only passes while that can be seen.
    until: Option<f64>,
    /// Whether it has been seen.
    seen: bool,
    /// Whether somebody only wants to hear how it ends.
    away: bool,
}

/// Everything that programs say, in the order in which it began or was over. Times are in
/// seconds, counted from any moment.
#[derive(Debug, Default)]
pub struct Sayings(Vec<Kept>);

impl Sayings {
    /// Takes in what a program says. Without any words, nothing goes on any more. What was
    /// said about that in the end stays for as long as any last word.
    pub fn hear(&mut self, mut saying: Saying, now: f64) {
        let at = self.find(&saying.name);
        if saying.text.is_empty() && saying.progress.is_none() {
            if let Some(at) = at.filter(|at| self.0[*at].saying.goes_on()) {
                self.0.remove(at);
            }
            return;
        }
        let last = at.map(|at| &self.0[at]);
        // What is left out stays as it was.
        let named = last.filter(|last| last.saying.goes_on() && !saying.name.is_empty());
        if saying.text.is_empty() {
            let text = named.map_or(&saying.name, |last| &last.saying.text);
            saying.text = text.clone();
        }
        if saying.open.is_none() {
            saying.open = named.and_then(|last| last.saying.open.clone());
        }
        let goes_on = saying.goes_on();
        let until = goes_on.then_some(now + SILENCE);
        let seen = last.is_some_and(|last| last.seen && last.saying == saying);
        if let Some(at) = at {
            let last = &mut self.0[at];
            if goes_on && last.saying.goes_on() {
                (last.saying, last.until) = (saying, until);
                return;
            }
            self.0.remove(at);
        }
        if self.0.len() >= MOST {
            self.0.remove(0);
        }
        self.0.push(Kept {
            saying,
            left: READ,
            until,
            seen,
            away: false,
        });
    }

    /// What is to be seen now, and how many others go on beside it. Last words come first,
    /// one after the other. Of what goes on, it is what began last.
    pub fn shown(&self) -> Option<(&Saying, usize)> {
        let saying = &self.0[self.first()?].saying;
        let others = self.0.iter().filter(|kept| !kept.away).count() - 1;
        Some((saying, if saying.goes_on() { others } else { 0 }))
    }

    fn first(&self) -> Option<usize> {
        let mut all = self.0.iter();
        let last_word = all.position(|kept| !kept.saying.goes_on());
        last_word.or_else(|| self.0.iter().rposition(|kept| !kept.away))
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|kept| kept.saying.name == name)
    }

    /// Says whether somebody can see what is [`shown`](Self::shown). Returns whether that
    /// is so for the first time.
    pub fn see(&mut self, seen: bool, now: f64) -> bool {
        let Some(at) = self.first() else {
            return false;
        };
        let kept = &mut self.0[at];
        if !kept.saying.goes_on() {
            match kept.until {
                None if seen => kept.until = Some(now + kept.left),
                Some(until) if !seen => (kept.left, kept.until) = (until - now, None),
                _ => {}
            }
        }
        seen && !std::mem::replace(&mut kept.seen, true)
    }

    /// Lets go of what is over.
    pub fn tick(&mut self, now: f64) {
        self.0
            .retain(|kept| kept.until.is_none_or(|until| until > now));
    }

    /// When the next one goes, if nobody says anything before.
    pub fn next_end(&self) -> Option<f64> {
        let ends = self.0.iter().filter_map(|kept| kept.until);
        ends.min_by(f64::total_cmp)
    }

    /// Somebody has seen enough of it. If it goes on, only its last word comes back.
    pub fn put_away(&mut self, name: &str) {
        let Some(at) = self.find(name) else {
            return;
        };
        if self.0[at].saying.goes_on() {
            self.0[at].away = true;
        } else {
            self.0.remove(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a program says about something, and how far that is.
    fn say(sayings: &mut Sayings, name: &str, text: &str, progress: Option<f32>, now: f64) {
        let saying = Saying {
            name: name.into(),
            text: text.into(),
            progress,
            open: None,
        };
        sayings.hear(saying, now);
    }

    /// The text that is shown, and how many others there are.
    fn shown(sayings: &Sayings) -> (&str, usize) {
        let shown = sayings.shown();
        shown.map_or(("", 0), |(saying, others)| (&saying.text, others))
    }

    /// Lets time pass while everything can be seen.
    fn watch(sayings: &mut Sayings, times: std::ops::Range<u32>) {
        for now in times {
            sayings.tick(now.into());
            sayings.see(true, now.into());
        }
    }

    #[test]
    fn a_notice_goes_once_it_was_seen_for_long_enough() {
        let mut sayings = Sayings::default();
        say(&mut sayings, "", "Tests passed", None, 0.0);
        sayings.tick(9000.0);
        assert_eq!(shown(&sayings), ("Tests passed", 0), "nobody was there");
        assert_eq!(sayings.next_end(), None);
        assert!(sayings.see(true, 9000.0), "for the first time");
        assert!(!sayings.see(true, 9002.0));
        // Something else is in front of it for a while.
        assert!(!sayings.see(false, 9003.0));
        sayings.tick(9100.0);
        assert!(!sayings.see(true, 9100.0), "that was before");
        assert_eq!(sayings.next_end(), Some(9102.0), "it goes on from there");
        sayings.tick(9102.0);
        assert_eq!(sayings.shown(), None);
        assert!(!sayings.see(true, 9102.0));
    }

    #[test]
    fn progress_stays_until_its_last_word() {
        let mut sayings = Sayings::default();
        for percent in 0..100_u8 {
            let now = f64::from(percent) * 60.0;
            say(&mut sayings, "a", "Building", Some(percent.into()), now);
            sayings.tick(now + 59.0);
            assert_eq!(shown(&sayings), ("Building", 0));
            assert_eq!(sayings.see(true, now), percent == 0, "it is said once");
        }
        say(&mut sayings, "a", "Built", None, 6000.0);
        assert_eq!(sayings.next_end(), None, "nobody has seen that yet");
        assert!(sayings.see(true, 6000.0), "so is the last word");
        assert_eq!(sayings.next_end(), Some(6000.0 + READ));
        // Everything that is done is over by itself, too.
        say(&mut sayings, "a", "", Some(99.0), 6001.0);
        assert_eq!(
            shown(&sayings),
            ("a", 0),
            "there is always something to read"
        );
        say(&mut sayings, "a", "", Some(100.0), 6002.0);
        assert!(sayings.see(true, 6002.0));
        say(&mut sayings, "a", "", Some(100.0), 6003.0);
        assert!(!sayings.see(true, 6003.0), "that is no news");
        sayings.tick(6003.0 + READ);
        assert_eq!(sayings.shown(), None);
    }

    #[test]
    fn a_program_that_dies_is_not_believed_for_ever() {
        let mut sayings = Sayings::default();
        say(&mut sayings, "a", "Building", Some(40.0), 0.0);
        sayings.see(true, 0.0);
        sayings.tick(500.0);
        say(&mut sayings, "a", "", Some(41.0), 500.0);
        assert_eq!(sayings.next_end(), Some(500.0 + SILENCE));
        sayings.tick(1000.0);
        assert_eq!(shown(&sayings), ("Building", 0));
        sayings.tick(500.0 + SILENCE);
        assert_eq!(sayings.shown(), None);
        // It was only slow, and comes back.
        say(&mut sayings, "a", "Building", Some(42.0), 2000.0);
        assert_eq!(shown(&sayings), ("Building", 0));
    }

    #[test]
    fn what_began_last_is_seen_and_the_others_are_counted() {
        let mut sayings = Sayings::default();
        say(&mut sayings, "a", "Backup", Some(10.0), 0.0);
        say(&mut sayings, "b", "Building", Some(20.0), 1.0);
        assert_eq!(shown(&sayings), ("Building", 1));
        say(&mut sayings, "a", "", Some(11.0), 2.0);
        assert_eq!(shown(&sayings), ("Building", 1), "they do not take turns");
        // Last words come first, each for as long as any.
        say(&mut sayings, "a", "Backed up", None, 3.0);
        say(&mut sayings, "", "Mail", None, 3.0);
        assert_eq!(shown(&sayings), ("Backed up", 0));
        watch(&mut sayings, 3..9);
        assert_eq!(shown(&sayings), ("Mail", 0));
        watch(&mut sayings, 9..14);
        assert_eq!(
            shown(&sayings),
            ("Building", 0),
            "it was there all the time"
        );
        say(&mut sayings, "b", "", None, 14.0);
        assert_eq!(sayings.shown(), None, "without a word");
        say(&mut sayings, "b", "", None, 14.0);
        assert_eq!(sayings.shown(), None);
        // A script can always say that in the end.
        say(&mut sayings, "b", "Built", None, 15.0);
        say(&mut sayings, "b", "", None, 15.0);
        assert_eq!(shown(&sayings), ("Built", 0));
    }

    #[test]
    fn whoever_has_seen_enough_only_hears_the_end() {
        let mut sayings = Sayings::default();
        say(&mut sayings, "a", "Backup", Some(10.0), 0.0);
        say(&mut sayings, "b", "Building", Some(20.0), 0.0);
        sayings.put_away("b");
        assert_eq!(shown(&sayings), ("Backup", 0));
        say(&mut sayings, "b", "", Some(30.0), 1.0);
        assert_eq!(shown(&sayings), ("Backup", 0));
        say(&mut sayings, "b", "Built", None, 2.0);
        assert_eq!(shown(&sayings), ("Built", 0));
        sayings.put_away("b");
        sayings.put_away("a");
        sayings.put_away("nothing");
        assert_eq!(sayings.shown(), None);
    }

    #[test]
    fn a_new_notice_without_a_name_takes_the_place_of_the_last() {
        let mut sayings = Sayings::default();
        let link = Some("https://example.org".to_owned());
        let first = Saying {
            text: "one".into(),
            open: link.clone(),
            ..Saying::default()
        };
        sayings.hear(first.clone(), 0.0);
        sayings.see(true, 0.0);
        say(&mut sayings, "", "two", None, 4.0);
        assert_eq!(sayings.shown().unwrap().0.open, None, "it is another one");
        assert!(sayings.see(true, 4.0));
        assert_eq!(sayings.next_end(), Some(4.0 + READ));
        // About the same thing, a link stays where it was.
        let named = Saying {
            name: "a".into(),
            progress: Some(1.0),
            ..first
        };
        sayings.hear(named, 5.0);
        say(&mut sayings, "a", "", Some(2.0), 6.0);
        say(&mut sayings, "a", "three", None, 7.0);
        sayings.tick(10.0);
        assert_eq!(shown(&sayings), ("three", 0));
        assert_eq!(sayings.shown().unwrap().0.open, link);
    }

    #[test]
    fn nobody_can_fill_the_memory() {
        let mut sayings = Sayings::default();
        for number in 0..1000 {
            let progress = (number % 2 == 0).then_some(1.0);
            say(&mut sayings, &number.to_string(), "x", progress, 0.0);
        }
        assert_eq!(sayings.0.len(), MOST);
    }

    #[test]
    fn a_text_is_one_short_line() {
        assert_eq!(line("  a\n\tb\r\n\u{0}c\u{2028}d  "), "a b c d");
        assert_eq!(line("\u{202e}evil\u{2066}\u{200f} \u{feff}"), "evil");
        assert_eq!(line("\u{1b}[31m"), "[31m");
        assert_eq!(line(" \n\u{200b}"), "");
        // Those hold letters and pictures together.
        assert_eq!(
            line("👩\u{200d}🚀 می\u{200c}خواهم"),
            "👩\u{200d}🚀 می\u{200c}خواهم"
        );
        let long = line(&"é".repeat(1_000_000));
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert!(long.ends_with('…'));
        let long = line(&"é ".repeat(1_000_000));
        assert_eq!(long.chars().count(), LONGEST, "no space before the end");
        assert!(long.ends_with("é…"));
        let fits = "é".repeat(LONGEST);
        assert_eq!(line(&fits), fits);
    }

    #[test]
    fn links_say_where_they_really_lead() {
        assert_eq!(site("https://www.example.org/a?b#c"), Some("example.org"));
        assert_eq!(site("HTTP://example.org:80"), Some("example.org:80"));
        let trap = "https://example.org@evil.example\\@example.org/";
        assert_eq!(site(trap), Some("evil.example"));
        let long = format!("https://example.org/{}", "a".repeat(LONGEST_LINK));
        for wrong in [
            "example.org",
            "https://",
            "https:///a",
            "file:///etc/hosts",
            "javascript://example.org/%0aalert(1)",
            "https://example.org/a b",
            "https://example.org/\n",
            &long,
        ] {
            assert_eq!(site(wrong), None, "{wrong}");
        }
        let leads = |open: &str| {
            let open = Some(open.to_owned());
            Saying {
                open,
                ..Saying::default()
            }
            .leads_to()
        };
        assert_eq!(leads("https://a.org/b").as_deref(), Some("a.org"));
        assert_eq!(leads("/tmp/a\u{202e}b.txt").as_deref(), Some("ab.txt"));
        assert_eq!(leads("C:\\a\\b.txt").as_deref(), Some("b.txt"));
        assert_eq!(Saying::default().leads_to(), None);
    }
}
