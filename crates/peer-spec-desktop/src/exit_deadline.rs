//! The bound on ending the process once the application asked to exit.
//!
//! After `ExitRequested` the web engine closes every browser, the event loop ends once CEF reports
//! each one closed, CEF shuts down and the managed state drops; together that takes well under a
//! second. Nothing in that sequence has a bound of its own: a browser CEF never reports closed keeps
//! the process running without a window. End-to-end runs showed exactly that state: the core had
//! released the data directory and the window state was saved, yet the process was still running
//! 20 s later. The run loop arms the deadline only when the process holds no data directory (the
//! quit flow's release closed it, or the launch was refused), so no required shutdown step is cut
//! short; the process then ends itself when [`EXIT_DEADLINE`] passes and logs which part had not
//! finished.
//!
//! Dependency direction: used by the host's run loop (`lib.rs`); uses the host log only.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long the exit may take after `ExitRequested`; the measured teardown takes under a second.
pub(crate) const EXIT_DEADLINE: Duration = Duration::from_secs(5);

/// The exit of this process once it was requested. The run loop arms it at `ExitRequested` and
/// marks the event loop's end at `Exit`, so a missed deadline names the part that did not finish.
#[derive(Default)]
pub(crate) struct ExitDeadline {
    armed: AtomicBool,
    event_loop_ended: Arc<AtomicBool>,
}

impl ExitDeadline {
    /// Starts the deadline once; later exit requests (the runtime may report one per exit path)
    /// keep the first. Ends the process with exit code 0 when it passes.
    pub(crate) fn arm(&self) {
        self.arm_with(EXIT_DEADLINE, |message| {
            crate::log::warning("desktop.exit", message);
            std::process::exit(0);
        });
    }

    /// The event loop ended (`RunEvent::Exit`): every browser closed.
    pub(crate) fn event_loop_ended(&self) {
        self.event_loop_ended.store(true, Ordering::SeqCst);
    }

    fn arm_with(&self, deadline: Duration, end: impl FnOnce(&str) + Send + 'static) {
        if self.armed.swap(true, Ordering::SeqCst) {
            return;
        }
        let event_loop_ended = Arc::clone(&self.event_loop_ended);
        std::thread::spawn(move || {
            std::thread::sleep(deadline);
            end(if event_loop_ended.load(Ordering::SeqCst) {
                "the application had not finished exiting after its windows closed; ending the process."
            } else {
                "the web engine had not closed its browsers; ending the process."
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// A missed deadline ends the process once and names whether the browsers had closed.
    #[test]
    fn a_missed_deadline_ends_once_and_names_the_unfinished_part() {
        let deadline = ExitDeadline::default();
        let (sender, ended) = mpsc::channel();
        let again = sender.clone();
        deadline.arm_with(Duration::from_millis(10), move |message| {
            sender.send(message.to_owned()).expect("the test listens");
        });
        deadline.arm_with(Duration::from_millis(10), move |message| {
            again.send(message.to_owned()).expect("the test listens");
        });
        let message = ended
            .recv_timeout(Duration::from_secs(5))
            .expect("the deadline passes");
        assert!(message.contains("web engine"), "{message}");
        assert!(
            ended.recv_timeout(Duration::from_millis(100)).is_err(),
            "a second exit request does not end the process again"
        );

        let deadline = ExitDeadline::default();
        let (sender, ended) = mpsc::channel();
        deadline.event_loop_ended();
        deadline.arm_with(Duration::from_millis(10), move |message| {
            sender.send(message.to_owned()).expect("the test listens");
        });
        let message = ended
            .recv_timeout(Duration::from_secs(5))
            .expect("the deadline passes");
        assert!(message.contains("after its windows closed"), "{message}");
    }
}
