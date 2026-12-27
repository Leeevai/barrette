//! What programs say with `barrette say`.

use super::*;
use barrette_core::sayings::READ;

/// What `barrette say` sends with these words behind it.
fn say(app: &mut App, host: &mut Recorder, words: &[&str]) {
    let (answer, arrives) = Answer::new();
    let words = ["say"].iter().chain(words).map(|word| word.to_string());
    let words = words.collect();
    app.message(host, Message::Words { words, answer });
    assert_eq!(arrives.try_recv(), Ok(Ok(String::new())));
}

/// Lets time pass, and wakes it only when it wants to be. Returns how often that was.
fn pass(app: &mut App, host: &mut Recorder, seconds: f64) -> usize {
    let (end, mut wakes) = (host.time + seconds, 0);
    while let Some(wake) = host.wake.filter(|wake| *wake <= end) {
        host.time = host.time.max(wake);
        app.wake(host);
        wakes += 1;
        assert!(wakes < 10_000, "it never comes to rest");
    }
    host.time = end;
    wakes
}

/// The text below the closed shape, if there is one.
fn shown(app: &App) -> &str {
    let said = app.state.said.as_ref().filter(|_| app.shell.says());
    said.map_or("", |(saying, _)| &saying.text)
}

/// A program that is somewhere.
fn step(app: &mut App, host: &mut Recorder, name: &str, percent: f64) {
    let percent = percent.to_string();
    say(
        app,
        host,
        &["--name", name, "--progress", &percent, "Building"],
    );
}

#[test]
fn a_notice_goes_by_itself() {
    let (mut app, mut host, folder) = start("say");
    pass(&mut app, &mut host, 1.0);
    let closed = app.shell.body(host.time);
    say(&mut app, &mut host, &["Tests", "passed"]);
    pass(&mut app, &mut host, READ - 0.1);
    assert_eq!(shown(&app), "Tests passed");
    assert!(app.shell.body(host.time).h > closed.h + 20.0);
    pass(&mut app, &mut host, 3.0);
    assert_eq!(shown(&app), "");
    assert_eq!(app.shell.body(host.time), closed);
    let left = [app.shell.next_wake(), app.sayings.next_end()];
    assert_eq!(left, [None, None], "nothing goes on for it");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn progress_stays_until_the_program_ends_or_dies() {
    let (mut app, mut host, folder) = start("say-progress");
    step(&mut app, &mut host, "a", 40.0);
    pass(&mut app, &mut host, 2.0);
    let wakes = pass(&mut app, &mut host, 590.0);
    assert_eq!(shown(&app), "Building");
    assert!(wakes < 5, "it only stands there: {wakes}");
    step(&mut app, &mut host, "a", 41.0);
    pass(&mut app, &mut host, 590.0);
    assert_eq!(shown(&app), "Building", "it was only slow");
    pass(&mut app, &mut host, 20.0);
    assert_eq!(shown(&app), "", "it has died");
    // One that is all right says when it is done.
    step(&mut app, &mut host, "a", 40.0);
    pass(&mut app, &mut host, 60.0);
    step(&mut app, &mut host, "a", 100.0);
    pass(&mut app, &mut host, READ - 0.1);
    assert_eq!(shown(&app), "Building");
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "");
    // One that has nothing to say in the end takes it away at once.
    step(&mut app, &mut host, "a", 40.0);
    pass(&mut app, &mut host, 60.0);
    say(&mut app, &mut host, &["--name", "a"]);
    pass(&mut app, &mut host, 0.2);
    assert_eq!(shown(&app), "");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn whoever_says_something_all_the_time_costs_no_more() {
    let cost = |every: f64| {
        let (mut app, mut host, folder) = start("say-often");
        // Every frame is there for something new then, and none for a movement.
        app.state.settings.appearance.motion = Motion::Off;
        step(&mut app, &mut host, "a", 0.0);
        pass(&mut app, &mut host, 1.0);
        let (before, steps) = (host.frames, (1.0 / every).round());
        for number in 1..=steps as u32 {
            step(&mut app, &mut host, "a", 90.0 * f64::from(number) / steps);
            pass(&mut app, &mut host, every);
        }
        let frames = host.frames - before;
        pass(&mut app, &mut host, 1.0);
        let percent = app.state.said.as_ref().and_then(|said| said.0.progress);
        assert_eq!(percent, Some(90.0), "the last one is not lost");
        fs::remove_dir_all(folder).ok();
        frames
    };
    let (seldom, often) = (cost(0.125), cost(0.001));
    assert!((7..=9).contains(&seldom), "{seldom}");
    assert!((9..=12).contains(&often), "{often}");
}

#[test]
fn it_waits_until_somebody_can_see_it() {
    let system = Message::System;
    let ways = [
        (
            "full screen",
            system(SystemEvent::FullScreen(true)),
            system(SystemEvent::FullScreen(false)),
        ),
        (
            "locked",
            system(SystemEvent::Resting),
            system(SystemEvent::Active),
        ),
        (
            "hidden",
            Message::Asked(Request::Hide),
            Message::Asked(Request::Hide),
        ),
        (
            "open",
            Message::Asked(Request::Toggle),
            Message::Asked(Request::Toggle),
        ),
    ];
    for (name, comes, goes) in ways {
        let (mut app, mut host, folder) = start("say-later");
        pass(&mut app, &mut host, 1.0);
        app.message(&mut host, comes);
        pass(&mut app, &mut host, 2.0);
        say(&mut app, &mut host, &["Tests passed"]);
        let mut wakes = 0;
        for percent in 0..50_u32 {
            step(&mut app, &mut host, "a", percent.into());
            wakes += pass(&mut app, &mut host, 1.0);
        }
        assert_eq!(shown(&app), "", "{name}");
        assert!(wakes < 5 || name == "open", "{name}: {wakes}");
        app.message(&mut host, goes);
        pass(&mut app, &mut host, READ - 0.5);
        assert_eq!(shown(&app), "Tests passed", "{name}: it has all its time");
        pass(&mut app, &mut host, 1.5);
        assert_eq!(shown(&app), "Building", "{name}");
        fs::remove_dir_all(folder).ok();
    }
}

#[test]
fn it_is_not_in_front_of_what_fills_the_screen() {
    let (mut app, mut host, folder) = start("say-covered");
    pass(&mut app, &mut host, 1.0);
    app.message(&mut host, Message::System(SystemEvent::FullScreen(true)));
    app.message(&mut host, Message::Asked(Request::Toggle));
    pass(&mut app, &mut host, 1.0);
    say(&mut app, &mut host, &["Tests passed"]);
    app.message(&mut host, Message::Asked(Request::Toggle));
    for _ in 0..40 {
        pass(&mut app, &mut host, 0.05);
        assert_eq!(shown(&app), "", "the panel only closes");
    }
    app.message(&mut host, Message::System(SystemEvent::FullScreen(false)));
    pass(&mut app, &mut host, READ - 0.5);
    assert_eq!(shown(&app), "Tests passed", "it has all its time");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn a_notice_goes_on_where_it_was_interrupted() {
    let (mut app, mut host, folder) = start("say-interrupted");
    say(&mut app, &mut host, &["Tests passed"]);
    pass(&mut app, &mut host, 1.0);
    app.message(&mut host, Message::System(SystemEvent::Resting));
    pass(&mut app, &mut host, 1000.0);
    app.message(&mut host, Message::System(SystemEvent::Active));
    pass(&mut app, &mut host, READ - 1.5);
    assert_eq!(shown(&app), "Tests passed");
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn other_notices_do_not_take_time_away_from_it() {
    let (mut app, mut host, folder) = start("say-battery");
    step(&mut app, &mut host, "a", 40.0);
    pass(&mut app, &mut host, 1.0);
    drain(&mut app, &mut host, 21.0);
    drain(&mut app, &mut host, 20.0);
    assert!(app.shell.insists(host.time));
    say(&mut app, &mut host, &["--name", "a", "Built"]);
    pass(&mut app, &mut host, LOW_BATTERY_SECONDS - 0.5);
    assert!(app.shell.insists(host.time) && shown(&app).is_empty());
    pass(&mut app, &mut host, READ);
    assert_eq!(shown(&app), "Built");
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn a_click_opens_it_and_nothing_else_does() {
    let (mut app, mut host, folder) = start("say-open");
    let mut open = |link: &str| {
        let opened = |host: &Recorder| {
            let mut asked = host.asked.iter();
            asked.any(|asked| asked.starts_with("open ") && asked.ends_with(link))
        };
        say(&mut app, &mut host, &["Look", "--open", link]);
        pass(&mut app, &mut host, 1.0);
        assert!(!opened(&host));
        let body = app.shell.body(host.time);
        let row = Point::new(body.center().x, body.bottom() - 14.0);
        let button = Button::Primary;
        let (clicks, held) = (1, Modifiers::default());
        for event in [
            Event::Moved(row),
            Event::Pressed {
                button,
                clicks,
                held,
            },
            Event::Released(button),
        ] {
            app.event(&mut host, event);
        }
        assert!(opened(&host));
        assert_eq!(shown(&app), "", "it was read");
        assert!(!app.shell.is_open());
        app.event(&mut host, Event::Left);
        pass(&mut app, &mut host, 1.0);
    };
    open("https://example.org/a");
    open("/tmp/a b.txt");
    let opened = host.asked.iter().filter(|asked| asked.starts_with("open "));
    let expected = ["open link https://example.org/a", "open /tmp/a b.txt"];
    assert!(opened.eq(expected), "{:?}", host.asked);
    fs::remove_dir_all(folder).ok();
}

#[test]
fn nobody_has_to_listen_to_programs() {
    let (mut app, mut host, folder) = start("say-nothing");
    step(&mut app, &mut host, "a", 40.0);
    pass(&mut app, &mut host, 1.0);
    let set = |on: bool| Action::Set("panel.announce_messages", on.into());
    app.perform(&mut host, set(false));
    app.flush(&mut host);
    assert_eq!(shown(&app), "", "it goes at once");
    say(&mut app, &mut host, &["Tests passed"]);
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "");
    app.perform(&mut host, set(true));
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "", "that was not for anybody");
    say(&mut app, &mut host, &["Tests passed"]);
    pass(&mut app, &mut host, 1.0);
    assert_eq!(shown(&app), "Tests passed");
    fs::remove_dir_all(folder).ok();
}

#[test]
fn a_screen_reader_hears_the_beginning_and_the_end() {
    let (mut app, mut host, folder) = start("say-reader");
    host.listens = true;
    app.message(&mut host, Message::Listening);
    let mut heard: Vec<String> = Vec::new();
    let mut hear = |app: &mut App, host: &mut Recorder, seconds: u32| {
        for _ in 0..seconds * 5 {
            pass(app, host, 0.2);
            let mut lines = host.told.1.lines().map(str::trim_start);
            let news = lines.find(|line| line.starts_with("News"));
            if let Some(news) = news.filter(|news| heard.last().is_none_or(|last| last != news)) {
                heard.push(news.to_owned());
            }
        }
        heard.clone()
    };
    for percent in 0..100_u32 {
        step(&mut app, &mut host, "a", percent.into());
        hear(&mut app, &mut host, 1);
    }
    say(&mut app, &mut host, &["--name", "a", "Built"]);
    let heard = hear(&mut app, &mut host, 10);
    assert_eq!(heard.len(), 2, "{heard:?}");
    assert!(heard[0].contains("Building") && heard[1].contains("Built"));
    let last = &host.told.1;
    assert!(!last.contains("News"), "it is over: {last}");
    fs::remove_dir_all(folder).ok();
}
