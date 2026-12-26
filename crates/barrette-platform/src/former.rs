//! Taking the place of Oriel, which is what this program was called until version 0.3.1.

use crate::{
    Folders, line,
    paths::{FORMER, NAME},
};
use std::{
    thread::sleep,
    time::{Duration, Instant},
};

/// How long it may take to go.
const PATIENCE: Duration = Duration::from_secs(8);
/// For how long it may write what has changed after nobody can ask it for anything.
const WRITING: Duration = Duration::from_secs(1);

/// Whether an Oriel runs.
pub fn runs() -> bool {
    line::connect(FORMER, &Folders::former().runtime).is_ok()
}

/// Has the Oriel that runs end. Otherwise, there would be two panels, and it would write to
/// files that have another place by now.
pub fn end() {
    if line::say(FORMER, &Folders::former(), &["quit".into()]).is_err() {
        return;
    }
    let asked = Instant::now();
    while runs() && asked.elapsed() < PATIENCE {
        sleep(Duration::from_millis(50));
    }
    sleep(WRITING);
    if runs() {
        eprintln!("barrette: Oriel, as {NAME} was called before, still runs");
    }
}

/// Has the system no longer start Oriel with the session. A Mac forgets that by itself when
/// the application is gone.
pub fn leave_login() {
    #[cfg(target_os = "linux")]
    crate::linux::login::leave_former();
    #[cfg(windows)]
    crate::windows::login::leave_former();
}
