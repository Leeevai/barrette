//! What other programs say.

use super::*;
use crate::spoken::Part;
use barrette_core::sayings::Saying;

/// The middle of the row below the closed shape.
const ROW: (f32, f32) = (500.0, 44.0);

fn about(name: &str, text: &str, progress: Option<f32>) -> Saying {
    Saying {
        name: name.into(),
        text: text.into(),
        progress,
        open: None,
    }
}

impl Desk {
    fn say(&mut self, saying: Saying) {
        self.state.said = Some((saying, 0));
        self.shell.refresh(&self.state, self.now);
    }

    fn body(&self) -> Rect {
        self.shell.body(self.now)
    }
}

#[test]
fn it_stays_and_costs_nothing_until_there_is_no_more_to_say() {
    let mut desk = Desk::new(Settings::default());
    desk.wait(1.0);
    let closed = desk.body();
    desk.say(about("a", "Building", Some(40.0)));
    desk.wait(1.0);
    assert!(desk.shell.says() && desk.body().h > closed.h + 20.0);
    desk.now += 1000.0;
    assert_eq!(desk.shell.next_wake(), None);
    desk.say(about("a", "Building", Some(40.0)));
    assert_eq!(desk.shell.next_wake(), None, "that is nothing new");
    desk.state.said = None;
    desk.shell.refresh(&desk.state, desk.now);
    assert!(!desk.shell.says());
    desk.wait(3.0);
    assert_eq!((desk.body(), desk.shell.next_wake()), (closed, None));
}

#[test]
fn the_bar_glides_and_nothing_else_is_painted() {
    let mut desk = Desk::new(Settings::default());
    desk.say(about("a", "Building", Some(10.0)));
    desk.wait(1.0);
    let body = desk.body();
    let window = desk.shell.window(&desk.state, desk.now);
    // Where the bar ends that is filled, by how bright it is.
    let filled = |desk: &mut Desk| {
        let bright =
            |desk: &mut Desk, x: usize| desk.pixel(body.x + x as f32, body.y + 54.0) & 0xFF;
        let first = bright(desk, 20);
        (20..body.w as usize - 18)
            .take_while(|x| bright(desk, *x).abs_diff(first) < 40)
            .count()
    };
    let before = filled(&mut desk);
    desk.say(about("a", "Building", Some(90.0)));
    let (end, mut widths) = (desk.now + 1.0, vec![before]);
    while let Some(wake) = desk.shell.next_wake().filter(|wake| *wake <= end) {
        desk.now = desk.now.max(wake);
        for area in desk.paint() {
            let top = area.y0 as f32 + window.y;
            assert!(top >= body.y + 20.0, "{area:?} is above the row");
        }
        widths.push(filled(&mut desk));
    }
    assert!(widths.is_sorted(), "{widths:?}");
    let steps = widths.windows(2).map(|pair| pair[1] - pair[0]);
    let (first, last) = (widths[0], widths[widths.len() - 1]);
    assert!(last > first + 180, "{widths:?}");
    assert!(steps.max() < Some(40), "it does not jump: {widths:?}");
    // Something else that is as long only changes the row, too.
    desk.say(about("a", "Bundling", Some(90.0)));
    let areas = desk.paint();
    assert!(!areas.is_empty() && areas.iter().all(|area| area.y0 as f32 + window.y >= 20.0));
}

#[test]
fn other_notices_come_first_and_it_is_there_again_after_them() {
    let mut desk = Desk::new(Settings::default());
    desk.say(about("a", "Building", Some(40.0)));
    desk.wait(1.0);
    let body = desk.body();
    let copied = News::Copied("text".into());
    desk.shell.tell(&desk.state, copied.clone(), 1.5, desk.now);
    assert!(!desk.shell.says());
    // It goes on meanwhile, but nobody sees that.
    desk.say(about("a", "Building", Some(50.0)));
    assert_eq!(desk.shell.panel.news, Some(copied));
    for _ in 0..60 {
        desk.now += 0.05;
        desk.paint();
        assert_eq!(desk.body(), body, "the shape stays as it is");
    }
    assert!(desk.shell.says());
    desk.wait(1.0);
    assert_eq!(desk.shell.next_wake(), None);
}

#[test]
fn it_waits_while_the_panel_is_open() {
    let mut desk = Desk::new(Settings::default());
    desk.show(Page::Home);
    desk.wait(1.0);
    let body = desk.body();
    desk.say(about("", "Tests passed", None));
    desk.wait(1.0);
    assert!(!desk.shell.says());
    assert_eq!(desk.body(), body);
    desk.shell.close(&desk.state, desk.now);
    assert!(desk.shell.says(), "it comes as the panel goes");
}

#[test]
fn a_click_goes_where_it_leads_and_does_not_open_the_panel() {
    for (open, action) in [
        (None, None),
        (
            Some("https://example.org"),
            Some(Action::OpenLink("https://example.org".into())),
        ),
        (Some("/tmp/a"), Some(Action::Open("/tmp/a".into()))),
    ] {
        let mut desk = Desk::new(Settings::default());
        desk.say(Saying {
            open: open.map(Into::into),
            ..about("a", "Look", None)
        });
        desk.wait(1.0);
        // Pointing at it is not pointing at the closed shape.
        desk.point(ROW.0, ROW.1);
        desk.wait(3.0);
        assert!(desk.shell.says());
        assert_eq!(desk.shell.pointer(), Pointer::Hand);
        assert_eq!(desk.shell.take_actions(), []);
        desk.click(ROW.0, ROW.1);
        let mut expected: Vec<Action> = action.into_iter().collect();
        expected.push(Action::PutAway("a".into()));
        assert_eq!(desk.shell.take_actions(), expected);
        assert!(!desk.shell.is_open());
        // Above it is the shape that opens the panel.
        desk.point(500.0, 10.0);
        desk.wait(1.0);
        assert!(desk.shell.is_open());
    }
}

#[test]
fn a_click_is_never_meant_for_what_has_just_come() {
    let mut desk = Desk::new(Settings::default());
    desk.say(about("a", "Look", None));
    desk.wait(1.0);
    desk.point(ROW.0, ROW.1);
    let (button, held) = (Button::Primary, Modifiers::default());
    let clicks = 1;
    desk.send(Event::Pressed {
        button,
        clicks,
        held,
    });
    desk.say(about("b", "Something else", None));
    desk.send(Event::Released(button));
    assert_eq!(desk.shell.take_actions(), []);
}

#[test]
fn there_is_more_room_for_a_long_text() {
    let mut desk = Desk::new(Settings::default());
    let mut width = |text: &str, progress: Option<f32>| {
        desk.say(about("a", text, progress));
        desk.wait(1.0);
        desk.body().w
    };
    let (short, long) = (
        "Short",
        "A text that is quite a bit longer than most of them",
    );
    let usual = width(short, None);
    let wide = width(long, None);
    assert!(wide > usual + 30.0, "{wide}");
    let widest = width(&long.repeat(4), None);
    assert!(widest > wide && widest < 430.0, "{widest}");
    assert_eq!(width(short, None), usual);
    // What goes on does not flutter with every step.
    let wide = width(long, Some(1.0));
    assert!(wide > usual);
    assert_eq!(width(short, Some(2.0)), wide);
    assert_eq!(width(short, Some(100.0)), usual, "it is over");
    // It is never wider than the panel.
    desk.state.settings.panel.width = 280.0;
    desk.say(about("a", &long.repeat(4), None));
    desk.wait(1.0);
    assert_eq!(desk.body().w, usual);
}

#[test]
fn a_screen_reader_hears_it_once_and_can_press_it() {
    let mut desk = Desk::new(Settings::default());
    let news = |spoken: &Spoken| {
        let mut parts = spoken.parts.iter();
        let news = parts.find(|part| part.kind == Kind::News);
        news.map(|part| part.name.clone())
    };
    let button = |spoken: &Spoken| -> Part {
        let mut buttons = spoken.parts.iter().filter(|part| part.kind == Kind::Button);
        buttons.nth(1).expect("beside the closed shape").clone()
    };
    desk.say(about("a", "Building", Some(40.0)));
    desk.shell.read_said(5.0, desk.now);
    let heard = desk.hear().expect("something came");
    let said = news(&heard).expect("it is said");
    assert!(said.contains("Building") && said.contains("40%"), "{said}");
    desk.now += 1.0;
    desk.say(about("a", "Building", Some(41.0)));
    let heard = desk.hear().expect("it goes on");
    assert_eq!(news(&heard), Some(said), "that is not said again");
    assert_eq!(button(&heard).more, "41%", "but can be found");
    desk.now += 5.0;
    desk.say(about("a", "Building", Some(42.0)));
    let heard = desk.hear().expect("it goes on");
    assert_eq!(news(&heard), None);
    let part = button(&heard);
    assert_eq!((&*part.name, &*part.more), ("Building", "42%"));
    desk.wish(part.id, Wish::Press);
    let expected = [Action::PutAway("a".into())];
    assert_eq!(desk.shell.take_actions(), expected);
    assert!(!desk.shell.is_open());
}
