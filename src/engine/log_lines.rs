//! Log messages that are more than a line of text.
//!
//! A worker sends these through the same sink as its plain strings, and the
//! console decides how they look. Nothing here knows a glyph or a colour - the
//! states are mapped to theme tokens in `ui::log_console`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The states a step line can be in. Running is drawn as an empty circle and
/// is redrawn in place once the step settles into one of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Running,
    Done,
    Failed,
    Skipped,
    Stopped,
    Started,
}

/// One line of a run, carrying its state instead of a bracket tag.
///
/// Lines with the same `step_id` are the same line on screen: the first one
/// writes it, later ones only change its mark. An outcome line - FAILED: ...,
/// SKIPPED: ... - is coloured as a whole and never changes after it is written.
#[derive(Clone, Debug)]
pub struct StepLine {
    pub step_id: u64,
    pub text: String,
    pub state: StepState,
    pub outcome: bool,
}

#[derive(Clone, Debug)]
pub enum LogMsg {
    /// Appended verbatim (callers include their own newlines).
    Text(String),
    Step(StepLine),
    /// Wipes the console before whatever follows it. A message rather than a
    /// call, so it lands in order with the messages around it.
    Clear,
}

/// Where a worker writes its log. Any thread may call it.
pub type LogSink = Arc<dyn Fn(LogMsg) + Send + Sync>;

static STEP_IDS: AtomicU64 = AtomicU64::new(1);

fn next_step_id() -> u64 {
    STEP_IDS.fetch_add(1, Ordering::Relaxed)
}

/// Sends a plain text chunk.
pub fn put(log: &LogSink, text: impl Into<String>) {
    log(LogMsg::Text(text.into()));
}

/// A step that shows as running until it is dropped.
///
/// Dropping it settles it as `done` (or the state given to `with_done`) unless
/// it was settled already; a panic unwinding past it settles it as failed.
/// Code paths that return an error should call `finish(StepState::Failed)`.
pub struct Step {
    log: LogSink,
    text: String,
    done: StepState,
    step_id: u64,
    settled: bool,
}

impl Step {
    pub fn new(log: &LogSink, text: impl Into<String>) -> Self {
        Self::with_done(log, text, StepState::Done)
    }

    pub fn with_done(log: &LogSink, text: impl Into<String>, done: StepState) -> Self {
        let step = Step {
            log: log.clone(),
            text: text.into(),
            done,
            step_id: next_step_id(),
            settled: false,
        };
        (step.log)(LogMsg::Step(StepLine {
            step_id: step.step_id,
            text: step.text.clone(),
            state: StepState::Running,
            outcome: false,
        }));
        step
    }

    pub fn finish(&mut self, state: StepState) {
        self.settled = true;
        (self.log)(LogMsg::Step(StepLine {
            step_id: self.step_id,
            text: self.text.clone(),
            state,
            outcome: false,
        }));
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        if !self.settled {
            let state = if std::thread::panicking() {
                StepState::Failed
            } else {
                self.done
            };
            self.finish(state);
        }
    }
}

/// Writes a settled, fully coloured line - the verdict under a run of steps.
pub fn put_outcome(log: &LogSink, state: StepState, text: impl Into<String>) {
    log(LogMsg::Step(StepLine {
        step_id: next_step_id(),
        text: text.into(),
        state,
        outcome: true,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn step_settles_on_drop_and_finish_is_final() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let log: LogSink = Arc::new(move |m| {
            if let LogMsg::Step(l) = m {
                s2.lock().unwrap().push(l.state)
            }
        });
        {
            let _a = Step::new(&log, "a");
        }
        {
            let mut b = Step::new(&log, "b");
            b.finish(StepState::Skipped);
        }
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                StepState::Running,
                StepState::Done,
                StepState::Running,
                StepState::Skipped
            ]
        );
    }
}
