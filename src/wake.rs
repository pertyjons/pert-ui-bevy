//! Timer thread waking a reactive event loop for `pert-ui` deadlines.

use crate::{PertUiBevyError, PertUiHost};
use bevy_ecs::resource::Resource;
use bevy_winit::{EventLoopProxyWrapper, WinitUserEvent};
use pert_ui::host::HostIntegration;
use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Wakes a reactive event loop when a [`PertUiHost`] has something to do.
///
/// [`crate::PertUiPlugin`] has one for its own host. An application that owns
/// another host needs this only with a reactive `bevy_winit::WinitSettings`, and
/// calls [`Self::schedule`] after it has ticked the host.
#[derive(Debug, Resource)]
pub struct PertUiWaker(DeadlineWaker);

impl PertUiWaker {
    /// Starts a thread that waits for deadlines, and lets other threads that
    /// change the interface wake the loop too.
    ///
    /// # Errors
    /// Returns [`PertUiBevyError::WakeThread`] if the thread cannot start.
    pub fn new(host: &PertUiHost, proxy: &EventLoopProxyWrapper) -> Result<Self, PertUiBevyError> {
        let proxy = (*proxy).clone();
        let wake = move || proxy.send_event(WinitUserEvent::WakeUp).is_ok();
        host.runtime().set_wake_delivery(wake.clone());
        Ok(Self(DeadlineWaker::new(wake)?))
    }

    /// Wakes the loop at the next deadline of `host`, instead of the last one
    /// that was asked for.
    pub fn schedule(&mut self, host: &PertUiHost) {
        self.0.schedule(host.next_wake(), Instant::now());
    }
}

/// Shortest delay used for work that is already due, so that work which stays
/// due (after an error, for example) cannot spin the event loop.
const OVERDUE_DELAY: Duration = Duration::from_millis(8);

/// Owns a thread that calls a wake function once the current deadline passes.
///
/// `WinitSettings` belongs to the application, and changing its update mode
/// forces a redraw, so deadlines are delivered from outside the event loop.
/// Dropping the waker stops and joins the thread.
#[derive(Debug)]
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
