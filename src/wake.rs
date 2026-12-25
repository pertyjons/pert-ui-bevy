//! Timer thread waking a reactive event loop for `pert-ui` deadlines.

use bevy_ecs::resource::Resource;
use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Shortest delay used for work that is already due, so that work which stays
/// due (after an error, for example) cannot spin the event loop.
const OVERDUE_DELAY: Duration = Duration::from_millis(8);

/// Owns a thread that calls a wake function once the current deadline passes.
///
/// `WinitSettings` belongs to the application, and changing its update mode
/// forces a redraw, so deadlines are delivered from outside the event loop.
/// Dropping the waker stops and joins the thread.
#[derive(Debug, Resource)]
pub(crate) struct DeadlineWaker {
    deadlines: Option<mpsc::Sender<Option<Instant>>>,
    thread: Option<JoinHandle<()>>,
    scheduled: Option<Instant>,
}

impl DeadlineWaker {
    /// Starts the thread. It ends early if `wake` returns `false`, which means
    /// that the event loop is gone.
    pub(crate) fn new(wake: impl Fn() -> bool + Send + 'static) -> io::Result<Self> {
        let (deadlines, receiver) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("pert-ui-wake".into())
            .spawn(move || run(&receiver, wake))?;
        Ok(Self {
            deadlines: Some(deadlines),
            thread: Some(thread),
            scheduled: None,
        })
    }

    /// Replaces the pending deadline; `None` cancels it.
    pub(crate) fn schedule(&mut self, deadline: Option<Instant>, now: Instant) {
        // A deadline that has passed was delivered already, so it needs a new
        // wake even if it is unchanged.
        let overdue = deadline.is_some_and(|at| at <= now);
        if deadline == self.scheduled && !overdue {
            return;
        }
        self.scheduled = deadline;
        let wake_at = if overdue {
            Some(now + OVERDUE_DELAY)
        } else {
            deadline
        };
        if let Some(deadlines) = &self.deadlines
            && deadlines.send(wake_at).is_err()
        {
            // The thread only ends early once the event loop has closed.
            self.deadlines = None;
        }
    }
}

impl Drop for DeadlineWaker {
    fn drop(&mut self) {
        self.deadlines = None;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            bevy_log::error!("pert-ui-bevy: the wake thread panicked");
        }
    }
}

fn run(deadlines: &mpsc::Receiver<Option<Instant>>, wake: impl Fn() -> bool) {
    let mut pending: Option<Instant> = None;
    loop {
        let next = match pending {
            None => deadlines.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => deadlines.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match next {
            Ok(deadline) => pending = deadline,
            Err(RecvTimeoutError::Timeout) => {
                pending = None;
                if !wake() {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
