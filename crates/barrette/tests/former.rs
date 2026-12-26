//! Whoever had Oriel finds everything again in Barrette, which is the same program with
//! another name.
//!
//! This starts the program itself, which needs a screen. Only the Macs that run the tests
//! have one.
#![cfg(target_os = "macos")]

use std::{fs, path::Path, process::Command, thread::sleep, time::Duration};

/// Barrette in a home of its own.
fn barrette(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_barrette"));
    // The whole path of a socket has to be short.
    command.current_dir(home).env("HOME", ".");
    command
}

#[test]
fn the_first_start_takes_over_what_was_there() {
    let home = std::env::temp_dir().join(format!("barrette-former-{}", std::process::id()));
    let support = home.join("Library/Application Support");
    let (before, after) = (support.join("Oriel"), support.join("Barrette"));
    fs::create_dir_all(before.join("notes")).unwrap();
    fs::write(before.join("notes/a.md"), "a note").unwrap();
    let settings = r#"{"version": "0.3.1", "panel": {"width": 612}}"#;
    fs::write(before.join("settings.json"), settings).unwrap();
    let get = || {
        let mut get = barrette(&home);
        get.args(["get", "panel.width"]).output().unwrap()
    };
    let early = get();

    let mut program = barrette(&home).spawn().unwrap();
    let width = (0..80).find_map(|_| {
        sleep(Duration::from_millis(250));
        let said = get();
        let text = String::from_utf8_lossy(&said.stdout).trim().to_owned();
        said.status.success().then_some(text)
    });
    barrette(&home).arg("quit").output().unwrap();
    if width.is_none() {
        program.kill().ok();
    }
    program.wait().unwrap();
    let note = fs::read_to_string(after.join("notes/a.md"));
    let is_left = before.exists();
    fs::remove_dir_all(&home).ok();

    assert!(!early.status.success(), "only a start takes over");
    assert_eq!(width.as_deref(), Some("612"));
    assert_eq!(note.unwrap(), "a note");
    assert!(!is_left, "nothing stays in the old place");
}
