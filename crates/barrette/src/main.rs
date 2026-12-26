//! Barrette: a panel below the notch, or where one would be.

// Otherwise, Windows would open a console for it.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
extern crate barrette_core;

mod app;
mod clips;
mod command;
mod disk;
mod drives;
mod feeds;
mod files;
mod former;
mod lock;
mod notes;
mod peeks;
mod translator;
mod updates;
mod web;
mod work;

use barrette_platform::{Folders, Line};
use command::Command;
use lock::Lock;
use std::{
    env,
    io::{ErrorKind, Write},
    process::ExitCode,
};

#[cfg(unix)]
#[global_allocator]
static ALLOCATOR: barrette_platform::Allocator = barrette_platform::Allocator;

fn main() -> ExitCode {
    let words = env::args_os().skip(1);
    let words: Vec<String> = words
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    // Whoever adds a word wants to read something.
    if !words.is_empty() {
        barrette_platform::use_terminal();
    }
    match run(&words) {
        Ok(text) => {
            if !text.is_empty() {
                // Nobody has to read it to the end.
                writeln!(std::io::stdout(), "{text}").ok();
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            report!("barrette: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Does what the program was started for, and returns what there is to say.
fn run(words: &[String]) -> Result<String, String> {
    let command = Command::read(words)?;
    match command {
        Command::Help => return Ok(command::HELP.into()),
        Command::Version => return Ok(concat!("Barrette ", env!("CARGO_PKG_VERSION")).into()),
        _ => {}
    }
    let folders = Folders::find();
    let here = env::current_dir().unwrap_or_default();
    let words = Command::from_here(words, &here)?;
    let ask = || barrette_platform::ask(&folders, &words).ok();
    // The one that runs already knows best. One that ends right now still writes.
    let lock = match ask() {
        Some(said) => Err(said),
        None if command.writes() => Lock::take(&folders.data, ask).map(Some),
        None => Ok(None),
    };
    // It is there until the very end.
    let _lock = match (lock, &command) {
        (Ok(lock), _) => lock,
        (Err(Ok(_)), Command::Start { trace: true }) => {
            return Err("it runs already, `barrette quit` ends it".into());
        }
        (Err(said), _) => return said,
    };
    match command {
        Command::Start { trace } => start(folders, trace),
        _ if former::has_left(&Folders::former(), &folders) => {
            Err("start `barrette` once, so that it takes over the settings of Oriel".into())
        }
        command => command.alone(&folders),
    }
}

/// Starts the program once more where it really is, if a link led here. macOS only knows
/// its bundle then, without which nobody can be asked for their calendar or the camera.
#[cfg(target_os = "macos")]
fn leave_link() {
    use std::{os::unix::process::CommandExt, process};
    let Ok(program) = barrette_platform::program() else {
        return;
    };
    if env::current_exe().is_ok_and(|here| here != program) {
        // This only comes back when it did not work.
        let words = env::args_os().skip(1);
        let error = process::Command::new(&program).args(words).exec();
        report!("barrette: cannot start {}: {error}", program.display());
    }
}

/// Runs until somebody ends it.
fn start(folders: Folders, trace: bool) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    leave_link();
    let line = match Line::open(&folders) {
        Ok(line) => Some(line),
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            return Err("it runs already, but does not answer".into());
        }
        Err(error) => {
            report!("barrette: commands cannot reach this one: {error}");
            None
        }
    };
    barrette_platform::former::end();
    let took_over = former::take_over(&Folders::former(), &folders);
    if took_over {
        barrette_platform::former::leave_login();
    }
    let mut app = app::App::new(folders);
    (app.trace, app.line, app.took_over) = (trace, line, took_over);
    barrette_platform::run(app).map(|()| String::new())
}
