//! One-worker FIFO queue for catalogue installs and updates.
//!
//! The window handler used to spawn a thread per IPC message, so two quick
//! clicks ran two installs at once: both wrote `mods.json` and temp files
//! without a lock. Heavy jobs now go through one worker in order, while fast
//! commands keep their own threads. Progress reaches the page as job events.

use crate::ui_api::{self, Stage};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Event sent to the page for one job. `state` is the tag the interface reads.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum JobEvent {
    Queued {
        job: u64,
        mod_id: i64,
    },
    Downloading {
        job: u64,
        mod_id: i64,
        received: u64,
        total: u64,
    },
    Importing {
        job: u64,
        mod_id: i64,
    },
    Preparing {
        job: u64,
        mod_id: i64,
    },
    Done {
        job: u64,
        mod_id: i64,
        reply: Value,
    },
    Failed {
        job: u64,
        mod_id: i64,
        error: String,
    },
    Cancelled {
        job: u64,
        mod_id: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobKind {
    Install {
        file_id: Option<i64>,
        key: Option<String>,
    },
    Update {
        file_id: Option<i64>,
    },
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: u64,
    pub mod_id: i64,
    pub kind: JobKind,
}

struct State {
    next: u64,
    pending: VecDeque<Job>,
    running: Option<(u64, Arc<AtomicBool>)>,
    stopped: bool,
}

struct Inner {
    state: Mutex<State>,
    wake: Condvar,
    emit: Arc<dyn Fn(JobEvent) + Send + Sync>,
}

#[derive(Clone)]
pub struct Queue {
    inner: Arc<Inner>,
}

fn stage_event(job: u64, mod_id: i64, stage: Stage) -> JobEvent {
    match stage {
        Stage::Downloading {
            received,
            total,
        } => JobEvent::Downloading {
            job,
            mod_id,
            received,
            total,
        },
        Stage::Importing => JobEvent::Importing { job, mod_id },
        Stage::Preparing => JobEvent::Preparing { job, mod_id },
    }
}

/// Queue that runs real installs and updates against `manager`.
pub fn start(manager: PathBuf, emit: impl Fn(JobEvent) + Send + Sync + 'static) -> Queue {
    Queue::start(manager, emit)
}

/// Queue with an injected runner, so ordering and cancellation are testable
/// without the network or a real library.
pub fn start_with(
    runner: impl Fn(&Job, &AtomicBool, &mut dyn FnMut(Stage)) -> Result<Value, String>
        + Send
        + Sync
        + 'static,
    emit: impl Fn(JobEvent) + Send + Sync + 'static,
) -> Queue {
    let inner = Arc::new(Inner {
        state: Mutex::new(State {
            next: 1,
            pending: VecDeque::new(),
            running: None,
            stopped: false,
        }),
        wake: Condvar::new(),
        emit: Arc::new(emit),
    });
    let worker = Arc::clone(&inner);
    std::thread::spawn(move || worker_loop(&worker, &runner));
    Queue { inner }
}

fn worker_loop<R>(inner: &Arc<Inner>, runner: &R)
where
    R: Fn(&Job, &AtomicBool, &mut dyn FnMut(Stage)) -> Result<Value, String> + Send + Sync,
{
    loop {
        let (job, cancel) = {
            let mut state = inner.state.lock().expect("jobs state");
            loop {
                if state.stopped {
                    return;
                }
                if let Some(job) = state.pending.pop_front() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    state.running = Some((job.id, Arc::clone(&cancel)));
                    break (job, cancel);
                }
                state = inner.wake.wait(state).expect("jobs wait");
            }
        };
        let job_id = job.id;
        let mod_id = job.mod_id;
        let mut last_emitted = 0u64;
        let mut on_stage = |stage: Stage| {
            if let Stage::Downloading {
                received, total, ..
            } = stage
            {
                // 256 KiB steps keep IPC traffic low without hiding a slow download.
                if received.saturating_sub(last_emitted) < 256 * 1024 && received < total {
                    return;
                }
                last_emitted = received;
            }
            (inner.emit)(stage_event(job_id, mod_id, stage));
        };

        let result = runner(&job, &cancel, &mut on_stage);
        {
            let mut state = inner.state.lock().expect("jobs state");
            state.running = None;
        }
        let event = match result {
            Ok(reply) => JobEvent::Done {
                job: job_id,
                mod_id,
                reply,
            },
            Err(_) if cancel.load(Ordering::Relaxed) => JobEvent::Cancelled {
                job: job_id,
                mod_id,
            },
            Err(error) => JobEvent::Failed {
                job: job_id,
                mod_id,
                error,
            },
        };
        (inner.emit)(event);
        inner.wake.notify_all();
    }
}

impl Queue {
    /// Queue that runs real installs and updates against `manager`.
    pub fn start(manager: PathBuf, emit: impl Fn(JobEvent) + Send + Sync + 'static) -> Queue {
        start_with(
            move |job, cancel, on_stage| match &job.kind {
                JobKind::Install { file_id, key } => {
                    let report = ui_api::install_with(
                        &manager,
                        job.mod_id,
                        *file_id,
                        key.as_deref(),
                        on_stage,
                        cancel,
                    )
                    .map_err(|error| error.to_string())?;
                    serde_json::to_value(report).map_err(|error| error.to_string())
                }
                JobKind::Update { file_id } => {
                    let report = ui_api::update_from_submission_with(
                        &manager,
                        job.mod_id,
                        *file_id,
                        on_stage,
                        cancel,
                    )
                    .map_err(|error| error.to_string())?;
                    serde_json::to_value(report).map_err(|error| error.to_string())
                }
            },
            emit,
        )
    }

    /// Add a job to the back of the queue and return its id.
    pub fn enqueue(&self, mod_id: i64, kind: JobKind) -> u64 {
        let mut state = self.inner.state.lock().expect("jobs state");
        let id = state.next;
        state.next += 1;
        state.pending.push_back(Job { id, mod_id, kind });
        (self.inner.emit)(JobEvent::Queued { job: id, mod_id });
        self.inner.wake.notify_all();
        id
    }

    /// Cancel a pending job (removed, emits `Cancelled`) or the running one
    /// (its flag is set). Returns whether the job was still known.
    pub fn cancel(&self, job: u64) -> bool {
        let mut state = self.inner.state.lock().expect("jobs state");
        if let Some(index) = state.pending.iter().position(|item| item.id == job) {
            if let Some(removed) = state.pending.remove(index) {
                (self.inner.emit)(JobEvent::Cancelled {
                    job: removed.id,
                    mod_id: removed.mod_id,
                });
            }
            return true;
        }
        if let Some((running, flag)) = &state.running {
            if *running == job {
                flag.store(true, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    /// Pending jobs plus the one in progress.
    pub fn waiting(&self) -> usize {
        let state = self.inner.state.lock().expect("jobs state");
        state.pending.len() + usize::from(state.running.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};
    use std::time::{Duration, Instant};

    fn collect_until<F>(receiver: &Receiver<JobEvent>, done: F) -> Vec<JobEvent>
    where
        F: Fn(&[JobEvent]) -> bool,
    {
        let mut events = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(&events) {
            let left = deadline.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(left) {
                Ok(event) => events.push(event),
                Err(error) => panic!("no job event before deadline: {error}; got {events:?}"),
            }
        }
        events
    }

    fn wait_flag(flag: &AtomicBool, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !flag.load(Ordering::Relaxed) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn runs_three_jobs_in_fifo_order_with_progress() {
        let (sender, receiver) = mpsc::channel();
        let order = Arc::new(Mutex::new(Vec::new()));
        let runner = {
            let order = Arc::clone(&order);
            move |job: &Job, _cancel: &AtomicBool, on_stage: &mut dyn FnMut(Stage)| {
                order.lock().expect("order").push(job.id);
                on_stage(Stage::Downloading {
                    received: 2048,
                    total: 2048,
                });
                on_stage(Stage::Importing);
                on_stage(Stage::Preparing);
                Ok(serde_json::json!({"id": job.mod_id}))
            }
        };
        let queue = start_with(runner, move |event| {
            let _ = sender.send(event);
        });

        let first = queue.enqueue(11, JobKind::Install { file_id: None, key: None });
        let second = queue.enqueue(12, JobKind::Update { file_id: Some(7) });
        let third = queue.enqueue(13, JobKind::Install { file_id: Some(9), key: None });

        let events = collect_until(&receiver, |seen| {
            seen.iter().filter(|event| matches!(event, JobEvent::Done { .. })).count() == 3
        });
        assert_eq!(*order.lock().expect("order"), vec![first, second, third]);
        assert_eq!(queue.waiting(), 0);

        for job in [first, second, third] {
            let states: Vec<&str> = events
                .iter()
                .filter(|event| {
                    let event_job = match event {
                        JobEvent::Queued { job, .. }
                        | JobEvent::Downloading { job, .. }
                        | JobEvent::Importing { job, .. }
                        | JobEvent::Preparing { job, .. }
                        | JobEvent::Done { job, .. }
                        | JobEvent::Failed { job, .. }
                        | JobEvent::Cancelled { job, .. } => *job,
                    };
                    event_job == job
                })
                .map(|event| match event {
                    JobEvent::Queued { .. } => "queued",
                    JobEvent::Downloading { .. } => "downloading",
                    JobEvent::Importing { .. } => "importing",
                    JobEvent::Preparing { .. } => "preparing",
                    JobEvent::Done { .. } => "done",
                    JobEvent::Failed { .. } => "failed",
                    JobEvent::Cancelled { .. } => "cancelled",
                })
                .collect();
            assert_eq!(
                states,
                vec![
                    "queued",
                    "downloading",
                    "importing",
                    "preparing",
                    "done"
                ],
                "job {job} events"
            );
        }
    }

    #[test]
    fn a_failed_job_does_not_block_the_next() {
        let (sender, receiver) = mpsc::channel();
        let runner = |job: &Job, _cancel: &AtomicBool, _on_stage: &mut dyn FnMut(Stage)| {
            if job.mod_id == 1 {
                Err("metadata refused".to_string())
            } else {
                Ok(serde_json::json!({"ok": job.mod_id}))
            }
        };
        let queue = start_with(runner, move |event| {
            let _ = sender.send(event);
        });

        let failing = queue.enqueue(1, JobKind::Install { file_id: None, key: None });
        let next = queue.enqueue(2, JobKind::Install { file_id: None, key: None });

        let events = collect_until(&receiver, |seen| {
            seen.iter().any(|event| matches!(event, JobEvent::Done { .. }))
        });
        assert!(events.iter().any(|event| matches!(
            event,
            JobEvent::Failed { job, error, .. }
                if *job == failing && error.contains("metadata refused")
        )));
        assert!(events.iter().any(|event| matches!(
            event,
            JobEvent::Done { job, .. } if *job == next
        )));
    }

    #[test]
    fn cancelling_a_pending_job_removes_it_before_the_runner_sees_it() {
        let (sender, receiver) = mpsc::channel();
        let started = Arc::new(AtomicBool::new(false));
        let release = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let runner = {
            let started = Arc::clone(&started);
            let release = Arc::clone(&release);
            let seen = Arc::clone(&seen);
            move |job: &Job, _cancel: &AtomicBool, _on_stage: &mut dyn FnMut(Stage)| {
                seen.lock().expect("seen").push(job.id);
                if job.id == 1 {
                    started.store(true, Ordering::Relaxed);
                    while !release.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                Ok(serde_json::json!({"id": job.mod_id}))
            }
        };
        let queue = start_with(runner, move |event| {
            let _ = sender.send(event);
        });

        let first = queue.enqueue(1, JobKind::Install { file_id: None, key: None });
        wait_flag(&started, "first job to start");
        let pending = queue.enqueue(2, JobKind::Update { file_id: None });
        assert_eq!(queue.waiting(), 2);
        assert!(queue.cancel(pending));
        assert!(!queue.cancel(pending));

        let events = collect_until(&receiver, |seen| {
            seen.iter().any(|event| matches!(event, JobEvent::Cancelled { .. }))
        });
        assert!(events.iter().any(|event| matches!(
            event,
            JobEvent::Cancelled { job, .. } if *job == pending
        )));

        release.store(true, Ordering::Relaxed);
        collect_until(&receiver, |seen| {
            seen.iter()
                .any(|event| matches!(event, JobEvent::Done { job, .. } if *job == first))
        });
        assert_eq!(*seen.lock().expect("seen"), vec![first]);
    }

    #[test]
    fn cancelling_the_running_job_reports_cancelled_not_failed() {
        let (sender, receiver) = mpsc::channel();
        let started = Arc::new(AtomicBool::new(false));
        let runner = {
            let started = Arc::clone(&started);
            move |_job: &Job, cancel: &AtomicBool, _on_stage: &mut dyn FnMut(Stage)| {
                started.store(true, Ordering::Relaxed);
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err("cancelled".to_string())
            }
        };
        let queue = start_with(runner, move |event| {
            let _ = sender.send(event);
        });

        let job = queue.enqueue(7, JobKind::Update { file_id: None });
        wait_flag(&started, "job to start");
        assert!(queue.cancel(job));

        let events = collect_until(&receiver, |seen| {
            seen.iter().any(|event| {
                matches!(
                    event,
                    JobEvent::Done { .. } | JobEvent::Failed { .. } | JobEvent::Cancelled { .. }
                )
            })
        });
        assert!(events.iter().any(|event| matches!(
            event,
            JobEvent::Cancelled { job: id, .. } if *id == job
        )));
        assert!(!events
            .iter()
            .any(|event| matches!(event, JobEvent::Failed { .. })));
    }
}
