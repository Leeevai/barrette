//! For threads that somebody else can end.

use std::{
    sync::{Condvar, Mutex, PoisonError},
    time::Duration,
};

/// Tells a thread that nobody needs it any more, also while it takes a break.
#[derive(Default)]
pub(crate) struct End {
    is_near: Mutex<bool>,
    told: Condvar,
}

impl End {
    pub fn tell(&self) {
        *self.is_near.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.told.notify_all();
    }

    pub fn is_near(&self) -> bool {
        *self.is_near.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for that long. Returns whether to go on after that.
    pub fn rest(&self, pause: Duration) -> bool {
        let is_near = self.is_near.lock().unwrap_or_else(PoisonError::into_inner);
        let rested = self
            .told
            .wait_timeout_while(is_near, pause, |is_near| !*is_near);
        !*rested.unwrap_or_else(PoisonError::into_inner).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Arc, thread, time::Instant};

    #[test]
    fn nobody_waits_for_the_end_of_a_break() {
        let end = Arc::new(End::default());
        assert!(end.rest(Duration::from_millis(1)));
        let other = end.clone();
        let start = Instant::now();
        let thread = thread::spawn(move || other.rest(Duration::from_secs(60)));
        end.tell();
        assert!(!thread.join().unwrap());
        assert!(start.elapsed() < Duration::from_secs(30));
        assert!(end.is_near() && !end.rest(Duration::from_secs(60)));
    }
}
