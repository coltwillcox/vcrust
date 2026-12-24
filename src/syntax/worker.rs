//! A worker thread highlighting a snapshot far ahead of the view, its lines
//! coming back in batches.

use super::*;

/// A highlighted line, from a worker.
pub(super) struct Done {
    runs: Vec<Run>,
    brackets: Vec<usize>,
    /// The next line and the state at its start, when it starts a
    /// checkpoint.
    checkpoint: Option<(usize, LineState)>,
}

/// A worker's lines so far, and the state after them; `None` if the grammar
/// failed.
pub(super) type Batch = Option<(Vec<Done>, LineState)>;

/// A worker highlighting from where the highlighter stopped.
pub(super) struct Job {
    batches: Receiver<Batch>,
    /// Lines wanted: the worker stops there, unless raised.
    pub(super) target: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Counts a running worker.
pub(super) struct Running;

impl Running {
    fn start() -> Self {
        WORKERS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Highlighter {
    /// Starts a worker on `text` from the first unhighlighted line, up to
    /// `end`. Returns whether it started. Lines kept from before an edit are
    /// let go: a jump that far doesn't come back to them soon.
    pub(super) fn start_job(&mut self, text: Rope, end: usize) -> bool {
        let Some(mut state) = self.next.clone() else {
            return false;
        };
        self.stale = None;
        let (tx, batches) = mpsc::channel();
        let target = Arc::new(AtomicUsize::new(end));
        let cancel = Arc::new(AtomicBool::new(false));
        let (wanted, stop) = (Arc::clone(&target), Arc::clone(&cancel));
        let (mut line, palette) = (self.lines.len(), self.palette);
        let running = Running::start();
        let spawned = thread::Builder::new()
            .name("highlight".into())
            .spawn(move || {
                let _running = running;
                let mut done = Vec::new();
                let mut since = Instant::now();
                while line < wanted.load(Ordering::Relaxed).min(text.len_lines()) {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some((runs, brackets)) = highlight_line(&mut state, &text, line, palette)
                    else {
                        let _ = tx.send(None);
                        BATCHES.fetch_add(1, Ordering::Relaxed);
                        return;
                    };
                    line += 1;
                    let checkpoint = line
                        .is_multiple_of(CHECKPOINT_LINES)
                        .then(|| (line, state.clone()));
                    done.push(Done {
                        runs,
                        brackets,
                        checkpoint,
                    });
                    if done.len() >= BATCH_LINES || since.elapsed() >= BATCH_TIME {
                        let batch = std::mem::take(&mut done);
                        if tx.send(Some((batch, state.clone()))).is_err() {
                            return;
                        }
                        BATCHES.fetch_add(1, Ordering::Relaxed);
                        since = Instant::now();
                    }
                }
                if !done.is_empty() && tx.send(Some((done, state))).is_ok() {
                    BATCHES.fetch_add(1, Ordering::Relaxed);
                }
            });
        // No thread: highlight here, a budget a frame, as before.
        if spawned.is_ok() {
            self.job = Some(Job {
                batches,
                target,
                cancel,
            });
        }
        self.job.is_some()
    }

    /// Takes in the worker's lines; drops it once it has stopped.
    pub(super) fn take_batches(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        loop {
            match job.batches.try_recv() {
                Ok(Some((lines, next))) => {
                    for done in lines {
                        self.lines.push(done.runs);
                        self.brackets.push(done.brackets);
                        self.checkpoints.extend(done.checkpoint);
                    }
                    self.next = Some(next);
                }
                Ok(None) => return self.grammar_failed(),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    return;
                }
            }
        }
    }
}
