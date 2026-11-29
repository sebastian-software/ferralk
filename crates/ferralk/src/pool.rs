//! Reusable worker thread pool for repeated walks without per-walk OS thread
//! startup and teardown.

use std::{
    fmt,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use crossbeam_deque::Stealer;

use crate::{
    DirectoryBackend, MAX_WORKERS, SystemBackend, WalkBatch, WalkEntry, WalkError, WalkResult,
    Walker,
    batch::BatchShard,
    parallel::{
        ParallelTask, Shared, WorkerScratch, finish, finish_batch, merge_entry_shards,
        run_pooled_worker, start_and_drain_alone,
    },
    thread_budget,
};

/// A reusable pool of worker threads and traversal scratch buffers for running
/// repeated walks without paying OS thread creation and teardown on every call.
///
/// Single-shot callers should use [`Walker::collect`] or
/// [`Walker::collect_batch`] directly so no background threads stay alive once
/// the walk returns. Long-lived callers that run many walks — build tools,
/// file watchers, language servers, or benchmark loops — can keep one
/// `WalkPool` and run multiple [`Walker`] configurations through it.
///
/// The pool is `Send + Sync`. Concurrent calls on the same pool serialize
/// cleanly onto its workers, and dropping the pool shuts down and joins every
/// worker thread.
///
/// ```
/// use ferralk::{WalkOptions, WalkPool, Walker};
///
/// # let root = std::env::temp_dir().join(format!("ferralk-doc-walk-pool-{}", std::process::id()));
/// # let _ = std::fs::remove_dir_all(&root);
/// # std::fs::create_dir_all(root.join("src"))?;
/// # std::fs::write(root.join("src/lib.rs"), "")?;
/// let pool = WalkPool::new(4);
/// let batch = pool.collect_batch(
///     Walker::new(&root)
///         .include("**/*.rs")?
///         .options(WalkOptions::default().files_only(true)),
/// )?;
/// assert_eq!(batch.len(), 1);
/// # std::fs::remove_dir_all(&root)?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct WalkPool {
    threads: usize,
    runner: Mutex<PoolRunner>,
    dispatch: Arc<PoolDispatch>,
    handles: Vec<thread::JoinHandle<()>>,
}

impl fmt::Debug for WalkPool {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WalkPool")
            .field("threads", &self.threads)
            .finish_non_exhaustive()
    }
}

struct PoolRunner {
    caller: WorkerScratch,
    stealers: Arc<[Stealer<ParallelTask>]>,
}

struct PoolDispatch {
    state: Mutex<DispatchState>,
    wake: Condvar,
}

struct DispatchState {
    generation: u64,
    job: Option<Arc<PoolJob>>,
    shutdown: bool,
}

enum PoolShards {
    Entries(Mutex<Vec<Vec<WalkEntry>>>),
    Batch(Mutex<Vec<BatchShard>>),
}

struct PoolJob {
    shared: Arc<Shared<'static>>,
    stealers: Arc<[Stealer<ParallelTask>]>,
    max_workers: usize,
    shards: PoolShards,
    remaining_helpers: AtomicUsize,
    done_lock: Mutex<()>,
    done_cv: Condvar,
}

impl Default for WalkPool {
    /// Creates a pool sized to the host's default worker budget (the same
    /// default [`Walker::new`] selects).
    fn default() -> Self {
        Self::new(thread_budget::default_threads())
    }
}

impl WalkPool {
    /// Creates a reusable pool with up to `threads` workers (the calling
    /// thread plus `threads - 1` persistent helper threads), clamped to
    /// `1..=256`.
    ///
    /// If the operating system refuses to start a helper thread, the pool
    /// keeps the workers that did start rather than panicking; [`Self::threads`]
    /// reports the resulting worker budget.
    #[must_use]
    pub fn new(threads: usize) -> Self {
        let target = threads.clamp(1, MAX_WORKERS);
        let caller = WorkerScratch::new(0);
        let dispatch = Arc::new(PoolDispatch {
            state: Mutex::new(DispatchState {
                generation: 0,
                job: None,
                shutdown: false,
            }),
            wake: Condvar::new(),
        });
        let mut stealers = Vec::with_capacity(target);
        stealers.push(caller.stealer());
        let mut handles = Vec::with_capacity(target.saturating_sub(1));
        for index in 1..target {
            let helper_scratch = WorkerScratch::new(index);
            let helper_stealer = helper_scratch.stealer();
            let helper_dispatch = Arc::clone(&dispatch);
            let spawned = thread::Builder::new()
                .name("ferralk-pool-worker".into())
                .spawn(move || helper_loop(index, helper_scratch, helper_dispatch));
            match spawned {
                Ok(handle) => {
                    stealers.push(helper_stealer);
                    handles.push(handle);
                }
                Err(_) => break,
            }
        }
        let actual_threads = 1 + handles.len();
        Self {
            threads: actual_threads,
            runner: Mutex::new(PoolRunner {
                caller,
                stealers: stealers.into(),
            }),
            dispatch,
            handles,
        }
    }

    /// Maximum number of workers (calling thread included) this pool runs.
    #[must_use]
    pub const fn threads(&self) -> usize {
        self.threads
    }

    /// Runs `walker` to completion on this pool, returning owned [`WalkResult`]
    /// entries.
    ///
    /// If `walker` explicitly requested fewer threads than [`Self::threads`]
    /// (for example `Walker::threads(1)`), the walk stays within `walker`'s
    /// budget; otherwise it uses up to [`Self::threads`] workers.
    ///
    /// # Errors
    ///
    /// The same failures [`Walker::collect`] reports.
    pub fn collect(&self, walker: Walker) -> Result<WalkResult, WalkError> {
        self.collect_with(walker, &SystemBackend)
    }

    /// Runs `walker` to completion on this pool, returning an arena-backed
    /// [`WalkBatch`].
    ///
    /// Combines the zero-atomic borrowed storage of [`Walker::collect_batch`]
    /// with warm reusable worker threads and scratch buffers.
    ///
    /// # Errors
    ///
    /// The same failures [`Walker::collect`] reports.
    pub fn collect_batch(&self, walker: Walker) -> Result<WalkBatch, WalkError> {
        self.collect_batch_with(walker, &SystemBackend)
    }

    pub(crate) fn collect_with<B: DirectoryBackend + Sync + 'static>(
        &self,
        mut walker: Walker,
        backend: &'static B,
    ) -> Result<WalkResult, WalkError> {
        walker.prepare_walk();
        if walker.is_cancelled() {
            return Ok(WalkResult {
                entries: Vec::new(),
                errors: Vec::new(),
                cancelled: true,
            });
        }
        let effective_threads = walker.threads.min(self.threads);
        if effective_threads <= 1 {
            return walker.threads(1).collect_with(backend);
        }
        walker.threads = effective_threads;
        walker.reset_filesystems();
        backend.begin_walk();

        let mut runner = lock(&self.runner);
        let shared = Arc::new(Shared::new(Arc::new(walker), backend, None));
        let caller_slot = shared.coordinator.claim_caller_slot();
        let widened =
            start_and_drain_alone(&shared.walker, backend, &shared, &mut runner.caller, true);
        if !widened {
            let entries = runner.caller.take_entries(&shared);
            runner.caller.reset_for_reuse();
            drop(caller_slot);
            drop(runner);
            return finish(shared, entries);
        }
        let (caller_entries, helper_shards) =
            self.run_widened_entries(&mut runner, Arc::clone(&shared), effective_threads);
        drop(caller_slot);
        drop(runner);
        let entries = merge_entry_shards(caller_entries, helper_shards);
        finish(shared, entries)
    }

    pub(crate) fn collect_batch_with<B: DirectoryBackend + Sync + 'static>(
        &self,
        mut walker: Walker,
        backend: &'static B,
    ) -> Result<WalkBatch, WalkError> {
        walker.prepare_walk();
        if walker.is_cancelled() {
            return Ok(WalkBatch::empty(true));
        }
        let effective_threads = walker.threads.min(self.threads);
        if effective_threads <= 1 {
            return walker.threads(1).collect_batch_with(backend);
        }
        walker.threads = effective_threads;
        walker.reset_filesystems();
        backend.begin_walk();

        let mut runner = lock(&self.runner);
        let shared = Arc::new(Shared::new(Arc::new(walker), backend, None));
        let caller_slot = shared.coordinator.claim_caller_slot();
        let widened =
            start_and_drain_alone(&shared.walker, backend, &shared, &mut runner.caller, true);
        if !widened {
            let shard = runner.caller.take_batch_shard();
            runner.caller.reset_for_reuse();
            drop(caller_slot);
            drop(runner);
            return finish_batch(shared, vec![shard]);
        }
        let shards = self.run_widened_batch(&mut runner, Arc::clone(&shared), effective_threads);
        drop(caller_slot);
        drop(runner);
        finish_batch(shared, shards)
    }

    fn run_widened_entries(
        &self,
        runner: &mut PoolRunner,
        shared: Arc<Shared<'static>>,
        effective_threads: usize,
    ) -> (Vec<WalkEntry>, Vec<Vec<WalkEntry>>) {
        let job = self.dispatch_job(
            Arc::clone(&shared),
            Arc::clone(&runner.stealers),
            effective_threads,
            PoolShards::Entries(Mutex::new(Vec::new())),
        );
        run_pooled_worker(&shared, &runner.stealers, &mut runner.caller);
        let caller_entries = runner.caller.take_entries(&shared);
        self.wait_for_job(&job);
        runner.caller.reset_for_reuse();
        let PoolShards::Entries(shards) = &job.shards else {
            unreachable!("entries job holds entry shards");
        };
        let helper_shards = std::mem::take(&mut *lock(shards));
        (caller_entries, helper_shards)
    }

    fn run_widened_batch(
        &self,
        runner: &mut PoolRunner,
        shared: Arc<Shared<'static>>,
        effective_threads: usize,
    ) -> Vec<BatchShard> {
        let job = self.dispatch_job(
            Arc::clone(&shared),
            Arc::clone(&runner.stealers),
            effective_threads,
            PoolShards::Batch(Mutex::new(Vec::new())),
        );
        run_pooled_worker(&shared, &runner.stealers, &mut runner.caller);
        let caller_shard = runner.caller.take_batch_shard();
        self.wait_for_job(&job);
        runner.caller.reset_for_reuse();
        let PoolShards::Batch(shards) = &job.shards else {
            unreachable!("batch job holds batch shards");
        };
        let mut collected = std::mem::take(&mut *lock(shards));
        if !caller_shard.is_empty() {
            collected.push(caller_shard);
        }
        collected
    }

    fn dispatch_job(
        &self,
        shared: Arc<Shared<'static>>,
        stealers: Arc<[Stealer<ParallelTask>]>,
        effective_threads: usize,
        shards: PoolShards,
    ) -> Arc<PoolJob> {
        shared.coordinator.widen();
        shared.helpers_capped.store(true, Ordering::Release);
        shared
            .spawned_workers
            .store(effective_threads, Ordering::Release);
        let job = Arc::new(PoolJob {
            shared,
            stealers,
            max_workers: effective_threads,
            shards,
            remaining_helpers: AtomicUsize::new(effective_threads - 1),
            done_lock: Mutex::new(()),
            done_cv: Condvar::new(),
        });
        let mut state = lock(&self.dispatch.state);
        state.generation = state.generation.wrapping_add(1);
        state.job = Some(Arc::clone(&job));
        self.dispatch.wake.notify_all();
        drop(state);
        job
    }

    fn wait_for_job(&self, job: &PoolJob) {
        let mut done_guard = lock(&job.done_lock);
        while job.remaining_helpers.load(Ordering::Acquire) > 0 {
            done_guard = job
                .done_cv
                .wait(done_guard)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        drop(done_guard);
        let mut state = lock(&self.dispatch.state);
        state.job = None;
    }
}

impl Drop for WalkPool {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.dispatch.state);
            state.shutdown = true;
            state.job = None;
            self.dispatch.wake.notify_all();
        }
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn helper_loop(index: usize, mut scratch: WorkerScratch, dispatch: Arc<PoolDispatch>) {
    let mut seen_generation = 0_u64;
    loop {
        let job = {
            let mut state = lock(&dispatch.state);
            loop {
                if state.shutdown {
                    return;
                }
                if state.generation != seen_generation {
                    seen_generation = state.generation;
                    if let Some(job) = state.job.as_ref() {
                        break Arc::clone(job);
                    }
                }
                state = dispatch
                    .wake
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        if index >= job.max_workers {
            continue;
        }
        struct HelperDone<'a> {
            job: &'a PoolJob,
            scratch: &'a mut WorkerScratch,
        }
        impl Drop for HelperDone<'_> {
            fn drop(&mut self) {
                self.scratch.reset_for_reuse();
                if self.job.remaining_helpers.fetch_sub(1, Ordering::AcqRel) == 1 {
                    let _guard = lock(&self.job.done_lock);
                    self.job.done_cv.notify_one();
                }
            }
        }
        let done = HelperDone {
            job: &job,
            scratch: &mut scratch,
        };
        let _slot = job.shared.coordinator.claim_worker_slot(job.max_workers);
        run_pooled_worker(&job.shared, &job.stealers, done.scratch);
        match &job.shards {
            PoolShards::Entries(shards) => {
                let shard = done.scratch.take_entries(&job.shared);
                if !shard.is_empty() {
                    lock(shards).push(shard);
                }
            }
            PoolShards::Batch(shards) => {
                let shard = done.scratch.take_batch_shard();
                if !shard.is_empty() {
                    lock(shards).push(shard);
                }
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        panic::{AssertUnwindSafe, catch_unwind},
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::{SystemTime, UNIX_EPOCH},
    };

    use crate::{
        CancellationToken, DirectoryBackend, ErrorPolicy, Listing, WalkOptions, WalkPool, Walker,
    };

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> Self {
            let root = loop {
                let candidate = std::env::temp_dir().join(format!(
                    "ferralk-pool-{tag}-{}-{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .expect("clock after epoch")
                        .as_nanos(),
                    NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&candidate) {
                    Ok(()) => break candidate,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create temp tree: {error}"),
                }
            };
            Self { root }
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn pool_reuses_workers_across_repeated_and_concurrent_walks() {
        let wide = TempTree::new("wide");
        for dir in 0..16 {
            let sub = wide.root.join(format!("dir-{dir:02}"));
            fs::create_dir_all(&sub).expect("create dir");
            for file in 0..20 {
                fs::write(sub.join(format!("item-{file:02}.rs")), b"rs").expect("write rs");
                fs::write(sub.join(format!("skip-{file:02}.md")), b"md").expect("write md");
            }
        }
        let tiny = TempTree::new("tiny");
        fs::write(tiny.root.join("only.rs"), b"rs").expect("write tiny file");

        assert_eq!(WalkPool::new(0).threads(), 1);
        assert!(WalkPool::default().threads() >= 1);
        let pool = WalkPool::new(4);
        assert_eq!(pool.threads(), 4);
        assert!(format!("{pool:?}").contains("WalkPool"));

        let expected: Vec<PathBuf> = Walker::new(&wide.root)
            .threads(4)
            .include("**/*.rs")
            .expect("valid include")
            .options(WalkOptions::default().files_only(true).sort(true))
            .collect()
            .expect("baseline collect")
            .entries()
            .iter()
            .map(|entry| entry.relative_path().to_path_buf())
            .collect();
        assert_eq!(expected.len(), 320);

        // Repeat collect and collect_batch across wide, tiny, single-thread,
        // and reduced-thread walks on the same pool.
        for round in 0..4 {
            let budget = match round {
                0 => 4,
                1 => 2,
                2 => 1,
                _ => 8,
            };
            let walker = Walker::new(&wide.root)
                .threads(budget)
                .include("**/*.rs")
                .expect("valid include")
                .options(WalkOptions::default().files_only(true).sort(true));
            let res = pool.collect(walker.clone()).expect("pool collect");
            let res_paths: Vec<PathBuf> = res
                .entries()
                .iter()
                .map(|entry| entry.relative_path().to_path_buf())
                .collect();
            assert_eq!(res_paths, expected);

            let batch = pool.collect_batch(walker).expect("pool collect_batch");
            let batch_paths: Vec<PathBuf> = batch
                .entries()
                .map(|entry| entry.relative_path().to_path_buf())
                .collect();
            assert_eq!(batch_paths, expected);

            let tiny_res = pool
                .collect(
                    Walker::new(&tiny.root)
                        .threads(4)
                        .include("**/*.rs")
                        .expect("valid include"),
                )
                .expect("tiny pool collect");
            assert_eq!(tiny_res.entries().len(), 1);

            let tiny_batch = pool
                .collect_batch(
                    Walker::new(&tiny.root)
                        .threads(4)
                        .include("**/*.rs")
                        .expect("valid include"),
                )
                .expect("tiny pool collect_batch");
            assert_eq!(tiny_batch.len(), 1);
        }

        // Concurrent callers sharing one `&WalkPool`.
        let pool = Arc::new(pool);
        thread::scope(|scope| {
            for _ in 0..4 {
                let pool = Arc::clone(&pool);
                let root = wide.root.clone();
                let expected = &expected;
                scope.spawn(move || {
                    for _ in 0..3 {
                        let batch = pool
                            .collect_batch(
                                Walker::new(&root)
                                    .threads(4)
                                    .include("**/*.rs")
                                    .expect("valid include")
                                    .options(WalkOptions::default().files_only(true).sort(true)),
                            )
                            .expect("concurrent pool batch");
                        let paths: Vec<PathBuf> = batch
                            .entries()
                            .map(|entry| entry.relative_path().to_path_buf())
                            .collect();
                        assert_eq!(&paths, expected);
                    }
                });
            }
        });
    }

    #[test]
    fn pool_handles_cancellation_errors_and_recovers_after_worker_panic() {
        let tree = TempTree::new("recover");
        for dir in 0..6 {
            let sub = tree.root.join(format!("d{dir}"));
            fs::create_dir_all(&sub).expect("create dir");
            fs::write(sub.join("a.rs"), b"rs").expect("write file");
        }
        let pool = WalkPool::new(4);

        let token = CancellationToken::default();
        token.cancel();
        let res = pool
            .collect(
                Walker::new(&tree.root)
                    .threads(4)
                    .cancellation(token.clone()),
            )
            .expect("cancelled pool collect");
        assert!(res.was_cancelled());
        assert!(res.entries().is_empty());

        let batch = pool
            .collect_batch(Walker::new(&tree.root).threads(4).cancellation(token))
            .expect("cancelled pool collect_batch");
        assert!(batch.was_cancelled());
        assert!(batch.is_empty());

        let missing = tree.root.join("missing");
        assert!(
            pool.collect_batch(
                Walker::new(&missing)
                    .threads(4)
                    .error_policy(ErrorPolicy::Abort)
            )
            .is_err()
        );

        struct PanicOnSubdir;
        impl DirectoryBackend for PanicOnSubdir {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut Listing,
            ) -> io::Result<()> {
                if path.file_name().is_some_and(|name| name == "d3") {
                    panic!("injected pool worker panic");
                }
                crate::StdBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn metadata(&self, path: &Path) -> io::Result<fs::Metadata> {
                crate::StdBackend.metadata(path)
            }

            fn symlink_metadata(&self, path: &Path) -> io::Result<fs::Metadata> {
                crate::StdBackend.symlink_metadata(path)
            }
        }

        static PANIC_BACKEND: PanicOnSubdir = PanicOnSubdir;
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = pool.collect_batch_with(Walker::new(&tree.root).threads(4), &PANIC_BACKEND);
        }));
        assert!(panicked.is_err(), "worker panic must propagate to caller");

        // The pool must remain healthy and usable after a worker panic.
        let recovered = pool
            .collect_batch(
                Walker::new(&tree.root)
                    .threads(4)
                    .include("**/*.rs")
                    .expect("valid include")
                    .options(WalkOptions::default().files_only(true)),
            )
            .expect("pool recovers cleanly after panic");
        assert_eq!(recovered.len(), 6);
    }
}
