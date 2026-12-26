//! Settings that suit the desktop that runs.

use serde_json::{Value, json};

/// The changes for a desktop, as `XDG_CURRENT_DESKTOP` names it.
pub(super) fn settings(desktop: &str) -> Vec<(&'static str, Value)> {
    let is_gnome = |name: &str| name.eq_ignore_ascii_case("gnome");
    if desktop.split(':').any(is_gnome) {
        // Its clock is in the middle of the top bar, behind the closed shape.
        vec![("panel.closed_left", json!(["time"]))]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use barrette_core::settings::{Glance, Settings};

    #[test]
    fn the_time_stays_in_sight_on_gnome() {
        for (desktop, left) in [("ubuntu:GNOME", vec![Glance::Time]), ("KDE", vec![])] {
            let mut to = Settings::default();
            for (key, value) in settings(desktop) {
                assert!(to.set(key, &value), "{key}");
            }
            assert_eq!(to.panel.closed_left, left, "on {desktop}");
        }
    }
}
