//! For threads that listen to somebody who may not be there yet, or go away for a while.

use std::time::{Duration, Instant};

const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(5 * 60);
/// What went on for that long was well. The breaks after it are short again.
const WELL: Duration = Duration::from_secs(60);
/// After a break this long it is worth a word that something does not work.
const SERIOUS: Duration = Duration::from_secs(16);

/// How long to wait before something is tried again. Every break is twice as long as the one
/// before, so that it works soon after a login and costs nothing where it never does.
pub(crate) struct Breaks {
    last: Option<(Duration, Instant)>,
}

impl Breaks {
    pub fn new() -> Self {
        Self { last: None }
    }

    /// Something ended or did not work, for this reason.
    pub fn next(&mut self, what: &str, why: &str) -> Duration {
        let pause = self.after(Instant::now());
        if pause == SERIOUS {
            report!("barrette: {what}: {why}");
        }
        pause
    }

    fn after(&mut self, now: Instant) -> Duration {
        let known = self
            .last
            .filter(|(pause, begun)| *begun + *pause + WELL > now);
        let pause = known.map_or(FIRST, |(pause, _)| (2 * pause).min(LONGEST));
        self.last = Some((pause, now));
        pause
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breaks_get_longer_until_something_goes_well() {
        let (mut breaks, mut now) = (Breaks::new(), Instant::now());
        let mut after = |went_on: u64| {
            now += Duration::from_secs(went_on);
            let pause = breaks.after(now);
            now += pause;
            pause.as_secs()
        };
        let pauses: Vec<u64> = (0..11).map(|_| after(1)).collect();
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        assert_eq!([after(59), after(61), after(0)], [300, 1, 2]);
    }
}
