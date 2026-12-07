#![deny(unsafe_code)]
#![warn(missing_docs)]
// docs.rs passes `--cfg docsrs` (see `[package.metadata.docs.rs]`), which is
// what lets a feature-gated item render with the flags that gate it.
#![cfg_attr(docsrs, feature(doc_cfg))]
//! Parallel filesystem walking with byte-first glob selection.
//!
//! A [`Walker`] takes one or more roots, root-relative include and exclude
//! patterns, and an explicit traversal policy, and returns entries as native
//! [`Path`] values. The patterns prune the walk: `{src,packages}/**/*.rs`
//! never opens a directory outside `src` and `packages`. Git ignore rules,
//! symlink following, hidden-entry matching, metadata, and sorting stay off
//! until asked for; recoverable errors are collected next to the entries.
//!
//! ```no_run
//! use std::error::Error;
//!
//! use ferralk::{ErrorPolicy, WalkOptions, Walker};
//!
//! let result = Walker::new(".")
//!     .include("src/**/*.rs")?
//!     .exclude("**/generated/**")?
//!     .respect_git_ignore(true)
//!     .error_policy(ErrorPolicy::Collect)
//!     .options(WalkOptions::default().files_only(true).sort(true))
//!     .collect()?;
//!
//! // `collect()?` succeeded, but that does not mean the walk did: under the
//! // default `ErrorPolicy::Collect` even a root that does not exist is reported
//! // in `errors()` below rather than as `Err`.
//! for entry in result.entries() {
//!     println!("{}", entry.path().display());
//! }
//! for error in result.errors() {
//!     // `Display` names the operation and path; `source()` says why it failed.
//!     match error.source() {
//!         Some(cause) => eprintln!("{error}: {cause}"),
//!         None => eprintln!("{error}"),
//!     }
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! `options` sets every [`WalkOptions`] switch in one call; see
//! [`Walker::options`]. The table on [`ErrorPolicy`] shows which errors each
//! policy collects, discards, or returns as `Err`.
//!
//! Four ways to consume a walk:
//!
//! - [`Walker::collect`] walks in parallel and returns every entry and every
//!   recoverable error in one [`WalkResult`].
//! - [`Walker::stream`] walks on the calling thread and yields entries one at
//!   a time, in traversal order.
//! - [`Walker::stream_parallel`] walks in parallel on threads of its own and
//!   yields entries one at a time on the calling thread, in no particular
//!   order.
//! - [`Walker::visit`] runs a predicate on the worker that found each entry,
//!   so a caller-side filter does not become a serial pass afterwards.
//!
//! Paths stay [`PathBuf`] throughout the public API. Patterns are matched
//! against root-relative encoded path bytes; no filesystem result is converted
//! through UTF-8. An entry's [`path`](WalkEntry::path) is its root joined with
//! that relative path, so `Walker::new(".")` yields `./src/lib.rs`, and
//! [`relative_path`](WalkEntry::relative_path) is the `src/lib.rs` the
//! patterns saw. [`ferralk_glob::path_bytes`] hands either to a
//! [`ferralk_glob::Pattern`] of your own without allocating.
//!
//! The [usage guide](https://github.com/sebastian-software/ferralk/blob/main/docs/usage.md)
//! lists every default and the switch that changes it. The
//! [stability contract](https://github.com/sebastian-software/ferralk/blob/main/docs/stability.md)
//! states what 1.x promises.
//!
//! # Recipes
//!
//! Every recipe is a self-contained function you can copy, followed by a
//! call to it; the hidden lines only build a small tree to call it on.
//! Matching paths you already hold, without a filesystem, is covered by the
//! [`ferralk_glob` recipes](ferralk_glob#recipes). The same recipes run as
//! programs from
//! [`crates/ferralk/examples`](https://github.com/sebastian-software/ferralk/tree/main/crates/ferralk/examples),
//! for example `cargo run -p ferralk --example gitignore_walk -- <root>`.
//!
//! ## List files, respecting `.gitignore`
//!
//! Git ignore rules are off until asked for. With them on, the `.gitignore`
//! and `.ignore` files in the root and below it apply whether or not the
//! root is inside a Git repository; inside one, `.git/info/exclude` and the
//! files between the repository root and the walk root apply too.
//! [`Walker::respect_git_ignore`] has the details. (The tree built for the
//! example below is not a repository.)
//!
//! ```
//! use std::{
//!     error::Error,
//!     path::{Path, PathBuf},
//! };
//!
//! use ferralk::{WalkOptions, Walker};
//!
//! /// Every `.rs` file below `root` that the ignore rules leave in, relative
//! /// to `root` and sorted.
//! fn rust_files(root: &Path) -> Result<Vec<PathBuf>, Box<dyn Error + Send + Sync>> {
//!     let result = Walker::new(root)
//!         .include("**/*.rs")?
//!         .respect_git_ignore(true)
//!         .options(WalkOptions::default().files_only(true).sort(true))
//!         .collect()?;
//!
//!     // `collect()` returned `Ok`, but a directory that could not be read is
//!     // only reported here.
//!     for error in result.errors() {
//!         eprintln!("not walked: {error}");
//!     }
//!
//!     // `relative_path()` is `path()` without the root: the part the
//!     // patterns matched.
//!     let files = result.entries().iter().map(|entry| entry.relative_path().to_path_buf());
//!     Ok(files.collect())
//! }
//! # let root = std::env::temp_dir().join(format!("ferralk-recipe-ignore-{}", std::process::id()));
//! # let _ = std::fs::remove_dir_all(&root);
//! # for (file, contents) in [
//! #     (".gitignore", "target/\n"),
//! #     ("src/lib.rs", ""),
//! #     ("src/parser/mod.rs", ""),
//! #     ("target/debug/build.rs", ""),
//! # ] {
//! #     let path = root.join(file);
//! #     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
//! #     std::fs::write(path, contents)?;
//! # }
//!
//! assert_eq!(
//!     rust_files(&root)?,
//!     [Path::new("src/lib.rs"), Path::new("src/parser/mod.rs")],
//! );
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn Error + Send + Sync>>(())
//! ```
//!
//! Without an include, every entry that is not ignored is returned,
//! directories and hidden files such as `.gitignore` itself included.
//! [`WalkOptions::files_only`] drops directories, and
//! [`WalkOptions::skip_hidden`] drops hidden entries the way the `ignore`
//! crate does by default. `sort(true)` orders the entries as
//! [`WalkOptions::sort`] describes.
//!
//! ## Include and exclude lists
//!
//! Includes are OR-ed, and an entry that any exclude matches is left out; a
//! directory an exclude matches is not even opened. A fast-glob or globby
//! list marks its excludes with a leading `!`, which the walker rejects rather
//! than reading as negation, so sort the list into the two calls:
//!
//! ```
//! use std::{
//!     error::Error,
//!     path::{Path, PathBuf},
//! };
//!
//! use ferralk::{WalkOptions, Walker};
//!
//! /// The files below `root` that a fast-glob style list selects, relative to
//! /// `root` and sorted.
//! fn select(root: &Path, globs: &[&str]) -> Result<Vec<PathBuf>, Box<dyn Error + Send + Sync>> {
//!     let mut walker = Walker::new(root).options(WalkOptions::default().files_only(true).sort(true));
//!     for glob in globs {
//!         // `!(…)` is a negated extglob, not an exclude marker.
//!         match glob.strip_prefix('!').filter(|rest| !rest.starts_with('(')) {
//!             Some(excluded) => walker.try_exclude(excluded)?,
//!             None => walker.try_include(glob)?,
//!         };
//!     }
//!     let result = walker.collect()?;
//!     for error in result.errors() {
//!         eprintln!("not walked: {error}");
//!     }
//!     Ok(result.entries().iter().map(|entry| entry.relative_path().to_path_buf()).collect())
//! }
//! # let root = std::env::temp_dir().join(format!("ferralk-recipe-lists-{}", std::process::id()));
//! # let _ = std::fs::remove_dir_all(&root);
//! # for file in [
//! #     "src/app/main.ts",
//! #     "src/app/main.test.ts",
//! #     "src/generated/client.ts",
//! #     "docs/guide.md",
//! # ] {
//! #     let path = root.join(file);
//! #     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
//! #     std::fs::write(path, "")?;
//! # }
//!
//! // For example from a configuration file.
//! let globs = ["src/**/*.ts", "!src/**/*.test.ts", "!**/generated/**"];
//! assert_eq!(select(&root, &globs)?, [Path::new("src/app/main.ts")]);
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn Error + Send + Sync>>(())
//! ```
//!
//! Three things differ from fast-glob. Patterns are anchored at the root, so
//! `target/**` excludes only the top-level `target` and `**/target/**` every
//! one; see [`Walker::exclude`]. Directories are returned unless
//! [`WalkOptions::files_only`] says otherwise, where fast-glob defaults to
//! `onlyFiles: true`. And `try_include` and `try_exclude` borrow the walker, so
//! a caller can report an invalid pattern and go on with the rest instead of
//! returning at the first one, as the `include_exclude` example does.
//!
//! ## Stop early
//!
//! [`Walker::stream`] yields entries on the calling thread as it finds them,
//! so ordinary iterator adapters end the walk. Errors are items too; decide
//! what to do with them before counting, as [`WalkStream`] explains. Inside a
//! parallel walk, [`Verdict::Stop`] from a [`Walker::visit`] predicate ends
//! it; from outside, a [`CancellationToken`] does (see the next recipes).
//!
//! ```
//! use std::{
//!     error::Error,
//!     ffi::OsStr,
//!     path::{Path, PathBuf},
//!     sync::OnceLock,
//! };
//!
//! use ferralk::{Verdict, WalkEntry, Walker};
//!
//! /// The first `count` `.rs` files directly in `root`, skipping errors.
//! fn first_rust_files(root: &Path, count: usize) -> Result<Vec<WalkEntry>, Box<dyn Error + Send + Sync>> {
//!     Ok(Walker::new(root)
//!         .include("*.rs")?
//!         .stream()
//!         .filter_map(Result::ok)
//!         .take(count)
//!         .collect())
//! }
//!
//! /// Some `Cargo.toml` below `root`, ending the parallel walk at the first.
//! fn any_manifest(root: &Path) -> Result<Option<PathBuf>, Box<dyn Error + Send + Sync>> {
//!     let found = OnceLock::new();
//!     let result = Walker::new(root).visit(|entry| {
//!         if entry.basename() == Some(OsStr::new("Cargo.toml")) {
//!             let _ = found.set(entry.path().to_path_buf());
//!             Verdict::Stop
//!         } else {
//!             Verdict::Skip
//!         }
//!     })?;
//!     debug_assert_eq!(result.was_cancelled(), found.get().is_some());
//!     Ok(found.into_inner())
//! }
//! # let root = std::env::temp_dir().join(format!("ferralk-recipe-stop-{}", std::process::id()));
//! # let _ = std::fs::remove_dir_all(&root);
//! # for file in ["a.rs", "b.rs", "c.rs", "crates/cli/Cargo.toml"] {
//! #     let path = root.join(file);
//! #     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
//! #     std::fs::write(path, "")?;
//! # }
//!
//! assert_eq!(first_rust_files(&root, 2)?.len(), 2);
//! assert!(any_manifest(&root)?.is_some());
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn Error + Send + Sync>>(())
//! ```
//!
//! ## Keep going when something cannot be read
//!
//! The default [`ErrorPolicy::Collect`] walks on past a directory it cannot
//! read and reports it in [`WalkResult::errors`], a root that does not exist
//! included, while `collect()` itself returns `Ok`. [`ErrorPolicy`] lists
//! what `Skip` and `Abort` do instead. A [`WalkError`]'s `Display` names the
//! operation and the path; the [`std::io::Error`] that says why is its
//! `source()`, and [`WalkError::io_kind`] is that error's kind.
//!
//! ```
//! use std::{error::Error, io, path::Path};
//!
//! use ferralk::{WalkOperation, WalkResult, Walker};
//!
//! /// Walks every root that can be read and reports the ones that cannot.
//! fn walk_all(roots: &[&Path]) -> Result<WalkResult, Box<dyn Error + Send + Sync>> {
//!     let (first, rest) = roots.split_first().ok_or("no roots given")?;
//!     let result = Walker::new(first).add_roots(rest.iter().copied())?.collect()?;
//!     for error in result.errors() {
//!         // Decide from the operation and the `io::ErrorKind`, never from the
//!         // message text.
//!         let cause = error.source().map(ToString::to_string).unwrap_or_default();
//!         match (error.operation(), error.io_kind()) {
//!             (WalkOperation::ReadDir, io::ErrorKind::NotFound) => {
//!                 eprintln!("missing: {}", error.path().display());
//!             }
//!             _ => eprintln!("warning: {error}: {cause}"),
//!         }
//!     }
//!     Ok(result)
//! }
//! # let root = std::env::temp_dir().join(format!("ferralk-recipe-errors-{}", std::process::id()));
//! # let _ = std::fs::remove_dir_all(&root);
//! # std::fs::create_dir_all(root.join("src"))?;
//! # std::fs::write(root.join("src/lib.rs"), "")?;
//!
//! let missing = root.join("does-not-exist");
//! let result = walk_all(&[&root, &missing])?;
//! // The readable root was walked; the missing one is reported, not fatal.
//! assert_eq!(result.entries().len(), 2); // `src` and `src/lib.rs`
//! assert_eq!(result.errors().len(), 1);
//! assert_eq!(result.errors()[0].path(), missing);
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn Error + Send + Sync>>(())
//! ```
//!
//! ## Cancel a walk from another thread
//!
//! A walk blocks its thread until it is done. Give it a [`CancellationToken`]
//! and keep a clone: whoever holds the clone can stop it, and
//! [`WalkResult::was_cancelled`] tells the walk's owner that the entries are
//! partial.
//!
//! ```
//! use std::{
//!     error::Error,
//!     path::PathBuf,
//!     thread::{self, JoinHandle},
//! };
//!
//! use ferralk::{CancellationToken, WalkError, WalkResult, Walker};
//!
//! /// Starts a walk on its own thread; the returned token stops it.
//! fn start_walk(root: PathBuf) -> (CancellationToken, JoinHandle<Result<WalkResult, WalkError>>) {
//!     let token = CancellationToken::default();
//!     let walker = Walker::new(root).cancellation(token.clone());
//!     (token, thread::spawn(move || walker.collect()))
//! }
//! # let root = std::env::temp_dir().join(format!("ferralk-recipe-cancel-{}", std::process::id()));
//! # std::fs::create_dir_all(root.join("src"))?;
//! # std::fs::write(root.join("src/lib.rs"), "")?;
//!
//! let (token, walk) = start_walk(root.clone());
//! // Later, from a UI, a timeout, or a shutdown hook:
//! token.cancel();
//! let result = walk.join().expect("the walk thread does not panic")?;
//! if result.was_cancelled() {
//!     eprintln!("stopped early after {} entries", result.entries().len());
//! }
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn Error + Send + Sync>>(())
//! ```
//!
//! ## Walk from async code
//!
//! There is no async API: a walk is blocking filesystem work, so run it on
//! the runtime's blocking pool. With Tokio, `spawn_blocking` does that, and a
//! guard that cancels the token on drop stops the walk when the future is
//! dropped, for example by a timeout or a losing `select!` branch. A
//! [`Walker`] is `Send`, so it moves into the closure. (Not compiled here:
//! this crate does not depend on Tokio.)
//!
//! ```ignore
//! use std::{error::Error, path::PathBuf};
//!
//! use ferralk::{CancellationToken, WalkResult, Walker};
//!
//! /// Cancels the walk when the future that owns this guard is dropped.
//! struct CancelOnDrop(CancellationToken);
//!
//! impl Drop for CancelOnDrop {
//!     fn drop(&mut self) {
//!         self.0.cancel();
//!     }
//! }
//!
//! async fn rust_files(root: PathBuf) -> Result<WalkResult, Box<dyn Error + Send + Sync>> {
//!     let token = CancellationToken::default();
//!     let _cancel_on_drop = CancelOnDrop(token.clone());
//!     let walker = Walker::new(root)
//!         .include("**/*.rs")?
//!         .respect_git_ignore(true)
//!         .cancellation(token);
//!     let result = tokio::task::spawn_blocking(move || walker.collect()).await??;
//!     Ok(result)
//! }
//! ```

use std::{
    borrow::Cow,
    collections::VecDeque,
    error::Error,
    ffi::{OsStr, OsString},
    fmt, fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use ferralk_glob::{Pattern, PatternError, PatternOptions, WalkerPathViability};

pub use ferralk_glob;

#[cfg(all(feature = "native-linux", target_os = "linux"))]
#[allow(unsafe_code)]
mod linux_native;
#[cfg(all(feature = "native-macos", target_os = "macos"))]
#[allow(unsafe_code)]
mod macos_native;
/// Differential parity between the active native backend and the portable one.
#[cfg(all(
    test,
    any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    )
))]
mod native_parity;
/// The worker budget a walk uses when the caller sizes none.
#[cfg_attr(all(target_os = "macos", target_arch = "aarch64"), allow(unsafe_code))]
mod thread_budget;
#[cfg(all(
    test,
    any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    )
))]
mod retained_directory_test {
    use std::cell::RefCell;

    #[derive(Clone, Copy, Debug)]
    pub(super) struct Stats {
        pub(super) current: usize,
        pub(super) high_water: usize,
        pub(super) denied: usize,
    }

    #[derive(Debug)]
    struct State {
        limit: usize,
        current: usize,
        high_water: usize,
        denied: usize,
    }

    std::thread_local! {
        static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
        static DENIAL_HOOK: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    }

    pub(super) struct Guard;

    impl Guard {
        pub(super) fn new(limit: usize) -> Self {
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                assert!(state.is_none(), "retention test override is already active");
                *state = Some(State {
                    limit,
                    current: 0,
                    high_water: 0,
                    denied: 0,
                });
            });
            Self
        }

        pub(super) fn stats(&self) -> Stats {
            STATE.with(|state| {
                let state = state.borrow();
                let state = state.as_ref().expect("retention test override is active");
                Stats {
                    current: state.current,
                    high_water: state.high_water,
                    denied: state.denied,
                }
            })
        }

        pub(super) fn set_limit(&self, limit: usize) {
            STATE.with(|state| {
                state
                    .borrow_mut()
                    .as_mut()
                    .expect("retention test override is active")
                    .limit = limit;
            });
        }

        pub(super) fn on_next_denial(&self, hook: impl FnOnce() + 'static) {
            DENIAL_HOOK.with(|slot| {
                let mut slot = slot.borrow_mut();
                assert!(slot.is_none(), "retention denial hook is already armed");
                *slot = Some(Box::new(hook));
            });
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            STATE.with(|state| *state.borrow_mut() = None);
            DENIAL_HOOK.with(|hook| *hook.borrow_mut() = None);
        }
    }

    /// Returns `None` without an active override, or whether the test budget
    /// has reached the release threshold when one is active.
    pub(super) fn under_pressure() -> Option<bool> {
        STATE.with(|state| {
            let state = state.borrow();
            let state = state.as_ref()?;
            Some(state.current >= super::retention_release_threshold(state.limit))
        })
    }

    /// Returns `None` without an active override, or whether the test budget
    /// granted a permit when one is active.
    pub(super) fn try_acquire() -> Option<bool> {
        let granted = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let state = state.as_mut()?;
            if state.current >= state.limit {
                state.denied += 1;
                return Some(false);
            }
            state.current += 1;
            state.high_water = state.high_water.max(state.current);
            Some(true)
        });
        if granted == Some(false) {
            let hook = DENIAL_HOOK.with(|hook| hook.borrow_mut().take());
            if let Some(hook) = hook {
                hook();
            }
        }
        granted
    }

    pub(super) fn release() {
        STATE.with(|state| {
            if let Some(state) = state.borrow_mut().as_mut() {
                debug_assert!(state.current > 0);
                state.current -= 1;
            }
        });
    }
}
#[cfg(all(feature = "native-linux", target_os = "linux"))]
#[cfg(feature = "unstable-test-hooks")]
#[cfg_attr(
    docsrs,
    doc(cfg(all(
        feature = "native-linux",
        feature = "unstable-test-hooks",
        target_os = "linux"
    )))
)]
#[doc(hidden)]
pub use linux_native::fuzz_validate_records as fuzz_validate_linux_dirent_records;
#[cfg(all(feature = "native-macos", target_os = "macos"))]
#[cfg(feature = "unstable-test-hooks")]
#[cfg_attr(
    docsrs,
    doc(cfg(all(
        feature = "native-macos",
        feature = "unstable-test-hooks",
        target_os = "macos"
    )))
)]
#[doc(hidden)]
pub use macos_native::fuzz_validate_bulk_record as fuzz_validate_macos_bulk_record;
#[cfg(all(feature = "native-macos", target_os = "macos"))]
#[cfg(feature = "unstable-test-hooks")]
#[cfg_attr(
    docsrs,
    doc(cfg(all(
        feature = "native-macos",
        feature = "unstable-test-hooks",
        target_os = "macos"
    )))
)]
#[doc(hidden)]
pub use macos_native::fuzz_validate_records as fuzz_validate_macos_dirent_records;
mod absolute;

/// Walker-pattern entry point for the corpus harness, exported the way the
/// fuzz entry points are: for `tools/`, not for consumers.
///
/// Returns the pattern after the walker's absolute-root rewrite, or `None`
/// when the pattern names paths outside `root` and so can select nothing. The
/// walker additionally compiles and validates this spelling before using it.
/// `windows_paths`
/// chooses which spelling of a path the rules read instead of the host's, so
/// one corpus case describes one rule on every platform - including the rules
/// that only apply to Windows, which would otherwise be recorded where nothing
/// replays them.
#[doc(hidden)]
#[cfg(feature = "unstable-test-hooks")]
pub fn corpus_rewrite_absolute_pattern(
    pattern: &[u8],
    root: &[u8],
    windows_paths: bool,
) -> Result<Option<Vec<u8>>, PatternError> {
    let syntax = if windows_paths {
        absolute::Syntax::Windows
    } else {
        absolute::Syntax::Posix
    };
    rewrite_pattern_for_root(pattern, root, syntax)
}
mod classify;
mod gitignore;
mod ignore_rules;

/// Fuzz entry point for the gitignore rule layer (ADR-0014), exported the way
/// the native dirent parsers are: for the harness in `fuzz/`, not for consumers.
#[doc(hidden)]
#[cfg(feature = "unstable-test-hooks")]
pub use ignore_rules::fuzz_rule as fuzz_ignore_rule;
#[doc(hidden)]
#[cfg(feature = "unstable-test-hooks")]
pub use ignore_rules::fuzz_rule_bytes as fuzz_ignore_rule_bytes;
#[doc(hidden)]
#[cfg(feature = "unstable-test-hooks")]
pub use ignore_rules::{
    MemoryTestRuleSet, build_ignore_rule_set_for_memory_test,
    build_ignore_rule_set_for_memory_test_with_options,
};
mod batch;
mod parallel;
mod parallel_stream;
mod pool;
mod scheduler;
mod sort_order;

pub use batch::{WalkBatch, WalkBatchIter, WalkEntryRef};
pub use parallel_stream::ParallelWalkStream;
pub use pool::WalkPool;

use classify::{
    DirectoryTask, EmittedEntry, EntryAction, RootTask, TraversalContext, classify_entry,
    rejected_by_extension,
};
use gitignore::{IgnoreReadError, IgnoreScope};

/// Controls what a walk does after a recoverable filesystem error.
///
/// A recoverable error is one that ends a directory rather than the walk: a
/// directory that cannot be listed, an unreadable ignore file, a symlink whose
/// target cannot be examined. The policy decides whether the walk keeps it,
/// discards it, or stops on it. A caller-supplied root that cannot be opened
/// is treated more strictly than an error below a root, so that a missing root
/// never passes for an empty tree:
///
/// | Policy | Error below a root | Root that cannot be opened | [`Walker::collect`] returns |
/// |---|---|---|---|
/// | [`Collect`](ErrorPolicy::Collect) (default) | **collected** in [`WalkResult::errors`] | **collected** in [`WalkResult::errors`] | `Ok`, with entries and errors |
/// | [`Skip`](ErrorPolicy::Skip) | **discarded**, reported nowhere | **collected** in [`WalkResult::errors`] | `Ok`, with entries and root errors |
/// | [`Abort`](ErrorPolicy::Abort) | **returned** as `Err`, ending the walk | **returned** as `Err`, ending the walk | `Err` with the first error; entries are discarded |
///
/// Neither `Collect` nor `Skip` turns an error into `Err`: `collect()?`
/// succeeds for a root that does not exist, and the failure is only visible in
/// [`WalkResult::errors`]. That is deliberate, because one failing root of a
/// multi-root walk must not discard the entries of the others, and it is why
/// [`WalkResult`] is `#[must_use]`. Check `errors()`, or choose `Abort`:
///
/// ```
/// use ferralk::{ErrorPolicy, Walker};
///
/// let missing = std::env::temp_dir().join("ferralk-doc-no-such-root");
///
/// // Collect and Skip: `Ok`, with the root failure in `errors()`.
/// for policy in [ErrorPolicy::Collect, ErrorPolicy::Skip] {
///     let result = Walker::new(&missing).error_policy(policy).collect()?;
///     assert!(result.entries().is_empty());
///     assert_eq!(result.errors().len(), 1);
/// }
///
/// // Abort: the first error is the `Err`.
/// let aborted = Walker::new(&missing)
///     .error_policy(ErrorPolicy::Abort)
///     .collect();
/// assert!(aborted.is_err());
/// # Ok::<(), ferralk::WalkError>(())
/// ```
///
/// [`Walker::visit`] follows the same table. [`Walker::stream`] yields a kept
/// error as an `Err` item in place and goes on, and under `Abort` yields the
/// first error as its last item.
///
/// This enum is intentionally exhaustive: these are the complete policy
/// outcomes, and callers may match all of them without a fallback arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ErrorPolicy {
    /// Stop at the first recoverable error and return it as `Err`. Entries
    /// found before it are discarded by [`Walker::collect`] and
    /// [`Walker::visit`]; [`Walker::stream`] has already yielded them and ends
    /// after yielding the error.
    Abort,
    /// Continue walking and **discard** recoverable errors discovered below a
    /// root: they are not reported anywhere. A caller-supplied root that
    /// cannot be opened is still kept in [`WalkResult::errors`] (or yielded by
    /// [`Walker::stream`]), so it cannot look like an empty tree.
    ///
    /// "Skip" means skip the failed directory *and* its error. To keep walking
    /// while still being told what failed, use [`ErrorPolicy::Collect`].
    Skip,
    /// Continue walking and **collect** every recoverable error, a failed root
    /// included, in [`WalkResult::errors`] next to the entries. The walk
    /// itself returns `Ok`.
    #[default]
    Collect,
}

/// Cloneable, caller-controlled cooperative cancellation handle for a walk.
///
/// A walker only observes this handle; internal aborts, worker startup
/// failures, visitor stops, and panics never cancel it. This lets callers
/// share one token across walks or reuse it after an individual walk fails.
///
/// Clones share one flag: hand one to the walker with
/// [`Walker::cancellation`] and call [`cancel`](Self::cancel) on another,
/// from any thread. A cancelled walk still returns `Ok`; it says so through
/// [`WalkResult::was_cancelled`], and its entries are the ones found before
/// it stopped. The crate-level recipes show a walk
/// [cancelled from another thread](crate#cancel-a-walk-from-another-thread)
/// and one [driven from async code](crate#walk-from-async-code).
///
/// ```
/// use ferralk::{CancellationToken, Walker};
///
/// let token = CancellationToken::default();
/// let walker = Walker::new(std::env::temp_dir()).cancellation(token.clone());
///
/// // A token cancelled before the walk starts stops it before the root is
/// // opened. The flag stays set; use a fresh token for the next walk.
/// token.cancel();
/// let result = walker.collect()?;
/// assert!(result.was_cancelled());
/// assert!(result.entries().is_empty());
/// assert!(token.is_cancelled());
/// # Ok::<(), ferralk::WalkError>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    /// Requests that the walker stop.
    ///
    /// The request is observed at a bounded granularity, not before the very
    /// next filesystem operation. `collect()` reads the token when a worker
    /// takes a directory and then once every 64 entries of that listing, so
    /// each worker classifies at most that many more entries before stopping
    /// and never opens another directory. `stream()` reads it before every
    /// entry it yields.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Reports whether cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// How far an ordinary wildcard reaches in a walker pattern.
///
/// `*`, `?` and character classes are the ordinary wildcards; `**` crosses
/// separators under either mode.
///
/// ```
/// use ferralk::{WildcardMode, Walker};
///
/// // The default. `*.ts` selects a TypeScript file in the walk root, the way
/// // a shell glob does, and `src/*.ts` selects one directly inside `src`.
/// let scoped = Walker::new(".").include("*.ts")?;
///
/// // A wildcard spans separators, the way `globset` reads a pattern by
/// // default: `*.ts` now also selects `a/b.ts`.
/// let crossing = Walker::new(".")
///     .wildcard_mode(WildcardMode::SeparatorCrossing)
///     .include("*.ts")?;
/// # Ok::<(), ferralk::ferralk_glob::PatternError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WildcardMode {
    /// A wildcard stays inside one path component: `*.ts` matches `main.ts`
    /// and not `src/main.ts`. Filesystem-glob semantics, and the default.
    #[default]
    ComponentScoped,
    /// A wildcard spans separators: `*.ts` matches `main.ts` and `src/main.ts`
    /// alike. This is how `globset` reads an unconfigured pattern, so it is
    /// the mode to pick when porting patterns from it. fast-glob and globby
    /// keep `*` inside one component, as the default mode does.
    SeparatorCrossing,
}

/// Behavior switches for a Walker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WalkOptions {
    follow_symlinks: bool,
    same_file_system: bool,
    sort: bool,
    metadata: bool,
    directories_only: bool,
    files_only: bool,
    resolve_symlink_kind: bool,
    skip_hidden: bool,
    keep_git_dir: bool,
    max_depth: Option<usize>,
}

impl WalkOptions {
    /// Follows directory symlinks discovered below a walk root while retaining
    /// an ancestor-chain cycle guard.
    ///
    /// Each walk allows up to 4096 directory-link descents across all roots
    /// and workers. Further links are reported through [`ErrorPolicy`].
    ///
    /// A root supplied to [`Walker::new`] or [`Walker::add_root`] is always
    /// opened as a directory, so a root that is a symlink to a directory is
    /// traversed even when this option is `false`. This option controls only
    /// symlink entries discovered while walking that root.
    #[must_use]
    pub const fn follow_symlinks(mut self, enabled: bool) -> Self {
        self.follow_symlinks = enabled;
        self
    }

    /// Restricts directory descent to the filesystem of each root, off by default.
    ///
    /// A selected boundary directory is still returned, but its children are not read.
    /// Root symlinks are always followed; followed directory links are checked against
    /// the root's target filesystem. Unfollowed links and files remain leaf entries.
    /// Identity failures are reported as [`WalkOperation::Metadata`] under
    /// [`ErrorPolicy`] and prevent descent. Unix compares device numbers, so bind
    /// mounts of the same device remain traversable; Windows compares volume serial
    /// numbers. The path-based check is not a security boundary against concurrent
    /// filesystem changes.
    /// On platforms other than Unix and Windows, enabling it reports an unsupported
    /// metadata error for each root.
    #[must_use]
    pub const fn same_file_system(mut self, enabled: bool) -> Self {
        self.same_file_system = enabled;
        self
    }

    /// Sorts final entries by their native path representation.
    ///
    /// The order is [`Path`]'s [`Ord`]: component by component, each
    /// component compared by its bytes. A directory therefore comes directly
    /// before its contents, and `a/z` sorts before `a-b`, although `-` is a
    /// smaller byte than `/`. The whole entry path is the key, root included,
    /// so the entries of a multi-root walk are ordered by path rather than
    /// grouped by the order the roots were added.
    ///
    /// Applies to [`Walker::collect`] and [`Walker::visit`] only.
    /// [`Walker::stream`] ignores it, silently: a stream yields each entry as
    /// soon as it is found, so it cannot order the whole result. Use
    /// `collect()` when the order matters, or collect the stream and sort it
    /// yourself.
    #[must_use]
    pub const fn sort(mut self, enabled: bool) -> Self {
        self.sort = enabled;
        self
    }

    /// Collects filesystem metadata for every returned entry.
    #[must_use]
    pub const fn metadata(mut self, enabled: bool) -> Self {
        self.metadata = enabled;
        self
    }

    /// Returns only directories while continuing to traverse through them.
    ///
    /// A symlink is reported by its own kind, so a link pointing at a directory
    /// is *not* a directory here unless the walk resolves it - by following
    /// symlinks, or by [`WalkOptions::resolve_symlink_kind`].
    #[must_use]
    pub const fn directories_only(mut self, enabled: bool) -> Self {
        self.directories_only = enabled;
        self
    }

    /// Returns only files while continuing to traverse through directories.
    ///
    /// A symlink is reported by its own kind, so every symlink counts as a file
    /// here - including a broken one and one pointing at a directory - unless
    /// the walk resolves it. [`WalkOptions::resolve_symlink_kind`] is what makes
    /// this filter agree with `Path::is_file`.
    #[must_use]
    pub const fn files_only(mut self, enabled: bool) -> Self {
        self.files_only = enabled;
        self
    }

    /// Classifies symlink entries by what they point at, for the
    /// [`files_only`](WalkOptions::files_only) and
    /// [`directories_only`](WalkOptions::directories_only) filters.
    ///
    /// A directory listing reports a symlink as a symlink and says nothing
    /// about its target, so without this the kind filters see every symlink as
    /// a non-directory: `files_only` keeps broken links and links to
    /// directories, and `directories_only` drops links to directories. Callers
    /// who mean `Path::is_file` - which follows the link - get neither.
    ///
    /// With this enabled, one `metadata` call per symlink entry decides:
    ///
    /// | the link points at | `files_only` | `directories_only` |
    /// |---|---|---|
    /// | a file | kept | dropped |
    /// | a directory | dropped | kept |
    /// | nothing (broken) | dropped | dropped |
    ///
    /// A broken link is an answer rather than a failure - there is no target,
    /// so the entry is neither a file nor a directory - and is dropped without
    /// an error. A `metadata` call that fails for any other reason leaves the
    /// kind unknown, and that *is* reported through the configured
    /// [`ErrorPolicy`], with the entry dropped either way.
    ///
    /// The stat is paid only for symlink entries, only when one of the two kind
    /// filters is on, and only when the walk is not already following symlinks -
    /// following resolves the same question on its own. It does not change what
    /// [`WalkEntry::kind`] reports, which stays what the listing observed, nor
    /// which entries a pattern matches, nor where the walk descends: this
    /// switch answers "what is this", while
    /// [`follow_symlinks`](WalkOptions::follow_symlinks) answers "does the walk
    /// go through it".
    ///
    /// Off by default, because turning it on changes which entries a walk
    /// returns.
    #[must_use]
    pub const fn resolve_symlink_kind(mut self, enabled: bool) -> Self {
        self.resolve_symlink_kind = enabled;
        self
    }

    /// Excludes entries with a leading-period path component and does not
    /// descend into hidden directories.
    ///
    /// This is a traversal filter, not matcher semantics, and therefore not the
    /// same switch as [`Walker::match_hidden`]: it removes hidden entries from
    /// the walk before any include or exclude pattern is consulted, while
    /// `match_hidden` decides whether a wildcard in an include is allowed to
    /// cover a leading period at all. (An exclude always covers one; see
    /// [`Walker::exclude`].) They compose in one direction only - with
    /// `skip_hidden` enabled no hidden path survives long enough for
    /// `match_hidden` to have anything to say about it.
    #[must_use]
    pub const fn skip_hidden(mut self, enabled: bool) -> Self {
        self.skip_hidden = enabled;
        self
    }

    /// Keeps `.git` directories when Gitignore matching is enabled.
    #[must_use]
    pub const fn keep_git_dir(mut self, enabled: bool) -> Self {
        self.keep_git_dir = enabled;
        self
    }

    /// Includes entries through `max_depth` components below the root without
    /// descending into directories at that depth.
    #[must_use]
    pub const fn max_depth(mut self, max_depth: usize) -> Self {
        self.max_depth = Some(max_depth);
        self
    }
}

/// Filesystem kind observed for one walked entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WalkEntryKind {
    /// A regular non-directory, non-symlink entry.
    File,
    /// A directory entry.
    Directory,
    /// A symbolic link, including one followed for traversal.
    Symlink,
}

/// A walk root as every entry found under it refers to it.
///
/// One allocation per root, shared by its entries: the spelling the caller
/// gave, for [`WalkEntry::root`], and where the root-relative part of every
/// path under it begins, for [`WalkEntry::relative_path`].
pub(crate) struct SharedRoot {
    path: PathBuf,
    /// [`RootPlan::relative_start`] of this root.
    relative_start: usize,
}

impl SharedRoot {
    pub(crate) const fn new(path: PathBuf, relative_start: usize) -> Self {
        Self {
            path,
            relative_start,
        }
    }
}

impl fmt::Debug for SharedRoot {
    /// Only the path, so a [`WalkEntry`] debug-prints its root as it did when
    /// the root was a bare path.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.path.fmt(formatter)
    }
}

/// Path byte chunk shared by collected entries from one walk root on Unix.
///
/// Kept below glibc's default 128 KiB `M_MMAP_THRESHOLD` so freed chunks stay
/// in the allocator's arena and are reused on subsequent walks without
/// triggering `mmap`, first-touch page faults, and `munmap` on every walk.
#[cfg(unix)]
#[derive(Debug)]
pub(crate) struct EntryChunk {
    root: Arc<SharedRoot>,
    bytes: Vec<u8>,
}

/// Heap-allocated backing for a non-chunked [`WalkEntry`] on Unix.
///
/// Boxing the owned variant keeps [`EntryStorage`] at 16 bytes and [`WalkEntry`]
/// at 24 bytes on 64-bit Unix so chunked `collect()` results take less than half
/// the memory bandwidth during materialization, merge, and drop.
#[cfg(unix)]
#[derive(Clone)]
pub(crate) struct OwnedEntry {
    path: PathBuf,
    root: Arc<SharedRoot>,
    metadata: Option<Box<fs::Metadata>>,
}

/// Backing storage for one [`WalkEntry`]'s path and walk root.
#[cfg(unix)]
#[derive(Clone)]
pub(crate) enum EntryStorage {
    Owned(Box<OwnedEntry>),
    Chunked {
        chunk: Arc<EntryChunk>,
        start: u32,
        len: u16,
    },
}

/// Backing storage for one [`WalkEntry`]'s path and walk root.
#[cfg(not(unix))]
#[derive(Clone)]
pub(crate) enum EntryStorage {
    Owned {
        path: PathBuf,
        root: Arc<SharedRoot>,
    },
}

#[cfg(unix)]
impl EntryStorage {
    #[inline]
    fn path_bytes(&self) -> &[u8] {
        match self {
            Self::Owned(owned) => owned.path.as_os_str().as_encoded_bytes(),
            Self::Chunked { chunk, start, len } => {
                let start = *start as usize;
                &chunk.bytes[start..start + usize::from(*len)]
            }
        }
    }

    #[inline]
    fn path(&self) -> &Path {
        match self {
            Self::Owned(owned) => owned.path.as_path(),
            Self::Chunked { .. } => {
                use std::os::unix::ffi::OsStrExt;
                Path::new(OsStr::from_bytes(self.path_bytes()))
            }
        }
    }

    #[inline]
    fn shared_root(&self) -> &Arc<SharedRoot> {
        match self {
            Self::Owned(owned) => &owned.root,
            Self::Chunked { chunk, .. } => &chunk.root,
        }
    }

    #[inline]
    fn metadata(&self) -> Option<&fs::Metadata> {
        match self {
            Self::Owned(owned) => owned.metadata.as_deref(),
            Self::Chunked { .. } => None,
        }
    }

    fn into_path(self) -> PathBuf {
        match self {
            Self::Owned(owned) => owned.path,
            Self::Chunked { .. } => PathBuf::from(self.path()),
        }
    }

    fn take_owned_box(self) -> Option<Box<OwnedEntry>> {
        match self {
            Self::Owned(owned) => Some(owned),
            Self::Chunked { .. } => None,
        }
    }
}

#[cfg(not(unix))]
impl EntryStorage {
    #[inline]
    fn path_bytes(&self) -> &[u8] {
        match self {
            Self::Owned { path, .. } => path.as_os_str().as_encoded_bytes(),
        }
    }

    #[inline]
    fn path(&self) -> &Path {
        match self {
            Self::Owned { path, .. } => path.as_path(),
        }
    }

    #[inline]
    fn shared_root(&self) -> &Arc<SharedRoot> {
        match self {
            Self::Owned { root, .. } => root,
        }
    }

    fn into_path(self) -> PathBuf {
        match self {
            Self::Owned { path, .. } => path,
        }
    }

    fn take_owned_path(self) -> Option<PathBuf> {
        match self {
            Self::Owned { path, .. } => Some(path),
        }
    }
}

/// Reusable allocation cache for owned [`WalkEntry`] values built for visitors
/// or streams.
///
/// When a visitor returns [`Verdict::Skip`], [`Verdict::Prune`], or
/// [`Verdict::Stop`], returning the discarded entry here keeps both its heap
/// container (on Unix) and its `PathBuf` capacity alive for the next entry so
/// skipped entries do not allocate.
#[derive(Default)]
pub(crate) struct EntrySpare {
    #[cfg(unix)]
    boxed: Option<Box<OwnedEntry>>,
    #[cfg(not(unix))]
    path: PathBuf,
}

impl EntrySpare {
    #[cfg(unix)]
    pub(crate) fn build_entry(
        &mut self,
        path: &Path,
        root: Arc<SharedRoot>,
        emitted: EmittedEntry,
    ) -> WalkEntry {
        if let Some(mut owned) = self.boxed.take() {
            owned.path.clear();
            owned.path.as_mut_os_string().push(path.as_os_str());
            owned.root = root;
            owned.metadata = emitted.metadata;
            return WalkEntry::from_boxed(owned, emitted.is_dir, emitted.is_symlink, emitted.depth);
        }
        emitted.with_path(path.to_path_buf(), root)
    }

    #[cfg(not(unix))]
    pub(crate) fn build_entry(
        &mut self,
        path: &Path,
        root: Arc<SharedRoot>,
        emitted: EmittedEntry,
    ) -> WalkEntry {
        emitted.with_path(own_path(&mut self.path, path), root)
    }

    #[cfg(unix)]
    pub(crate) fn recycle(&mut self, entry: WalkEntry) {
        if let Some(mut owned) = entry.take_owned_box() {
            owned.metadata = None;
            self.boxed = Some(owned);
        }
    }

    #[cfg(not(unix))]
    pub(crate) fn recycle(&mut self, entry: WalkEntry) {
        if let Some(path) = entry.take_owned_path() {
            self.path = path;
        }
    }
}

/// Per-worker chunked entry accumulator for `collect()`.
///
/// On Unix, entries without metadata are appended into contiguous 120 KiB byte
/// chunks (below glibc's 128 KiB `M_MMAP_THRESHOLD`) and 120 KiB record
/// segments, avoiding one heap allocation and one cross-thread `Arc<SharedRoot>`
/// increment per match during traversal. At the end of the worker's run each
/// chunk is frozen once into an `Arc<EntryChunk>` on the owning thread and
/// materialized into `Vec<WalkEntry>`.
#[cfg(unix)]
#[derive(Default)]
pub(crate) struct EntryCollector {
    chunks: Vec<(usize, Vec<u8>)>,
    segments: Vec<Vec<PendingEntry>>,
    overflow: Vec<WalkEntry>,
    len: usize,
}

#[cfg(unix)]
#[derive(Clone, Copy)]
pub(crate) struct PendingEntry {
    pub(crate) chunk_index: u32,
    pub(crate) start: u32,
    pub(crate) len: u16,
    pub(crate) depth: u16,
    pub(crate) flags: u8,
}

#[cfg(unix)]
const ENTRY_CHUNK_BYTES: usize = 120 * 1024;
#[cfg(unix)]
const ENTRY_RECORD_SEGMENT_BYTES: usize = 120 * 1024;
#[cfg(unix)]
const ENTRY_RECORDS_PER_SEGMENT: usize =
    ENTRY_RECORD_SEGMENT_BYTES / std::mem::size_of::<PendingEntry>();
#[cfg(unix)]
pub(crate) const OVERFLOW_CHUNK_INDEX: u32 = u32::MAX;
#[cfg(unix)]
pub(crate) const PENDING_FLAG_DIR: u8 = 1 << 0;
#[cfg(unix)]
pub(crate) const PENDING_FLAG_SYMLINK: u8 = 1 << 1;

#[cfg(unix)]
impl EntryCollector {
    #[inline]
    fn chunk_for_write(&mut self, root: usize, total_len: usize) -> (u32, u32, &mut Vec<u8>) {
        let need_new_chunk = match self.chunks.last() {
            Some((chunk_root, buf)) => {
                *chunk_root != root || buf.len() + total_len > ENTRY_CHUNK_BYTES
            }
            None => true,
        };
        if need_new_chunk {
            // Start the very first chunk small so tiny walks do not allocate
            // 120 KiB upfront; subsequent chunks allocate the full target size
            // once to avoid reallocations on large walks.
            let initial_cap = if self.chunks.is_empty() {
                0
            } else {
                ENTRY_CHUNK_BYTES
            };
            self.chunks.push((root, Vec::with_capacity(initial_cap)));
        }
        let chunk_index = (self.chunks.len() - 1) as u32;
        let (_, chunk_buf) = self.chunks.last_mut().expect("chunk exists");
        let start = chunk_buf.len() as u32;
        if chunk_buf.len() + total_len > chunk_buf.capacity() {
            // Grow within the 120 KiB ceiling so the first chunk never crosses
            // glibc's 128 KiB mmap threshold.
            let grown = (chunk_buf.capacity().saturating_mul(2))
                .max(4096)
                .max(chunk_buf.len() + total_len)
                .min(ENTRY_CHUNK_BYTES);
            chunk_buf.reserve_exact(grown - chunk_buf.len());
        }
        (chunk_index, start, chunk_buf)
    }

    pub(crate) fn push_emitted(&mut self, walker: &Walker, path: &Path, emitted: EmittedEntry) {
        let bytes = path.as_os_str().as_encoded_bytes();
        if emitted.metadata.is_some()
            || bytes.len() > usize::from(u16::MAX)
            || emitted.depth > usize::from(u16::MAX)
            || bytes.len() > ENTRY_CHUNK_BYTES
        {
            let root = Arc::clone(&walker.roots[emitted.root].shared);
            self.push_entry(emitted.with_path(path.to_path_buf(), root));
            return;
        }
        let (chunk_index, start, chunk_buf) = self.chunk_for_write(emitted.root, bytes.len());
        chunk_buf.extend_from_slice(bytes);
        let flags = (u8::from(emitted.is_dir) * PENDING_FLAG_DIR)
            | (u8::from(emitted.is_symlink) * PENDING_FLAG_SYMLINK);
        self.push_record(PendingEntry {
            chunk_index,
            start,
            len: bytes.len() as u16,
            depth: emitted.depth as u16,
            flags,
        });
    }

    /// Appends a plain non-directory, non-symlink file directly from its
    /// parent directory bytes and basename without materializing a temporary
    /// `PathBuf`.
    #[inline]
    pub(crate) fn push_plain_file(
        &mut self,
        walker: &Walker,
        root: usize,
        dir_bytes: &[u8],
        needs_sep: bool,
        name_bytes: &[u8],
        depth: usize,
    ) {
        let total_len = dir_bytes.len() + usize::from(needs_sep) + name_bytes.len();
        if total_len > usize::from(u16::MAX)
            || depth > usize::from(u16::MAX)
            || total_len > ENTRY_CHUNK_BYTES
        {
            use std::os::unix::ffi::OsStringExt;

            let mut owned = Vec::with_capacity(total_len);
            owned.extend_from_slice(dir_bytes);
            if needs_sep {
                owned.push(b'/');
            }
            owned.extend_from_slice(name_bytes);
            let path = PathBuf::from(OsString::from_vec(owned));
            let shared_root = Arc::clone(&walker.roots[root].shared);
            self.push_entry(WalkEntry::from_owned(
                path,
                shared_root,
                false,
                false,
                depth,
                None,
            ));
            return;
        }
        let (chunk_index, start, chunk_buf) = self.chunk_for_write(root, total_len);
        chunk_buf.extend_from_slice(dir_bytes);
        if needs_sep {
            chunk_buf.push(b'/');
        }
        chunk_buf.extend_from_slice(name_bytes);
        self.push_record(PendingEntry {
            chunk_index,
            start,
            len: total_len as u16,
            depth: depth as u16,
            flags: 0,
        });
    }

    pub(crate) fn push_entry(&mut self, entry: WalkEntry) {
        let index = self.overflow.len() as u32;
        self.overflow.push(entry);
        self.push_record(PendingEntry {
            chunk_index: OVERFLOW_CHUNK_INDEX,
            start: index,
            len: 0,
            depth: 0,
            flags: 0,
        });
    }

    fn push_record(&mut self, record: PendingEntry) {
        let need_new_segment = match self.segments.last() {
            Some(seg) => seg.len() >= ENTRY_RECORDS_PER_SEGMENT,
            None => true,
        };
        if need_new_segment {
            let cap = if self.segments.is_empty() {
                0
            } else {
                ENTRY_RECORDS_PER_SEGMENT
            };
            self.segments.push(Vec::with_capacity(cap));
        }
        let seg = self.segments.last_mut().expect("segment exists");
        if seg.len() == seg.capacity() {
            let grown = seg
                .capacity()
                .saturating_mul(2)
                .clamp(64, ENTRY_RECORDS_PER_SEGMENT);
            seg.reserve_exact(grown - seg.len());
        }
        seg.push(record);
        self.len += 1;
    }

    pub(crate) fn materialize(&mut self, walker: &Walker) -> Vec<WalkEntry> {
        let total = std::mem::take(&mut self.len);
        if total == 0 {
            return Vec::new();
        }
        let chunks: Vec<Arc<EntryChunk>> = std::mem::take(&mut self.chunks)
            .into_iter()
            .map(|(root, bytes)| {
                Arc::new(EntryChunk {
                    root: Arc::clone(&walker.roots[root].shared),
                    bytes,
                })
            })
            .collect();
        let mut overflow = std::mem::take(&mut self.overflow).into_iter();
        let segments = std::mem::take(&mut self.segments);
        let mut entries = Vec::with_capacity(total);
        for segment in segments {
            for record in segment {
                if record.chunk_index == OVERFLOW_CHUNK_INDEX {
                    if let Some(entry) = overflow.next() {
                        entries.push(entry);
                    }
                } else {
                    entries.push(WalkEntry {
                        storage: EntryStorage::Chunked {
                            chunk: Arc::clone(&chunks[record.chunk_index as usize]),
                            start: record.start,
                            len: record.len,
                        },
                        depth: u32::from(record.depth),
                        is_dir: record.flags & PENDING_FLAG_DIR != 0,
                        is_symlink: record.flags & PENDING_FLAG_SYMLINK != 0,
                    });
                }
            }
        }
        entries
    }

    pub(crate) fn take_batch_shard(&mut self) -> batch::BatchShard {
        batch::BatchShard {
            chunks: std::mem::take(&mut self.chunks),
            segments: std::mem::take(&mut self.segments),
            overflow: std::mem::take(&mut self.overflow),
            len: std::mem::take(&mut self.len),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.chunks.clear();
        self.segments.clear();
        self.overflow.clear();
        self.len = 0;
    }
}

#[cfg(not(unix))]
#[derive(Default)]
pub(crate) struct EntryCollector {
    entries: Vec<WalkEntry>,
}

#[cfg(not(unix))]
impl EntryCollector {
    pub(crate) fn push_emitted(&mut self, walker: &Walker, path: &Path, emitted: EmittedEntry) {
        let root = Arc::clone(&walker.roots[emitted.root].shared);
        self.entries
            .push(emitted.with_path(path.to_path_buf(), root));
    }

    pub(crate) fn push_entry(&mut self, entry: WalkEntry) {
        self.entries.push(entry);
    }

    pub(crate) fn materialize(&mut self, _walker: &Walker) -> Vec<WalkEntry> {
        std::mem::take(&mut self.entries)
    }

    pub(crate) fn take_batch_shard(&mut self) -> batch::BatchShard {
        batch::BatchShard {
            entries: std::mem::take(&mut self.entries),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }
}

/// One matching filesystem entry.
///
/// Entries are [`Clone`], so callers can retain an entry in more than one
/// collection. Cloning preserves the captured path, walk-root identity, entry
/// flags, depth, and optional metadata snapshot.
#[cfg(unix)]
#[derive(Clone)]
pub struct WalkEntry {
    storage: EntryStorage,
    depth: u32,
    is_dir: bool,
    is_symlink: bool,
}

#[cfg(all(unix, target_pointer_width = "64"))]
const _: () = assert!(std::mem::size_of::<WalkEntry>() == 24);

/// One matching filesystem entry.
///
/// Entries are [`Clone`], so callers can retain an entry in more than one
/// collection. Cloning preserves the captured path, walk-root identity, entry
/// flags, depth, and optional metadata snapshot.
#[cfg(not(unix))]
#[derive(Clone)]
pub struct WalkEntry {
    storage: EntryStorage,
    is_dir: bool,
    is_symlink: bool,
    depth: usize,
    /// Boxed rather than inline: `fs::Metadata` is the platform `stat` struct,
    /// around 144 bytes on Unix, and carrying it in the entry made every
    /// `WalkEntry` that size whether or not
    /// [`WalkOptions::metadata`](WalkOptions::metadata) was ever asked for. A
    /// walk collects millions of these into one `Vec`, and the default walk
    /// leaves the option off. The box costs one allocation per entry on the
    /// walks that do ask, which already paid a `stat` syscall for it.
    metadata: Option<Box<fs::Metadata>>,
}

impl fmt::Debug for WalkEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WalkEntry")
            .field("path", &self.path())
            .field("root", self.storage.shared_root())
            .field("is_dir", &self.is_dir)
            .field("is_symlink", &self.is_symlink)
            .field("depth", &self.depth())
            .field("metadata", &self.metadata())
            .finish()
    }
}

impl WalkEntry {
    #[cfg(unix)]
    pub(crate) fn from_owned(
        path: PathBuf,
        root: Arc<SharedRoot>,
        is_dir: bool,
        is_symlink: bool,
        depth: usize,
        metadata: Option<Box<fs::Metadata>>,
    ) -> Self {
        Self::from_boxed(
            Box::new(OwnedEntry {
                path,
                root,
                metadata,
            }),
            is_dir,
            is_symlink,
            depth,
        )
    }

    #[cfg(unix)]
    fn from_boxed(owned: Box<OwnedEntry>, is_dir: bool, is_symlink: bool, depth: usize) -> Self {
        Self {
            storage: EntryStorage::Owned(owned),
            depth: u32::try_from(depth).unwrap_or(u32::MAX),
            is_dir,
            is_symlink,
        }
    }

    #[cfg(not(unix))]
    pub(crate) const fn from_owned(
        path: PathBuf,
        root: Arc<SharedRoot>,
        is_dir: bool,
        is_symlink: bool,
        depth: usize,
        metadata: Option<Box<fs::Metadata>>,
    ) -> Self {
        Self {
            storage: EntryStorage::Owned { path, root },
            is_dir,
            is_symlink,
            depth,
            metadata,
        }
    }

    #[inline]
    pub(crate) fn shared_root(&self) -> &Arc<SharedRoot> {
        self.storage.shared_root()
    }

    #[cfg(unix)]
    #[inline]
    fn take_owned_box(self) -> Option<Box<OwnedEntry>> {
        self.storage.take_owned_box()
    }

    #[cfg(not(unix))]
    #[inline]
    fn take_owned_path(self) -> Option<PathBuf> {
        self.storage.take_owned_path()
    }

    /// Absolute or caller-relative path preserved from the walker.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.storage.path()
    }

    /// Encoded bytes of [`Self::path`], ready for byte-first matchers.
    ///
    /// This is exactly [`OsStr::as_encoded_bytes`] on the path's native
    /// representation: raw filesystem bytes on Unix and lossless WTF-8 on
    /// Windows. It performs no allocation or Unicode conversion, so it is the
    /// bridge to [`ferralk_glob::Pattern`] when a visitor needs to match the
    /// entry itself.
    ///
    /// ```no_run
    /// use ferralk::{Verdict, Walker, ferralk_glob::{Pattern, PatternOptions}};
    ///
    /// let matcher = Pattern::compile("**/*.rs", PatternOptions::default().recursive_double_star(true))?;
    /// let result = Walker::new("src").visit(|entry| {
    ///     matcher.is_match(entry.path_bytes()).then_some(Verdict::Keep).unwrap_or(Verdict::Skip)
    /// })?;
    /// # let _ = result;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn path_bytes(&self) -> &[u8] {
        self.storage.path_bytes()
    }

    /// The walk root this entry was found under, exactly as it was given to
    /// [`Walker::new`] or [`Walker::add_root`].
    ///
    /// A single-root walk answers with that one root, so the accessor means the
    /// same thing however many roots there are. It exists because a path alone
    /// does not settle the question once roots may contain one another: an
    /// entry under both `/a` and `/a/b` is produced once per root, and only the
    /// root it came from distinguishes the two. [`WalkEntry::depth`] is counted
    /// from this root as well.
    ///
    /// ```no_run
    /// # use ferralk::Walker;
    /// let result = Walker::new("crates").add_root("tools")?.collect()?;
    /// for entry in result.entries() {
    ///     let inside = entry.relative_path();
    ///     println!("{} in {}", inside.display(), entry.root().display());
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.storage.shared_root().path
    }

    /// The part of [`path`](Self::path) below [`root`](Self::root): the
    /// spelling the walk matched its include and exclude patterns against.
    ///
    /// `path()` is the root exactly as it was given, then a separator unless
    /// the root is empty, already ends in one, or is a bare Windows drive,
    /// then this relative path. `PathBuf::push` follows the same rule: `C:`
    /// is the current directory on drive C, so its entries are `C:src`. So
    /// however the root is spelled, none of it shows up here:
    ///
    /// | Root | `path()` | `relative_path()` |
    /// | --- | --- | --- |
    /// | `.` or `./` | `./src/lib.rs` | `src/lib.rs` |
    /// | `src` or `src/` | `src/lib.rs` | `lib.rs` |
    /// | `x//y/` | `x//y/src/lib.rs` | `src/lib.rs` |
    /// | `a/..` | `a/../src/lib.rs` | `src/lib.rs` |
    /// | `/work/project` | `/work/project/src/lib.rs` | `src/lib.rs` |
    ///
    /// It is never empty, because a walk never returns its root. On Windows
    /// its separators are `\`, which the walker's patterns and
    /// [`ferralk_glob::Pattern`] read as `/`. It borrows from the entry: the
    /// walk fixes once per root where the relative part begins, so this is a
    /// slice of `path()` rather than a `path().strip_prefix(root())`, which
    /// compares component by component on every call.
    ///
    /// To match an entry again with a [`ferralk_glob::Pattern`] of
    /// your own, compiled in the walker's dialect, pass
    /// [`ferralk_glob::path_bytes`]`(entry.relative_path())`:
    ///
    /// ```
    /// use std::{error::Error, path::Path};
    ///
    /// use ferralk::{
    ///     WalkOptions, Walker,
    ///     ferralk_glob::{Pattern, PatternOptions, path_bytes},
    /// };
    ///
    /// # let root = std::env::temp_dir().join(format!("ferralk-doc-relative-path-{}", std::process::id()));
    /// # std::fs::create_dir_all(root.join("src"))?;
    /// # std::fs::write(root.join("src/lib.rs"), "")?;
    /// let result = Walker::new(&root)
    ///     .include("src/*.rs")?
    ///     .options(WalkOptions::default().files_only(true))
    ///     .collect()?;
    /// let entry = &result.entries()[0];
    /// assert_eq!(entry.path(), root.join("src").join("lib.rs"));
    /// assert_eq!(entry.relative_path(), Path::new("src/lib.rs"));
    ///
    /// let pattern = Pattern::compile("src/*.rs", PatternOptions::walker())?;
    /// assert!(pattern.is_match_glob_path(path_bytes(entry.relative_path())));
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn Error>>(())
    /// ```
    #[must_use]
    pub fn relative_path(&self) -> &Path {
        path_from(self.path(), self.storage.shared_root().relative_start)
    }

    /// Consumes the entry and returns its [`path`](Self::path) as an owned
    /// [`PathBuf`].
    ///
    /// ```
    /// use std::{error::Error, path::PathBuf};
    ///
    /// use ferralk::{WalkEntry, WalkOptions, Walker};
    ///
    /// # let root = std::env::temp_dir().join(format!("ferralk-doc-into-path-{}", std::process::id()));
    /// # std::fs::create_dir_all(root.join("src"))?;
    /// # std::fs::write(root.join("src/lib.rs"), "")?;
    /// let result = Walker::new(&root)
    ///     .options(WalkOptions::default().files_only(true))
    ///     .collect()?;
    /// let (entries, errors) = result.into_parts();
    /// assert!(errors.is_empty());
    /// let paths: Vec<PathBuf> = entries.into_iter().map(WalkEntry::into_path).collect();
    /// assert_eq!(paths, [root.join("src").join("lib.rs")]);
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn Error>>(())
    /// ```
    #[must_use]
    pub fn into_path(self) -> PathBuf {
        self.storage.into_path()
    }

    /// Whether this entry is a directory according to the selected backend.
    #[must_use]
    pub const fn is_dir(&self) -> bool {
        self.is_dir
    }

    /// Whether this entry was observed as a symbolic link.
    #[must_use]
    pub const fn is_symlink(&self) -> bool {
        self.is_symlink
    }

    /// Filesystem kind observed for this entry.
    #[must_use]
    pub const fn kind(&self) -> WalkEntryKind {
        if self.is_symlink {
            WalkEntryKind::Symlink
        } else if self.is_dir {
            WalkEntryKind::Directory
        } else {
            WalkEntryKind::File
        }
    }

    /// Number of path components between the walk root and this entry.
    #[must_use]
    pub const fn depth(&self) -> usize {
        #[cfg(unix)]
        {
            self.depth as usize
        }
        #[cfg(not(unix))]
        {
            self.depth
        }
    }

    /// Native basename of this entry, when the path has a final component.
    #[must_use]
    pub fn basename(&self) -> Option<&std::ffi::OsStr> {
        self.path().file_name()
    }

    /// Metadata collected when WalkOptions metadata is enabled.
    #[must_use]
    pub fn metadata(&self) -> Option<&fs::Metadata> {
        #[cfg(unix)]
        {
            self.storage.metadata()
        }
        #[cfg(not(unix))]
        {
            self.metadata.as_deref()
        }
    }
}

/// `path` from byte `start` on, where `start` is a component boundary.
///
/// On Unix the bytes are the path, so this is a slice.
#[cfg(unix)]
fn path_from(path: &Path, start: usize) -> &Path {
    use std::os::unix::ffi::OsStrExt;

    let bytes = path.as_os_str().as_bytes();
    Path::new(OsStr::from_bytes(bytes.get(start..).unwrap_or_default()))
}

/// `path` from byte `start` on, where `start` is a component boundary.
///
/// Elsewhere an `OsStr` cannot be sliced without `unsafe`, so this drops
/// leading components until what remains is no longer than the suffix. The
/// remainder `Components::as_path` reports starts at a component, never with a
/// separator or a lone `.`, and a walked path below its root continues with a
/// listed name, so it lands on the suffix exactly.
///
/// Each step starts a fresh `Components` on the remainder. Resumed after a
/// drive prefix, one iterator reports `.\x` for `C:.\x` and then skips the
/// `.` and `x` in one step, past the suffix `x`; a fresh one yields the `.`
/// as a component of its own.
#[cfg(not(unix))]
fn path_from(path: &Path, start: usize) -> &Path {
    path_suffix_by_components(path, start)
}

#[cfg(any(not(unix), test))]
fn path_suffix_by_components(path: &Path, start: usize) -> &Path {
    let suffix_len = path
        .as_os_str()
        .as_encoded_bytes()
        .len()
        .saturating_sub(start);
    let mut rest = path;
    loop {
        if rest.as_os_str().as_encoded_bytes().len() <= suffix_len {
            return rest;
        }
        let mut components = rest.components();
        if components.next().is_none() {
            return rest;
        }
        rest = components.as_path();
    }
}

/// Filesystem operation associated with a recoverable walking error.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WalkOperation {
    /// Opening or advancing a directory listing.
    ReadDir,
    /// Reading metadata for traversal, filtering, or cycle detection.
    Metadata,
    /// Canonicalizing a path for cycle detection on platforms without Unix
    /// device/inode keys.
    Canonicalize,
    /// Reading an ignore file.
    ReadIgnore,
    /// Starting an optional helper worker.
    SpawnWorker,
    /// Reading metadata without following a symbolic link.
    SymlinkMetadata,
}

impl WalkOperation {
    /// Stable machine-readable spelling of this operation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadDir => "read_dir",
            Self::Metadata => "metadata",
            Self::Canonicalize => "canonicalize",
            Self::ReadIgnore => "read_ignore",
            Self::SpawnWorker => "spawn_worker",
            Self::SymlinkMetadata => "symlink_metadata",
        }
    }
}

impl fmt::Display for WalkOperation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A recoverable I/O failure observed while walking.
///
/// `Display` describes this layer only: the failed [`WalkOperation`] and the
/// path it was given, for example `read_dir src/locked`. The underlying
/// [`std::io::Error`] — why the operation failed — is the error's
/// [`source()`](Error::source), so reporters that walk the source chain, such
/// as `anyhow`, `eyre`, or `std::error::Report`, print it exactly once. Code
/// that formats a `WalkError` on its own should print the chain too:
///
/// ```
/// use std::{error::Error, io};
///
/// use ferralk::{WalkOperation, Walker};
///
/// let missing = std::env::temp_dir().join("ferralk-doc-walk-error-missing-root");
/// let result = Walker::new(&missing).collect()?;
/// let error = &result.errors()[0];
///
/// // `Display` is the operation and the path, without the cause...
/// assert_eq!(error.to_string(), format!("read_dir {}", missing.display()));
///
/// // ...so print the source chain after it, as a reporter would:
/// // `read_dir /tmp/ferralk-doc-…: No such file or directory (os error 2)`.
/// let mut message = error.to_string();
/// let mut cause = error.source();
/// while let Some(inner) = cause {
///     message = format!("{message}: {inner}");
///     cause = inner.source();
/// }
/// eprintln!("{message}");
///
/// // Branch on the typed parts, not on the text.
/// assert_eq!(error.operation(), WalkOperation::ReadDir);
/// assert_eq!(error.path(), missing);
/// assert_eq!(error.io_kind(), io::ErrorKind::NotFound);
/// # Ok::<(), ferralk::WalkError>(())
/// ```
///
/// The wording is diagnostic text, not a programmatic interface; match on
/// [`operation()`](Self::operation), [`path()`](Self::path), and
/// [`io_kind()`](Self::io_kind) instead.
#[derive(Debug)]
pub struct WalkError {
    operation: WalkOperation,
    path: PathBuf,
    source: std::io::Error,
}

impl WalkError {
    fn new(operation: WalkOperation, path: PathBuf, source: std::io::Error) -> Self {
        Self {
            operation,
            path,
            source,
        }
    }

    /// Typed operation that produced the error.
    #[must_use]
    pub const fn operation(&self) -> WalkOperation {
        self.operation
    }

    /// Path passed to the failed operation.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The [`std::io::ErrorKind`] of the underlying I/O error: why the
    /// operation failed, in the form a program branches on.
    ///
    /// Every `WalkError` is an I/O failure, and its [`source()`](Error::source)
    /// is always that [`std::io::Error`]. This is its
    /// [`kind()`](std::io::Error::kind) without downcasting the source first;
    /// the source remains the way to its message or
    /// [`raw_os_error()`](std::io::Error::raw_os_error).
    ///
    /// ```
    /// use std::io;
    ///
    /// use ferralk::{WalkOperation, Walker};
    ///
    /// let missing = std::env::temp_dir().join("ferralk-doc-io-kind-missing-root");
    /// let result = Walker::new(&missing).collect()?;
    /// for error in result.errors() {
    ///     match (error.operation(), error.io_kind()) {
    ///         (WalkOperation::ReadDir, io::ErrorKind::NotFound) => {
    ///             eprintln!("missing: {}", error.path().display());
    ///         }
    ///         (_, io::ErrorKind::PermissionDenied) => {
    ///             eprintln!("not allowed: {}", error.path().display());
    ///         }
    ///         _ => eprintln!("warning: {error}"),
    ///     }
    /// }
    /// assert_eq!(result.errors()[0].io_kind(), io::ErrorKind::NotFound);
    /// # Ok::<(), ferralk::WalkError>(())
    /// ```
    #[must_use]
    pub fn io_kind(&self) -> std::io::ErrorKind {
        self.source.kind()
    }
}

impl fmt::Display for WalkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The I/O error stays out of this message: it is `source()`, and a
        // reporter that walks the chain would otherwise print it twice.
        if self.path.as_os_str().is_empty() {
            // `Walker::new("")` reaches here; without the quotes the message
            // would name no path at all (`read_dir : No such file …`).
            write!(formatter, "{} \"\"", self.operation)
        } else {
            write!(formatter, "{} {}", self.operation, self.path.display())
        }
    }
}

impl Error for WalkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

/// What a [`Walker::visit`] visitor decides about one entry.
///
/// The visitor runs on the thread that produced the entry, so a caller with a
/// matcher of its own filters in parallel instead of over the returned list.
///
/// Every verdict other than `Keep` leaves the entry out of the result, and
/// they differ only in how much of the rest of the walk they cut: nothing
/// (`Skip`), the entry's own subtree (`Prune`), or everything (`Stop`). Each
/// means the same for a file as for a directory; a file has no subtree, so
/// `Prune` and `Skip` coincide for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verdict {
    /// Keep the entry in the result.
    Keep,
    /// Leave the entry out of the result. Traversal is unaffected: a directory
    /// is still descended into. Return [`Verdict::Prune`] to cut it off.
    Skip,
    /// Leave the entry out and end the walk, the way a cancellation request
    /// does. A caller that wants the entry which stopped the walk records it in
    /// the visitor, where the decision was made anyway.
    Stop,
    // Declared after `Stop`, so adding it left the implicit discriminants of
    // the existing variants unchanged.
    /// Leave the entry out of the result and do not walk below it: a
    /// directory is not opened, so nothing inside it is visited, returned, or
    /// reported as an error.
    ///
    /// This is [`Walker::exclude`] decided at run time, for a cut that no
    /// pattern expresses, the way `filter_entry` is used with `walkdir` or
    /// `ignore`. The visitor is asked only about entries the walk would
    /// return, so it can prune only a directory that passes the walk's
    /// filters: one no include selects, or any directory under
    /// [`WalkOptions::files_only`], is walked without being offered. A caller
    /// that wants the pruned directory itself in the result records it in the
    /// visitor, as for [`Verdict::Stop`].
    ///
    /// ```
    /// use ferralk::{Verdict, Walker};
    ///
    /// let root = std::env::temp_dir()
    ///     .join(format!("ferralk-doc-prune-{}", std::process::id()));
    /// for file in ["app/src/main.rs", "app/vendor/dep/lib.rs", "app/vendor/PRUNE"] {
    ///     let path = root.join(file);
    ///     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
    ///     std::fs::write(path, b"")?;
    /// }
    ///
    /// // Skip every directory that holds a `PRUNE` marker, whatever its name.
    /// let result = Walker::new(&root).visit(|entry| {
    ///     if entry.is_dir() && entry.path().join("PRUNE").exists() {
    ///         Verdict::Prune
    ///     } else {
    ///         Verdict::Keep
    ///     }
    /// })?;
    /// let mut kept = result
    ///     .entries()
    ///     .iter()
    ///     .map(|entry| entry.path().strip_prefix(&root).expect("below the root"))
    ///     .map(|path| path.to_string_lossy().replace('\\', "/"))
    ///     .collect::<Vec<_>>();
    /// kept.sort();
    /// assert_eq!(kept, ["app", "app/src", "app/src/main.rs"]);
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    Prune,
}

/// Completed entries and recoverable errors.
///
/// A walk that returned `Ok` has not necessarily succeeded. Under the default
/// [`ErrorPolicy::Collect`], every recoverable error is here in
/// [`errors`](WalkResult::errors) - even a root that does not exist, which
/// otherwise looks exactly like an empty tree. Check it:
///
/// ```no_run
/// use ferralk::Walker;
///
/// let result = Walker::new("workspace").include("**/*.rs")?.collect()?;
/// if let Some(error) = result.errors().first() {
///     return Err(format!("walk incomplete: {error}").into());
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// Iterating a `WalkResult`, owned or borrowed, yields every entry as `Ok`
/// and then every error as `Err`, the item type a [`WalkStream`] has, so a
/// `for` loop cannot pass over the errors unseen. [`entries`](Self::entries)
/// and [`into_parts`](Self::into_parts) take the entries alone, where the
/// errors are handled separately.
#[must_use = "a walk reports recoverable errors, even a root that cannot be read, only through `errors()`"]
#[derive(Debug)]
pub struct WalkResult {
    entries: Vec<WalkEntry>,
    errors: Vec<WalkError>,
    cancelled: bool,
}

impl WalkResult {
    /// Entries accepted by the include/exclude filters.
    #[must_use]
    pub fn entries(&self) -> &[WalkEntry] {
        &self.entries
    }

    /// Recoverable traversal failures retained by the configured error policy.
    #[must_use]
    pub fn errors(&self) -> &[WalkError] {
        &self.errors
    }

    /// Consumes the result and returns its two result channels.
    #[must_use]
    pub fn into_parts(self) -> (Vec<WalkEntry>, Vec<WalkError>) {
        (self.entries, self.errors)
    }

    /// Whether a cancellation request or a [`Verdict::Stop`] stopped traversal
    /// before completion.
    #[must_use]
    pub const fn was_cancelled(&self) -> bool {
        self.cancelled
    }
}

/// Every entry as `Ok`, then every error as `Err`.
///
/// The items are those of a [`WalkStream`], so code written for one reads a
/// collected walk too, and a loop has to say what an error means. The
/// entries come first, in the order [`WalkResult::entries`] holds them, sorted
/// if [`WalkOptions::sort`] asked for it; the errors follow in the order
/// [`WalkResult::errors`] holds them. [`WalkResult::was_cancelled`] is not an
/// item: read it before consuming the result.
///
/// ```
/// use std::{error::Error, path::PathBuf};
///
/// use ferralk::{WalkEntry, WalkError, WalkOptions, Walker};
///
/// # let root = std::env::temp_dir().join(format!("ferralk-doc-into-iter-{}", std::process::id()));
/// # std::fs::create_dir_all(root.join("src"))?;
/// # std::fs::write(root.join("src/lib.rs"), "")?;
/// let walker = Walker::new(&root).options(WalkOptions::default().files_only(true));
///
/// // Every path, or the first error.
/// let paths = walker
///     .clone()
///     .collect()?
///     .into_iter()
///     .map(|item| item.map(WalkEntry::into_path))
///     .collect::<Result<Vec<PathBuf>, WalkError>>()?;
/// assert_eq!(paths, [root.join("src").join("lib.rs")]);
///
/// // Every path, reporting each error and going on.
/// for item in walker.add_root(root.join("missing"))?.collect()? {
///     match item {
///         Ok(entry) => println!("{}", entry.relative_path().display()),
///         Err(error) => eprintln!("not walked: {error}"),
///     }
/// }
/// # std::fs::remove_dir_all(&root)?;
/// # Ok::<(), Box<dyn Error>>(())
/// ```
impl IntoIterator for WalkResult {
    type Item = Result<WalkEntry, WalkError>;
    type IntoIter = WalkResultIntoIter;

    fn into_iter(self) -> Self::IntoIter {
        WalkResultIntoIter {
            entries: self.entries.into_iter(),
            errors: self.errors.into_iter(),
        }
    }
}

/// Every entry as `Ok`, then every error as `Err`, borrowed.
///
/// The same order as the owned iteration: [`WalkResult::entries`], then
/// [`WalkResult::errors`].
///
/// ```
/// use std::error::Error;
///
/// use ferralk::{WalkOptions, Walker};
///
/// # let root = std::env::temp_dir().join(format!("ferralk-doc-iter-{}", std::process::id()));
/// # std::fs::create_dir_all(root.join("src"))?;
/// # std::fs::write(root.join("src/lib.rs"), "")?;
/// let result = Walker::new(&root)
///     .add_root(root.join("missing"))?
///     .options(WalkOptions::default().files_only(true))
///     .collect()?;
///
/// let (mut found, mut failed) = (0, 0);
/// for item in &result {
///     match item {
///         Ok(entry) => {
///             println!("{}", entry.relative_path().display());
///             found += 1;
///         }
///         Err(error) => {
///             eprintln!("not walked: {error}");
///             failed += 1;
///         }
///     }
/// }
/// assert_eq!((found, failed), (1, 1));
/// # std::fs::remove_dir_all(&root)?;
/// # Ok::<(), Box<dyn Error>>(())
/// ```
impl<'a> IntoIterator for &'a WalkResult {
    type Item = Result<&'a WalkEntry, &'a WalkError>;
    type IntoIter = WalkResultIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        WalkResultIter {
            entries: self.entries.iter(),
            errors: self.errors.iter(),
        }
    }
}

/// Owning iterator over a [`WalkResult`]: every entry as `Ok`, then every
/// error as `Err`.
///
/// Returned by `WalkResult::into_iter`, which a `for` loop over a
/// [`WalkResult`] calls. It knows how many items are left.
///
/// ```
/// use ferralk::Walker;
///
/// let missing = std::env::temp_dir().join("ferralk-doc-into-iter-missing-root");
/// let mut items = Walker::new(&missing).collect()?.into_iter();
/// assert_eq!(items.len(), 1);
/// let error = items.next().expect("one item").expect_err("the root is missing");
/// assert_eq!(error.path(), missing);
/// assert!(items.next().is_none());
/// # Ok::<(), ferralk::WalkError>(())
/// ```
#[must_use = "iterators are lazy and do nothing unless consumed"]
#[derive(Debug)]
pub struct WalkResultIntoIter {
    entries: std::vec::IntoIter<WalkEntry>,
    errors: std::vec::IntoIter<WalkError>,
}

impl Iterator for WalkResultIntoIter {
    type Item = Result<WalkEntry, WalkError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.entries.next() {
            Some(entry) => Some(Ok(entry)),
            None => self.errors.next().map(Err),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for WalkResultIntoIter {
    fn len(&self) -> usize {
        self.entries.len() + self.errors.len()
    }
}

impl std::iter::FusedIterator for WalkResultIntoIter {}

/// Borrowing iterator over a [`WalkResult`]: every entry as `Ok`, then every
/// error as `Err`.
///
/// Returned by `(&result).into_iter()`, which a `for` loop over `&result`
/// calls. It knows how many items are left, and iterator adapters work on it
/// as on any other:
///
/// ```
/// use ferralk::Walker;
///
/// let missing = std::env::temp_dir().join("ferralk-doc-iter-missing-root");
/// let result = Walker::new(&missing).collect()?;
/// assert_eq!((&result).into_iter().len(), 1);
/// let failed = (&result).into_iter().filter(Result::is_err).count();
/// assert_eq!(failed, result.errors().len());
/// # Ok::<(), ferralk::WalkError>(())
/// ```
#[must_use = "iterators are lazy and do nothing unless consumed"]
#[derive(Debug, Clone)]
pub struct WalkResultIter<'a> {
    entries: std::slice::Iter<'a, WalkEntry>,
    errors: std::slice::Iter<'a, WalkError>,
}

impl<'a> Iterator for WalkResultIter<'a> {
    type Item = Result<&'a WalkEntry, &'a WalkError>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.entries.next() {
            Some(entry) => Some(Ok(entry)),
            None => self.errors.next().map(Err),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for WalkResultIter<'_> {
    fn len(&self) -> usize {
        self.entries.len() + self.errors.len()
    }
}

impl std::iter::FusedIterator for WalkResultIter<'_> {}

/// A borrowed per-entry visitor, shared by every worker of one walk.
///
/// Behind a reference rather than a generic parameter: the walk already reaches
/// its filesystem through `&dyn DirectoryBackend`, and one indirect call per
/// entry is not measurable against a traversal made of syscalls.
pub(crate) type EntryVisitor<'a> = &'a (dyn Fn(&WalkEntry) -> Verdict + Sync + 'a);

/// The visitor [`Walker::collect`] runs: every entry survives.
#[cfg(test)]
pub(crate) fn keep_every_entry(_: &WalkEntry) -> Verdict {
    Verdict::Keep
}

/// One root of a walk, with the patterns as they read for it.
///
/// A relative pattern means the same thing under every root, but an absolute
/// one does not: `/repo/src/**` selects everything under a root of `/repo` and
/// nothing at all under a root of `/other`. Compiling per root is what lets one
/// pattern list serve several roots, and it is why the rewrite in
/// [`crate::absolute`] takes the root as an argument.
#[derive(Debug, Clone)]
struct RootPlan {
    path: PathBuf,
    // Cleared at each walk; its root task initializes it before scheduling children.
    filesystem: std::sync::OnceLock<u64>,
    /// Shared with every entry produced under this root, so an entry can name
    /// its root and find its root-relative part without each one owning a
    /// copy of the path.
    shared: Arc<SharedRoot>,
    /// Byte index at which the root-relative part of any path built under this
    /// root begins. See [`RootPlan::relative_start`].
    relative_start: usize,
    /// Shared between roots where the root does not change the compiled
    /// pattern, which is every relative pattern: a walk of several trees keeps
    /// one copy of each rather than one per root.
    includes: Vec<Arc<TraversalPattern>>,
    excludes: Vec<Arc<TraversalPattern>>,
    /// The includes' extension prefilters merged for this root, built when a
    /// walk starts. See [`FileFilter`].
    file_filter: FileFilter,
}

/// What the includes of one root say about a file from its name alone.
///
/// Asking each include in turn walked two nested lists per file, and once
/// names were filtered before their paths that was the largest per-entry
/// cost left (about 80 instructions per file for `**/*.{ts,tsx}`). The walk
/// merges every include's literal extensions once, so a file is turned away
/// by its last byte unless some suffix ends in it, and a candidate is
/// compared a word at a time.
#[derive(Debug, Clone, Default)]
enum FileFilter {
    /// Not built: ask each include, as before. A walker only reaches a walk
    /// through [`Walker::prepare_walk`], so this is the state of a builder.
    #[default]
    Unprepared,
    /// Some include accepts a file whatever its extension, or there is none.
    AcceptAll,
    /// A file is accepted only if its name ends in one of these. Shared with
    /// the listings of this root, which apply it while they are read.
    Suffixes(Arc<ExtensionSuffixes>),
}

#[derive(Debug, Clone)]
struct ExtensionSuffixes {
    suffixes: Vec<ExtensionSuffix>,
    /// Bit `b` is set when some suffix ends in byte `b`, in both cases for
    /// a suffix compared without case.
    last_bytes: [u64; 4],
    /// Common literal prefix when every active include pattern of the root has
    /// the exact shape `**/*.<ext>` (empty prefix) or `<prefix>/**/*.<ext>`
    /// (case-sensitive literal prefix without hidden components) and none is
    /// directory-only. For plain files inside `prefix` already accepted by the
    /// extension filter, this makes the full-path glob matcher redundant once
    /// ancestor visibility is known.
    exact_recursive_prefix: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ExtensionSuffix {
    /// The period and the extension, as [`ends_with_extension`] compares
    /// them.
    bytes: Vec<u8>,
    case_insensitive: bool,
    /// For a case-sensitive suffix of at most eight bytes: `bytes` placed at
    /// the end of a little-endian word, and the mask of those bytes.
    word: Option<(u64, u64)>,
}

impl FileFilter {
    fn for_includes(includes: &[Arc<TraversalPattern>]) -> Self {
        if includes.is_empty() {
            return Self::AcceptAll;
        }
        // An include that can never match adds nothing; if every one is such
        // an include, the empty list accepts no file, as the includes do.
        let mut suffixes = Vec::new();
        let mut exact_recursive_prefix: Option<&[u8]> = None;
        let mut exact_recursive_valid = true;
        let mut has_active = false;
        for pattern in includes {
            if pattern.never_matches {
                continue;
            }
            has_active = true;
            if exact_recursive_valid {
                match (
                    &exact_recursive_prefix,
                    pattern.exact_recursive_prefix.as_deref(),
                ) {
                    (None, Some(prefix)) => exact_recursive_prefix = Some(prefix),
                    (Some(existing), Some(prefix)) if *existing == prefix => {}
                    _ => {
                        exact_recursive_prefix = None;
                        exact_recursive_valid = false;
                    }
                }
            }
            let Some(extensions) = &pattern.extensions else {
                return Self::AcceptAll;
            };
            for extension in extensions {
                let mut bytes = Vec::with_capacity(extension.len() + 1);
                bytes.push(b'.');
                bytes.extend_from_slice(extension);
                let word = (bytes.len() <= 8 && !pattern.case_insensitive).then(|| {
                    let mut padded = [0_u8; 8];
                    padded[8 - bytes.len()..].copy_from_slice(&bytes);
                    let mask = u64::MAX << (8 * (8 - bytes.len()));
                    (u64::from_le_bytes(padded), mask)
                });
                suffixes.push(ExtensionSuffix {
                    bytes,
                    case_insensitive: pattern.case_insensitive,
                    word,
                });
            }
        }
        suffixes.sort_unstable();
        suffixes.dedup();
        let mut last_bytes = [0_u64; 4];
        for suffix in &suffixes {
            let last = *suffix.bytes.last().expect("a suffix holds its period");
            let mut mark = |byte: u8| last_bytes[usize::from(byte >> 6)] |= 1 << (byte & 63);
            mark(last);
            if suffix.case_insensitive {
                mark(last.to_ascii_lowercase());
                mark(last.to_ascii_uppercase());
            }
        }
        Self::Suffixes(Arc::new(ExtensionSuffixes {
            suffixes,
            last_bytes,
            exact_recursive_prefix: (has_active && exact_recursive_valid)
                .then(|| exact_recursive_prefix.map(ToOwned::to_owned))
                .flatten(),
        }))
    }

    #[inline]
    fn exact_recursive_prefix(&self) -> Option<&[u8]> {
        match self {
            Self::Suffixes(suffixes) => suffixes.exact_recursive_prefix.as_deref(),
            Self::Unprepared | Self::AcceptAll => None,
        }
    }
}

impl ExtensionSuffixes {
    /// The same answer as asking every include's `matches_extension`.
    fn accepts(&self, name: &[u8]) -> bool {
        let Some(&last) = name.last() else {
            return false;
        };
        if self.last_bytes[usize::from(last >> 6)] & (1 << (last & 63)) == 0 {
            return false;
        }
        // The name's last eight bytes as one word, when it has eight: a
        // suffix of up to eight bytes is then one masked comparison.
        let tail_word = name.last_chunk::<8>().map(|tail| u64::from_le_bytes(*tail));
        self.suffixes.iter().any(|suffix| {
            if let (Some(tail), Some((word, mask))) = (tail_word, suffix.word) {
                return tail & mask == word;
            }
            let Some(start) = name.len().checked_sub(suffix.bytes.len()) else {
                return false;
            };
            let tail = &name[start..];
            if suffix.case_insensitive {
                tail.eq_ignore_ascii_case(&suffix.bytes)
            } else {
                tail.iter()
                    .zip(&suffix.bytes)
                    .all(|(actual, expected)| actual == expected)
            }
        })
    }
}

/// Builder for a filesystem walk: its roots, include and exclude patterns,
/// and traversal policy.
#[derive(Debug, Clone)]
pub struct Walker {
    /// Never empty: [`Walker::new`] establishes the first one.
    roots: Vec<RootPlan>,
    /// Include patterns as the caller wrote them, kept so that a root added
    /// later can be given its own reading of each one.
    include_sources: Vec<Vec<u8>>,
    /// Exclude patterns, on the same terms.
    exclude_sources: Vec<Vec<u8>>,
    match_hidden: bool,
    case_insensitive: bool,
    options: WalkOptions,
    error_policy: ErrorPolicy,
    cancellation: Option<CancellationToken>,
    respect_git_ignore: bool,
    /// Explicit effective Git settings. `None` reads supported
    /// repository-local config; `Some` wins over it.
    git_ignore_case: Option<bool>,
    git_precompose_unicode: Option<bool>,
    wildcard_mode: WildcardMode,
    followed_links: Arc<std::sync::atomic::AtomicUsize>,
    /// The worker budget, or 0 for the default, which is resolved when a walk
    /// starts: probing the host costs a handful of system calls (CPU affinity
    /// and cgroup limits), which a walker built per small walk or given an
    /// explicit budget should not pay.
    threads: usize,
}

/// Hard ceiling for eagerly allocated worker slots. The scheduler still
/// starts helpers lazily, but every configured slot owns queues and scratch
/// buffers as soon as a walk widens.
const MAX_WORKERS: usize = 256;

impl RootPlan {
    /// Where the root-relative part of a walked path starts, in bytes.
    ///
    /// Every path the walk produces is the root with names pushed onto it, so
    /// the offset is the same for all of them and is worth deriving once
    /// instead of running `strip_prefix` — a component-by-component comparison
    /// — over every entry. Pushing a name is what settles the question: it is
    /// what inserts the separator, and it inserts none when the root already
    /// ends with one, is empty, or is a bare Windows drive such as `C:`.
    fn relative_start(root: &Path) -> usize {
        let mut probe = root.to_path_buf();
        probe.push("x");
        probe.as_os_str().as_encoded_bytes().len() - 1
    }

    /// A root with no patterns compiled for it yet.
    fn new(path: PathBuf) -> Self {
        let relative_start = Self::relative_start(&path);
        Self {
            relative_start,
            filesystem: std::sync::OnceLock::new(),
            shared: Arc::new(SharedRoot::new(path.clone(), relative_start)),
            path,
            includes: Vec::new(),
            excludes: Vec::new(),
            file_filter: FileFilter::Unprepared,
        }
    }
}

impl Walker {
    /// Starts a walk rooted at root.
    ///
    /// Further roots may be added with [`Walker::add_root`] or
    /// [`Walker::try_add_root`]. `root` must name
    /// a readable directory: a plain file produces a `read_dir` not-a-directory
    /// error and no entry for the file. A directory symlink supplied as the
    /// root is traversed regardless of [`WalkOptions::follow_symlinks`], which
    /// only controls symlinks discovered below the root.
    /// A relative root is resolved against the process's current directory
    /// when [`Walker::collect`], [`Walker::visit`] or [`Walker::stream`] starts;
    /// changing that directory after construction therefore changes which
    /// directory the walk opens.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            roots: vec![RootPlan::new(root.into())],
            include_sources: Vec::new(),
            exclude_sources: Vec::new(),
            match_hidden: false,
            case_insensitive: false,
            options: WalkOptions::default(),
            error_policy: ErrorPolicy::default(),
            cancellation: None,
            respect_git_ignore: false,
            git_ignore_case: None,
            git_precompose_unicode: None,
            wildcard_mode: WildcardMode::default(),
            followed_links: Arc::default(),
            threads: 0,
        }
    }

    /// Adds an OR-ed include pattern and returns the builder for consuming
    /// chains. No includes means every non-excluded entry is returned.
    ///
    /// Include and exclude patterns share one dialect, which
    /// [`PatternOptions::walker`] names: recursive `**`, braces and extglobs.
    /// For an include, [`Walker::match_hidden`] decides whether a wildcard
    /// covers a leading period; an exclude always covers one, as
    /// [`Walker::exclude`] describes. [`Walker::case_insensitive`] adds ASCII
    /// case folding to both. Compile a pattern with that preset, and
    /// `.match_hidden(true)` for an exclude, to check or match it the way the
    /// walker will.
    ///
    /// The pattern may be absolute. See [`Walker::exclude`] for what that
    /// means and when it is rejected.
    ///
    /// A leading `!` is not negation, as it is in fast-glob, globby or
    /// `.gitignore`: a pattern, or a brace alternative, that starts with `!`
    /// is rejected with a [`PatternError`] rather than compiled into a
    /// pattern that asks for a literal `!` and selects nothing. Pass what
    /// should be left out to [`Walker::exclude`] without the `!`. `!(x)` is
    /// the negated extglob and `\!` a literal `!`, both unchanged.
    ///
    /// ```
    /// use ferralk::Walker;
    ///
    /// // These select the same entries. The absolute spelling follows the
    /// // host's path syntax: `/repo` on Unix and `C:/repo` on Windows.
    /// let (root, absolute) = if cfg!(windows) {
    ///     ("C:/repo", "C:/repo/src/**/*.ts")
    /// } else {
    ///     ("/repo", "/repo/src/**/*.ts")
    /// };
    /// let written_relative = Walker::new(root).include("src/**/*.ts")?;
    /// let held_absolute = Walker::new(root).include(absolute)?;
    /// # Ok::<(), ferralk::ferralk_glob::PatternError>(())
    /// ```
    ///
    /// A relative pattern is anchored at the walk root: `src/**/*.rs` selects
    /// below the `src` directly inside the root, and `**/src/**/*.rs` below
    /// every `src`. Excludes read the same way; [`Walker::exclude`] shows the
    /// difference on a real tree.
    ///
    /// For a caller-supplied list that may contain invalid patterns, use
    /// [`Walker::try_include`] instead. It borrows the builder, so rejecting a
    /// pattern leaves the caller's configured walker available for the next
    /// pattern.
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] when the pattern is invalid, or has one of
    /// the shapes [`Walker::exclude`] lists as rejected, for any configured
    /// root.
    pub fn include(mut self, pattern: impl AsRef<[u8]>) -> Result<Self, PatternError> {
        self.try_include(pattern)?;
        Ok(self)
    }

    /// Adds an OR-ed include pattern without consuming the builder.
    ///
    /// This is the borrowed counterpart to [`Walker::include`]. It is useful
    /// when applying a user-supplied pattern list: an invalid pattern returns
    /// its [`PatternError`] and leaves this walker unchanged, so later entries
    /// can still be considered. A valid pattern has the same semantics as
    /// [`Walker::include`] and composes with every root and matcher mode
    /// already configured on this walker.
    ///
    /// ```no_run
    /// use ferralk::Walker;
    ///
    /// let mut walker = Walker::new("workspace");
    /// for pattern in ["src/**/*.rs", "[a", "tests/**/*.rs"] {
    ///     if let Err(error) = walker.try_include(pattern) {
    ///         eprintln!("skipping {pattern:?}: {error}");
    ///     }
    /// }
    ///
    /// // The two valid patterns remain configured despite the rejected `[a`.
    /// let result = walker.collect()?;
    /// # let _ = result;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] when the pattern is invalid, or has one of
    /// the shapes [`Walker::exclude`] lists as rejected, for any configured
    /// root.
    pub fn try_include(&mut self, pattern: impl AsRef<[u8]>) -> Result<&mut Self, PatternError> {
        let pattern = pattern.as_ref();
        // Compiled for every root before any of them is changed, so a pattern
        // one root rejects leaves the walker as it was rather than half updated.
        let compiled = self.compile_for_every_root(pattern, self.include_options())?;
        for (root, pattern) in self.roots.iter_mut().zip(compiled) {
            root.includes.push(pattern);
        }
        self.include_sources.push(pattern.to_vec());
        Ok(self)
    }

    /// Adds an OR-ed exclude pattern. A matching directory is not emitted and
    /// is pruned only when no include can select a descendant.
    ///
    /// Like an include, an exclude that starts with `!` is rejected: there is
    /// no negation to re-admit what another exclude matched. See
    /// [`Walker::include`].
    ///
    /// # Hidden entries
    ///
    /// An exclude applies in every directory the walk enters, hidden ones
    /// included, the way a `.gitignore` line does: its wildcards, `**`
    /// included, cover a leading period whatever [`Walker::match_hidden`]
    /// says. `**/node_modules/**` therefore also removes
    /// `.cache/node_modules/a.ts`, and `*.log` removes `.debug.log` as well as
    /// `debug.log`. [`Walker::match_hidden`] governs only what an include
    /// selects, so an exclude never makes a walk select more; to keep hidden
    /// entries out of the walk entirely, use [`WalkOptions::skip_hidden`].
    ///
    /// # Patterns are relative to the root
    ///
    /// A relative pattern is anchored at the walk root. It is not matched at
    /// any depth, the way a slash-free `.gitignore` line is: `target/**`
    /// prunes only the `target` directly below the root, and so does a bare
    /// `target`, while a `target` further down is walked as usual. Write
    /// `**/target/**` to prune one at any depth. (Rules that
    /// [`Walker::respect_git_ignore`] reads from ignore files keep Git's own
    /// anchoring; this is about the patterns passed here.)
    ///
    /// ```
    /// use ferralk::{WalkEntry, WalkOptions, Walker};
    ///
    /// let root = std::env::temp_dir()
    ///     .join(format!("ferralk-doc-exclude-{}", std::process::id()));
    /// for dir in ["target", "crates/app/target"] {
    ///     std::fs::create_dir_all(root.join(dir))?;
    ///     std::fs::write(root.join(dir).join("out.bin"), b"")?;
    /// }
    /// let relative = |entry: &WalkEntry| {
    ///     let path = entry.path().strip_prefix(&root).expect("entry below the root");
    ///     path.to_string_lossy().replace('\\', "/")
    /// };
    /// let files_left_by = |exclude: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
    ///     let result = Walker::new(&root)
    ///         .exclude(exclude)?
    ///         .options(WalkOptions::default().files_only(true))
    ///         .collect()?;
    ///     assert!(result.errors().is_empty());
    ///     Ok(result.entries().iter().map(relative).collect())
    /// };
    ///
    /// // Root-relative: only the top-level `target` is pruned.
    /// assert_eq!(files_left_by("target/**")?, ["crates/app/target/out.bin"]);
    /// assert_eq!(files_left_by("target")?, ["crates/app/target/out.bin"]);
    /// // Every `target`, at any depth.
    /// assert!(files_left_by("**/target/**")?.is_empty());
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Absolute patterns
    ///
    /// A pattern that starts at a filesystem root is understood as naming
    /// absolute paths, and the walk root is removed from it so that it selects
    /// the same entries a caller would have written by hand. This is detected
    /// rather than requested, because a caller holding a mixed list of patterns
    /// would otherwise have to sort them itself - which is the arithmetic this
    /// exists to remove. What counts as absolute is the platform's own rule:
    /// a leading `/` on Unix, a drive letter or a UNC share on Windows, where a
    /// single leading separator is drive-relative and so is compiled as a
    /// walker pattern rather than treated as absolute.
    ///
    /// A pattern that names paths outside the walk root selects nothing, which
    /// is what it would have selected had it been matched against absolute
    /// paths. It is not an error: a caller filtering one list across several
    /// roots expects the patterns meant for other roots to fall away here.
    ///
    /// Three shapes are rejected with a [`PatternError`], because guessing at
    /// them would silently select the wrong entries:
    ///
    /// - a wildcard at or above the walk root (`/*/x.ts`, `/**/*.ts`, or
    ///   `/repo*/x.ts` for a root of `/repo`), which may or may not cover the
    ///   root and cannot be decided without matching. Write the part below the
    ///   root instead: `**/*.ts` selects everything under it. A root whose own
    ///   name contains pattern syntax is spelled with that syntax escaped, so
    ///   `/work/a\[1\]/**` rewrites to `**` for a root of `/work/a[1]`; any
    ///   other escape at or above the root is rejected like a wildcard.
    /// - a `..` component, which is not resolved here. Folding it away
    ///   lexically is wrong across a symlink, and resolving it properly would
    ///   mean touching the filesystem to compile a pattern. The same holds
    ///   for a walk root with a `..` component: it rejects every absolute
    ///   pattern, including one about a different tree, while relative
    ///   patterns work under it as usual.
    /// - a pattern naming the walk root itself, which selects nothing because
    ///   the walk emits what is inside the root. Add `/**`.
    ///
    /// Separators, repeated or trailing, and `.` components are ignored on
    /// both sides, so `/repo//src/*.ts` against a root of `/repo/` rewrites the
    /// same as the tidy spelling. Below the root they are not: `src//*.ts` has
    /// an empty component and is rejected, like `src/./main.rs`.
    ///
    /// # Patterns are written with `/`
    ///
    /// On every platform, per ADR-0005: `\` is the escape character, not a
    /// separator, so a pattern built by joining `PathBuf`s on Windows asks for
    /// each separator's next byte literally and matches nothing. On Windows
    /// such a pattern is rejected rather than left to fail silently, but only
    /// where the plain text of the pattern demands a byte Windows forbids in a
    /// name - `C:\repo\**`, `src\*.ts`, `\\server\share`. Escaping an
    /// ordinary byte is legal, so `a\b\c` selects a file named `abc`; and
    /// inside a group the escape is one member among several, so `[a\*]` and
    /// `{a,\*}` still select `a`. Build the pattern as a pattern and let
    /// [`Walker::new`] hold the path.
    ///
    /// ```
    /// use ferralk::Walker;
    ///
    /// // Both of these are about Unix spelling, where a leading `/` is what
    /// // makes a path absolute.
    /// if cfg!(unix) {
    ///     // Selects nothing: the pattern is about a different tree.
    ///     let elsewhere = Walker::new("/repo").exclude("/other/**").unwrap();
    ///
    ///     // Rejected: the wildcard sits above the root.
    ///     assert!(Walker::new("/repo").exclude("/**/*.tmp").is_err());
    /// }
    /// ```
    ///
    /// For a caller-supplied list that may contain invalid patterns, use
    /// [`Walker::try_exclude`] instead. It preserves the configured builder
    /// when a pattern is rejected.
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] when the pattern is invalid, or has one of
    /// the shapes [`Walker::exclude`] lists as rejected, for any configured
    /// root.
    pub fn exclude(mut self, pattern: impl AsRef<[u8]>) -> Result<Self, PatternError> {
        self.try_exclude(pattern)?;
        Ok(self)
    }

    /// Adds an OR-ed exclude pattern without consuming the builder.
    ///
    /// This is the borrowed counterpart to [`Walker::exclude`]. It has the
    /// same all-or-nothing compilation rule as [`Walker::try_include`]: a
    /// rejected pattern leaves every root and previously configured filter
    /// unchanged, while a valid one composes with them.
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] when the pattern is invalid, or has one of
    /// the shapes [`Walker::exclude`] lists as rejected, for any configured
    /// root.
    pub fn try_exclude(&mut self, pattern: impl AsRef<[u8]>) -> Result<&mut Self, PatternError> {
        let pattern = pattern.as_ref();
        let compiled = self.compile_for_every_root(pattern, self.exclude_options())?;
        for (root, pattern) in self.roots.iter_mut().zip(compiled) {
            root.excludes.push(pattern);
        }
        self.exclude_sources.push(pattern.to_vec());
        Ok(self)
    }

    /// Adds another root to the same walk.
    ///
    /// One walker, one thread pool, several trees: the roots become the walk's
    /// initial directories and share the scheduler and helper-spawn floor. Each
    /// root starts with its own ancestor-chain guard, so following symlinks still
    /// preserves the same concatenation semantics as separate walks. A caller
    /// with several source trees no longer pays pool startup per tree.
    ///
    /// # Semantics
    ///
    /// - **Patterns are per root.** Include and exclude patterns stay
    ///   root-relative and are applied under every root, so `src/**/*.ts`
    ///   selects that subtree of each. An absolute pattern is rewritten for
    ///   each root separately, which means a pattern naming one root's tree
    ///   selects nothing under the others - the reading
    ///   [`Walker::exclude`] describes, and the reason it treats an
    ///   out-of-root pattern as a verdict rather than an error.
    /// - **`depth` and [`WalkEntry::root`] are relative to the root the entry
    ///   came from**, so a walk of several trees says the same thing about each
    ///   entry that a walk of that one tree would.
    /// - **Overlapping roots deliver their overlap more than once.** Adding
    ///   `/a` and `/a/b` yields everything under `/a/b` twice, because a
    ///   multi-root walk is defined as the concatenation of the single-root
    ///   walks. Suppressing that would need the identity of every directory, a
    ///   `stat` per directory that only the symlink-following mode pays today,
    ///   and would make adding a root able to remove entries. A caller who
    ///   wants each path once passes roots that do not contain one another.
    /// - **A root that cannot be read is an ordinary walk error** for that
    ///   root's path, and the other roots are still walked, subject to
    ///   [`ErrorPolicy`]. Even [`ErrorPolicy::Skip`] reports that root error,
    ///   because a caller-supplied root must not be indistinguishable from an
    ///   empty tree.
    ///
    /// The order roots are visited in is not part of the contract, any more
    /// than the order of entries within one root is: the scheduler hands the
    /// initial tasks out like any others. `WalkOptions::sort(true)` is what
    /// orders a result.
    ///
    /// # Errors
    ///
    /// Returns the error an already-added absolute pattern produces when it is
    /// rewritten for this root - the same rejections [`Walker::exclude`] lists.
    /// Builder order does not matter: adding the root first and the pattern
    /// second reports the same error from [`Walker::include`] instead.
    ///
    /// ```
    /// use ferralk::Walker;
    ///
    /// let walker = Walker::new("crates")
    ///     .add_root("tools")?
    ///     .include("**/*.rs")?;
    /// # Ok::<(), ferralk::ferralk_glob::PatternError>(())
    /// ```
    pub fn add_root(mut self, root: impl Into<PathBuf>) -> Result<Self, PatternError> {
        self.try_add_root(root)?;
        Ok(self)
    }

    /// Adds another root without consuming the builder.
    ///
    /// This is the borrowed counterpart to [`Walker::add_root`]. It is useful
    /// when applying a caller-supplied root list: if an already-added absolute
    /// pattern cannot be rewritten for one root, this method returns its
    /// [`PatternError`] and leaves the configured walker unchanged, so later
    /// roots can still be considered. A valid root has the same semantics as
    /// [`Walker::add_root`].
    ///
    /// ```no_run
    /// use ferralk::Walker;
    ///
    /// let mut walker = Walker::new("workspace");
    /// for root in ["generated", "vendor"] {
    ///     if let Err(error) = walker.try_add_root(root) {
    ///         eprintln!("skipping {root:?}: {error}");
    ///     }
    /// }
    ///
    /// let result = walker.collect()?;
    /// # let _ = result;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns a [`PatternError`] when an absolute include or exclude pattern
    /// already configured cannot be rewritten for the new root.
    pub fn try_add_root(&mut self, root: impl Into<PathBuf>) -> Result<&mut Self, PatternError> {
        let mut plan = RootPlan::new(root.into());
        // A relative pattern compiles the same under every root, so the new
        // root shares the first root's copy.
        self.compile_sources_for(
            &mut plan,
            self.include_options(),
            self.exclude_options(),
            Some(&self.roots[0]),
        )?;
        self.roots.push(plan);
        Ok(self)
    }

    /// Adds several roots, in order.
    ///
    /// # Errors
    ///
    /// The failures [`Walker::add_root`] reports, for the first root that
    /// produces one.
    pub fn add_roots<P: Into<PathBuf>>(
        mut self,
        roots: impl IntoIterator<Item = P>,
    ) -> Result<Self, PatternError> {
        for root in roots {
            self = self.add_root(root)?;
        }
        Ok(self)
    }

    /// The roots this walk starts from, in the order they were added.
    pub fn roots(&self) -> impl ExactSizeIterator<Item = &Path> {
        self.roots.iter().map(|root| root.path.as_path())
    }

    /// Compiles every configured include and exclude for `plan`, which must
    /// hold no patterns yet, or reports the first rejection.
    ///
    /// `shared` is a root already compiled under the same options. The root
    /// does not change a relative pattern, so `plan` takes that root's copy of
    /// each one instead of compiling its own.
    fn compile_sources_for(
        &self,
        plan: &mut RootPlan,
        include_options: PatternOptions,
        exclude_options: PatternOptions,
        shared: Option<&RootPlan>,
    ) -> Result<(), PatternError> {
        let root_bytes = glob_path_bytes(&plan.path);
        for (index, source) in self.include_sources.iter().enumerate() {
            plan.includes.push(share_or_compile_for_root(
                source,
                root_bytes.as_ref(),
                include_options,
                shared.map(|shared| &shared.includes[index]),
            )?);
        }
        for (index, source) in self.exclude_sources.iter().enumerate() {
            plan.excludes.push(share_or_compile_for_root(
                source,
                root_bytes.as_ref(),
                exclude_options,
                shared.map(|shared| &shared.excludes[index]),
            )?);
        }
        Ok(())
    }

    /// The dialect this walker compiles its includes in.
    fn include_options(&self) -> PatternOptions {
        traversal_pattern_options(self.match_hidden).case_insensitive(self.case_insensitive)
    }

    /// The dialect this walker compiles its excludes in.
    fn exclude_options(&self) -> PatternOptions {
        exclude_pattern_options().case_insensitive(self.case_insensitive)
    }

    /// Compiles one pattern once per root, or reports the first rejection.
    fn compile_for_every_root(
        &self,
        pattern: &[u8],
        options: PatternOptions,
    ) -> Result<Vec<Arc<TraversalPattern>>, PatternError> {
        if absolute::is_relative(pattern, absolute::Syntax::NATIVE) {
            // The root does not change a relative pattern, so every root
            // shares one compile, and a pattern one root rejects every root
            // rejects.
            let compiled = Arc::new(compile_for_root(
                pattern,
                glob_path_bytes(&self.roots[0].path).as_ref(),
                options,
            )?);
            return Ok(vec![compiled; self.roots.len()]);
        }
        self.roots
            .iter()
            .map(|root| {
                compile_for_root(pattern, glob_path_bytes(&root.path).as_ref(), options)
                    .map(Arc::new)
            })
            .collect()
    }

    /// Lets an ordinary wildcard in an include cover a leading period, so
    /// `**/*.ts` also reaches `.react-router/routes.ts`. Off by default, per
    /// ADR-0011.
    ///
    /// `**` counts as a wildcard here too: without this switch it does not
    /// descend into a hidden directory, so `**/*.ts` misses both `.env.ts` and
    /// everything below `.cache/`.
    ///
    /// The switch is matcher semantics for include patterns only. Excludes
    /// cover a leading period with either setting, so they apply inside
    /// hidden directories the way `.gitignore` lines do:
    /// `exclude("**/node_modules/**")` removes `.cache/node_modules/a.ts`
    /// whether this switch is on or off; see [`Walker::exclude`]. It is not
    /// [`WalkOptions::skip_hidden`], which drops hidden entries from the
    /// traversal before any pattern sees them; a literal `.cache/**` selects
    /// a hidden path with either setting, because a literal period is not a
    /// wildcard.
    ///
    /// Builder order does not matter: includes added before this call are
    /// recompiled under the new setting.
    #[must_use]
    pub fn match_hidden(mut self, enabled: bool) -> Self {
        if self.match_hidden == enabled {
            return self;
        }
        self.match_hidden = enabled;
        let options = self.include_options();
        // A pattern the roots share is a relative one, which every root holds
        // at the same index as the first: it is recompiled once and stays
        // shared.
        let mut first_root: Vec<(Arc<TraversalPattern>, Arc<TraversalPattern>)> =
            Vec::with_capacity(self.include_sources.len());
        for (root_index, root) in self.roots.iter_mut().enumerate() {
            for (index, pattern) in root.includes.iter_mut().enumerate() {
                if let Some((previous, fresh)) = first_root.get(index)
                    && root_index > 0
                    && Arc::ptr_eq(previous, pattern)
                {
                    *pattern = Arc::clone(fresh);
                    continue;
                }
                let fresh = Arc::new(pattern.recompiled(options));
                let previous = std::mem::replace(pattern, Arc::clone(&fresh));
                if root_index == 0 {
                    first_root.push((previous, fresh));
                }
            }
        }
        self
    }

    /// Matches includes and excludes with ASCII case folding, so `**/*.RS`
    /// selects `src/main.rs` and `src/**` walks into `SRC/`. Off by default:
    /// matching is case-sensitive on every platform, whatever the filesystem
    /// does with names, so that one walker selects the same entries
    /// everywhere.
    ///
    /// This is [`PatternOptions::case_insensitive`] for the walker: its
    /// patterns are compiled in [`PatternOptions::walker`] with that switch
    /// added, so a pattern compiled that way checks or matches like the
    /// walker. Folding is ASCII-only, as there: `É` and `é` stay different
    /// bytes.
    ///
    /// The switch applies to what the patterns select and to everything the
    /// walker derives from them: a folded literal prefix still prunes, so
    /// `include("src/**")` opens `SRC/` and `Src/` and nothing else, and an
    /// exclude such as `**/NODE_MODULES/**` closes `node_modules` unopened.
    /// Two things stay as they are:
    ///
    /// - The walk root of an absolute pattern is compared as spelled. The
    ///   root is a real path, not a pattern, so `/Repo/src/**` names a
    ///   different tree from a root of `/repo` and selects nothing under it;
    ///   only the part below the root folds. See [`Walker::exclude`].
    /// - Ignore files read under [`Walker::respect_git_ignore`] keep Git's
    ///   rule, which [`Walker::git_ignore_case`] and the repository's
    ///   `core.ignoreCase` decide.
    ///
    /// Builder order does not matter: includes and excludes added before this
    /// call are recompiled under the new setting.
    ///
    /// ```
    /// use ferralk::{WalkOptions, Walker};
    ///
    /// let root = std::env::temp_dir()
    ///     .join(format!("ferralk-doc-case-{}", std::process::id()));
    /// for file in ["SRC/Main.RS", "SRC/notes.txt", "docs/guide.rs"] {
    ///     let path = root.join(file);
    ///     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
    ///     std::fs::write(path, b"")?;
    /// }
    ///
    /// let result = Walker::new(&root)
    ///     .include("src/**/*.rs")?
    ///     .case_insensitive(true)?
    ///     .options(WalkOptions::default().files_only(true))
    ///     .collect()?;
    /// let selected = result
    ///     .entries()
    ///     .iter()
    ///     .map(|entry| entry.path().strip_prefix(&root).expect("below the root"))
    ///     .map(|path| path.to_string_lossy().replace('\\', "/"))
    ///     .collect::<Vec<_>>();
    /// assert_eq!(selected, ["SRC/Main.RS"]);
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the [`PatternError`] of a pattern already configured that
    /// cannot be compiled under the new setting, and leaves the walker
    /// unchanged. Folding changes no syntax, so the only such error is the
    /// compiled-size limit, which a pattern can reach under one setting and
    /// not the other. Setting the switch before adding patterns reports the
    /// same error from [`Walker::include`] or [`Walker::exclude`] instead.
    pub fn case_insensitive(mut self, enabled: bool) -> Result<Self, PatternError> {
        if self.case_insensitive == enabled {
            return Ok(self);
        }
        let include_options =
            traversal_pattern_options(self.match_hidden).case_insensitive(enabled);
        let exclude_options = exclude_pattern_options().case_insensitive(enabled);
        // Every root is compiled before any of them is replaced, so a pattern
        // that fails leaves the walker as it was rather than half folded.
        // Every root after the first shares that root's relative patterns.
        let mut roots: Vec<RootPlan> = Vec::with_capacity(self.roots.len());
        for root in &self.roots {
            let mut plan = RootPlan::new(root.path.clone());
            self.compile_sources_for(&mut plan, include_options, exclude_options, roots.first())?;
            roots.push(plan);
        }
        self.roots = roots;
        self.case_insensitive = enabled;
        Ok(self)
    }

    /// Chooses how far an ordinary wildcard reaches.
    ///
    /// The default, [`WildcardMode::ComponentScoped`], keeps `*`, `?` and
    /// character classes inside one path component, so `*.ts` selects a file in
    /// the walk root and `src/*.ts` one directly inside `src`.
    ///
    /// [`WildcardMode::SeparatorCrossing`] lets them span separators, which is
    /// how `globset` reads a pattern that was not configured otherwise. Under
    /// it `*.ts` also selects `src/deep/main.ts`. Patterns carried over from
    /// `globset` keep their meaning here instead of quietly selecting less;
    /// patterns from fast-glob or globby already keep `*` in one component and
    /// need the default. See the migration table in the compatibility guide.
    ///
    /// The mode applies to includes and excludes alike, and builder order does
    /// not matter.
    ///
    /// ```
    /// use ferralk::{WildcardMode, Walker};
    ///
    /// let walker = Walker::new(".")
    ///     .wildcard_mode(WildcardMode::SeparatorCrossing)
    ///     .include("*.ts")?;
    /// # Ok::<(), ferralk::ferralk_glob::PatternError>(())
    /// ```
    #[must_use]
    pub const fn wildcard_mode(mut self, mode: WildcardMode) -> Self {
        self.wildcard_mode = mode;
        self
    }

    /// Replaces **all** traversal options with `options`; it does not merge.
    ///
    /// A [`WalkOptions`] value cannot tell a switch left at its default from
    /// one set to `false`, so every call overwrites the whole set, and a second
    /// call discards everything the first one chose. Build one value and pass
    /// it once:
    ///
    /// ```
    /// use ferralk::{WalkOptions, Walker};
    ///
    /// let walker = Walker::new(".")
    ///     .options(WalkOptions::default().files_only(true).sort(true));
    ///
    /// // Not this: the second call resets `files_only` to `false`.
    /// let wrong = Walker::new(".")
    ///     .options(WalkOptions::default().files_only(true))
    ///     .options(WalkOptions::default().sort(true));
    /// # let _ = (walker, wrong);
    /// ```
    #[must_use]
    pub const fn options(mut self, options: WalkOptions) -> Self {
        self.options = options;
        self
    }

    /// Chooses the recoverable error policy.
    #[must_use]
    pub const fn error_policy(mut self, error_policy: ErrorPolicy) -> Self {
        self.error_policy = error_policy;
        self
    }

    /// Associates an externally owned cooperative cancellation handle.
    #[must_use]
    pub fn cancellation(mut self, cancellation: CancellationToken) -> Self {
        self.cancellation = Some(cancellation);
        self
    }

    /// Applies `.gitignore` rules plus zlob-compatible `.ignore` supplements.
    ///
    /// Which files are read:
    ///
    /// - `.gitignore` and `.ignore` in the walk root and in every directory
    ///   below it, whether or not the root is inside a Git repository. Unlike
    ///   the `ignore` crate, no repository is required for these.
    /// - When a repository is found, by looking for `.git` in the root and
    ///   each parent directory up to the filesystem root: its
    ///   `.git/info/exclude`, and the `.gitignore` and `.ignore` files in the
    ///   directories from the repository root down to the walk root's parent.
    ///   A subtree walk therefore sees the rules `git` would apply to it.
    ///
    /// Git's global excludes file (`core.excludesFile`) and system or global
    /// configuration are not read. The rule closest to an entry decides, as
    /// in Git.
    ///
    /// An explicitly supplied walk root is entered even when an inherited
    /// rule ignores that directory itself, matching ripgrep's explicit-root
    /// behavior. Inherited rules still filter entries below that root.
    #[must_use]
    pub const fn respect_git_ignore(mut self, enabled: bool) -> Self {
        self.respect_git_ignore = enabled;
        self
    }

    /// Overrides the repository-local `core.ignoreCase` value used by
    /// [`Walker::respect_git_ignore`].
    ///
    /// Git sets this value when `git init` or `git clone` probes a
    /// case-insensitive filesystem. When enabled, Ferralk mirrors Git's
    /// ASCII-only ignore-rule case folding. The override takes precedence over
    /// the repository's local config and is useful when Git's effective value
    /// comes from a global config, include, or environment that Ferralk does
    /// not read.
    #[must_use]
    pub const fn git_ignore_case(mut self, enabled: bool) -> Self {
        self.git_ignore_case = Some(enabled);
        self
    }

    /// Clears an explicit [`Walker::git_ignore_case`] override.
    ///
    /// Subsequent Git-ignore walks resume detection from each repository's
    /// local config. This is useful for a reusable builder whose caller first
    /// supplied Git's effective value and then wants its normal local-config
    /// behavior back.
    #[must_use]
    pub const fn clear_git_ignore_case(mut self) -> Self {
        self.git_ignore_case = None;
        self
    }

    /// Overrides the repository-local `core.precomposeUnicode` value used by
    /// [`Walker::respect_git_ignore`].
    ///
    /// Git implements this filesystem adaptation only on macOS. There, an
    /// enabled value converts valid UTF-8 candidate path components to NFC
    /// before ignore matching; invalid bytes remain byte-exact. On other
    /// platforms this method is retained for portable builder code but has no
    /// effect, matching Git's platform applicability. The override takes
    /// precedence over repository-local config.
    #[must_use]
    pub const fn git_precompose_unicode(mut self, enabled: bool) -> Self {
        self.git_precompose_unicode = Some(enabled);
        self
    }

    /// Clears an explicit [`Walker::git_precompose_unicode`] override.
    ///
    /// Subsequent Git-ignore walks resume detection from each repository's
    /// local config. On non-macOS platforms this retains Git's no-op
    /// applicability for this setting.
    #[must_use]
    pub const fn clear_git_precompose_unicode(mut self) -> Self {
        self.git_precompose_unicode = None;
        self
    }

    /// Limits `collect()`, `visit()` and `stream_parallel()` to this many
    /// workers. Values are clamped to `1..=256`; `stream()` remains
    /// single-threaded and walks on the thread that iterates it. The upper bound caps the queues, scratch buffers, and
    /// potential operating-system threads one walk can reserve. It is a
    /// ceiling, not a promise: a helper the operating system refuses to start
    /// leaves the walk to the workers already running, see
    /// [`Walker::collect`].
    ///
    /// An explicit budget is used as asked. The default is not
    /// `available_parallelism` on every host: a warm walk is filesystem
    /// metadata work rather than CPU work, and on Apple Silicon the kernel
    /// serves that work fastest when the workers stay inside one performance
    /// cluster, so that is what the default asks for there. `docs/benchmark-evidence.md`
    /// carries the measurement and the one shape that wants more workers than
    /// the default picks: a walk whose per-entry matching cost dwarfs its
    /// filesystem cost, which should name its own budget.
    #[must_use]
    pub const fn threads(mut self, threads: usize) -> Self {
        self.threads = if threads == 0 {
            1
        } else if threads > MAX_WORKERS {
            MAX_WORKERS
        } else {
            threads
        };
        self
    }

    /// Runs the selected filesystem backend to completion, using the configured workers.
    ///
    /// A panic inside a worker stops the sibling workers and is resumed on the
    /// calling thread after they have been joined.
    ///
    /// Helpers are an optimization. A helper thread the operating system
    /// refuses to start, because the process is at its thread or memory
    /// limit, does not fail the walk: the pool stays at the workers already
    /// running, the calling thread included, and the refusal is a recoverable
    /// `spawn_worker` error on the first root. It is returned in
    /// [`WalkResult::errors`] under [`ErrorPolicy::Collect`], dropped under
    /// [`ErrorPolicy::Skip`], and ends the walk under [`ErrorPolicy::Abort`].
    ///
    /// # Errors
    ///
    /// Returns a [`WalkError`] only under [`ErrorPolicy::Abort`], for the first
    /// recoverable error the walk meets. Under the default
    /// [`ErrorPolicy::Collect`] every such error, including a root that does
    /// not exist or cannot be read, is returned in [`WalkResult::errors`]
    /// next to the entries, and `collect` itself returns `Ok`. Check
    /// `errors()` when a missing root must not pass for an empty tree.
    pub fn collect(self) -> Result<WalkResult, WalkError> {
        self.collect_with(&SystemBackend)
    }

    /// Runs the walk to completion and returns a [`WalkBatch`] whose entries
    /// borrow directly from batch-owned path chunks.
    ///
    /// Compared with [`Walker::collect`], `collect_batch` skips per-entry `Arc`
    /// reference counting, `WalkEntry` materialization, and post-walk shard
    /// merging. Reach for it when you iterate, count, or filter matches within
    /// the lifetime of the batch (or call [`WalkEntryRef::to_owned`] only on
    /// entries you keep).
    ///
    /// Cancellation, [`ErrorPolicy`], sorting, and panic propagation behave
    /// identically to [`Walker::collect`].
    ///
    /// ```
    /// use ferralk::{WalkOptions, Walker};
    ///
    /// # let root = std::env::temp_dir().join(format!("ferralk-doc-collect-batch-{}", std::process::id()));
    /// # let _ = std::fs::remove_dir_all(&root);
    /// # std::fs::create_dir_all(root.join("src"))?;
    /// # std::fs::write(root.join("src/lib.rs"), "")?;
    /// let batch = Walker::new(&root)
    ///     .include("**/*.rs")?
    ///     .options(WalkOptions::default().files_only(true))
    ///     .collect_batch()?;
    /// assert_eq!(batch.len(), 1);
    /// let entry = batch.entries().next().expect("one matching file");
    /// assert_eq!(entry.relative_path(), std::path::Path::new("src/lib.rs"));
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// The same failures [`Walker::collect`] reports.
    pub fn collect_batch(self) -> Result<WalkBatch, WalkError> {
        self.collect_batch_with(&SystemBackend)
    }

    /// Runs the walk and asks `visitor` about every entry, on the worker that
    /// produced it.
    ///
    /// This is [`Walker::collect`] with a filter that runs in parallel. A
    /// caller whose predicate is not expressible as a ferralk glob — another
    /// glob engine, a content check, a lookup — otherwise pays a
    /// single-threaded pass over every entry after the walk, which is enough to
    /// cancel out the threads the walk just used.
    ///
    /// The visitor is shared rather than cloned per worker, so it takes `&self`
    /// and must be `Sync`. Per-worker state belongs in a thread-local, which is
    /// how ferralk's own matcher keeps its scratch buffers.
    ///
    /// Cancellation, the error policy, panic propagation and sorting behave
    /// exactly as they do for [`Walker::collect`]; only which entries survive
    /// differs, and what is walked once the visitor cuts it short: a
    /// [`Verdict::Prune`] leaves a directory unopened, and a
    /// [`Verdict::Stop`] ends the walk and is reported by
    /// [`WalkResult::was_cancelled`]. The visitor is asked about a directory
    /// before anything inside it, which is what lets it prune; beyond that,
    /// the order in which it sees entries is not specified.
    ///
    /// ```no_run
    /// use ferralk::{Verdict, Walker};
    ///
    /// let result = Walker::new(".")
    ///     .threads(4)
    ///     .visit(|entry| {
    ///         if entry.path().extension().is_some_and(|kind| kind == "rs") {
    ///             Verdict::Keep
    ///         } else {
    ///             Verdict::Skip
    ///         }
    ///     })?;
    /// # Ok::<(), ferralk::WalkError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// The same failures [`Walker::collect`] reports.
    pub fn visit<V>(self, visitor: V) -> Result<WalkResult, WalkError>
    where
        V: Fn(&WalkEntry) -> Verdict + Sync,
    {
        self.walk_inner(&SystemBackend, Some(&visitor))
    }

    /// The collect implementation both frontends share, with the filesystem
    /// behind a backend so tests can drive either of them with a mock.
    pub(crate) fn collect_with<B: DirectoryBackend + Sync>(
        self,
        backend: &B,
    ) -> Result<WalkResult, WalkError> {
        self.walk_inner(backend, None)
    }

    pub(crate) fn collect_batch_with<B: DirectoryBackend + Sync>(
        mut self,
        backend: &B,
    ) -> Result<WalkBatch, WalkError> {
        self.prepare_walk();
        if self.is_cancelled() {
            return Ok(WalkBatch::empty(true));
        }
        self.reset_filesystems();
        backend.begin_walk();
        if self.threads > 1 {
            return parallel::collect_batch(self, backend);
        }
        let mut state = WalkState::new_collect(&self);
        for index in 0..self.roots.len() {
            if state.check_cancellation() {
                break;
            }
            let Some(task) = self.build_root_task(backend, index) else {
                state.cancelled = true;
                break;
            };
            state.walk_root(backend, task)?;
            if state.cancelled {
                break;
            }
        }
        let shard = state.collector.take_batch_shard();
        Ok(WalkBatch::from_shards(
            &self,
            vec![shard],
            state.errors,
            state.cancelled,
        ))
    }

    /// The one traversal `collect` and `visit` share, so a visitor cannot
    /// observe a different tree than a plain collect would.
    #[cfg(test)]
    fn walk<B: DirectoryBackend + Sync>(
        self,
        backend: &B,
        visitor: EntryVisitor<'_>,
    ) -> Result<WalkResult, WalkError> {
        self.walk_inner(backend, Some(visitor))
    }

    fn walk_inner<B: DirectoryBackend + Sync>(
        mut self,
        backend: &B,
        visitor: Option<EntryVisitor<'_>>,
    ) -> Result<WalkResult, WalkError> {
        self.prepare_walk();
        if self.is_cancelled() {
            return Ok(WalkResult {
                entries: Vec::new(),
                errors: Vec::new(),
                cancelled: true,
            });
        }
        self.reset_filesystems();
        backend.begin_walk();
        if self.threads > 1 {
            return parallel::collect(self, backend, visitor);
        }
        let mut state = match visitor {
            Some(visitor) => WalkState::new(&self, visitor),
            None => WalkState::new_collect(&self),
        };
        for index in 0..self.roots.len() {
            if state.check_cancellation() {
                break;
            }
            let Some(task) = self.build_root_task(backend, index) else {
                state.cancelled = true;
                break;
            };
            state.walk_root(backend, task)?;
            if state.cancelled {
                break;
            }
        }
        let mut entries = state.take_entries();
        if self.options.sort {
            sort_order::sort_entries(&self, &mut entries);
        }
        Ok(WalkResult {
            entries,
            errors: state.errors,
            cancelled: state.cancelled,
        })
    }

    /// Starts an incremental unsorted traversal. Unlike collect, recoverable
    /// errors are yielded as individual iterator items under Collect; sorting
    /// is intentionally a collect-only global operation.
    ///
    /// [`WalkOptions::sort`] is ignored here without a diagnostic: entries
    /// arrive in traversal order whatever it says. Use [`Walker::collect`]
    /// when the result must be ordered.
    ///
    /// Every item is a `Result`, so iterator adapters count errors as items:
    /// `take(10)` stops after ten *items*, which may be fewer than ten
    /// entries. See [`WalkStream`] for the idioms.
    ///
    /// Nothing starts until the first call to `next`: creating a stream does
    /// not open directories, discover Git repositories, or read ignore files.
    pub fn stream(mut self) -> WalkStream {
        self.prepare_walk();
        self.reset_filesystems();
        WalkStream {
            pending: Vec::new(),
            walker: self,
            scratch: Vec::new(),
            ignore_scratch: gitignore::IgnoreScratch::default(),
            pending_errors: Vec::new(),
            started: false,
            cancelled: false,
            stopped: false,
        }
    }

    /// Starts an incremental traversal that walks on the configured workers
    /// and yields their entries on the calling thread.
    ///
    /// [`Walker::stream`] walks on the thread that iterates it. This runs the
    /// walk [`Walker::collect`] runs — the same work-stealing pool, the same
    /// [`Walker::threads`] budget, the same floor below which a small tree
    /// stays on one worker — on threads of its own, and hands the entries to
    /// the iterating thread through a bounded channel. Use it when a consumer
    /// wants entries as they are found from a tree large enough that one
    /// thread is the bottleneck.
    ///
    /// It keeps the stream's contract, with the parallel walk's order:
    ///
    /// - Items are `Result<WalkEntry, WalkError>`. A recoverable error arrives
    ///   in band when a worker meets it, under the same [`ErrorPolicy`] table
    ///   `collect()` follows: every error under `Collect`, only a root that
    ///   cannot be opened under `Skip`, and under `Abort` the first error as
    ///   the stream's last item. Unlike `stream()`, an error is not held back
    ///   until its directory's entries have been yielded: it can arrive before
    ///   entries of its own directory and of that directory's siblings.
    /// - Entries arrive in no particular order, and [`WalkOptions::sort`] is
    ///   ignored as it is for `stream()`.
    /// - The [`CancellationToken`] is read before every item; a cancelled
    ///   stream ends, and [`ParallelWalkStream::was_cancelled`] reports it.
    ///   When the token fires as an `Abort` error ends the walk, the request
    ///   can be observed first: the stream then ends without yielding that
    ///   error and `was_cancelled()` is `true`, as for [`WalkStream`].
    /// - Workers pause while the consumer is behind, so the entries in flight
    ///   are bounded by a few batches per worker, not by the tree.
    /// - Dropping the stream stops the walk and joins its threads before
    ///   `drop` returns.
    /// - A panic inside a worker stops the walk and resumes on the iterating
    ///   thread, from `next()` or from `drop`, as it would from `collect()`.
    ///
    /// Nothing starts until the first item is asked for. With `threads(1)`
    /// no thread is started at all and the stream is exactly `stream()`.
    /// Otherwise one thread is started even for a tiny tree, where that start
    /// costs more than `stream()` would; the walk's helpers still start only
    /// once the tree is worth them. A thread the operating system refuses to
    /// start leaves the walk to `stream()` on the calling thread and is
    /// reported as one recoverable `spawn_worker` error, as it is for
    /// [`Walker::collect`].
    ///
    /// ```
    /// use ferralk::Walker;
    ///
    /// # let root = std::env::temp_dir().join(format!("ferralk-doc-stream-parallel-{}", std::process::id()));
    /// # let _ = std::fs::remove_dir_all(&root);
    /// # for file in ["src/lib.rs", "src/parser/mod.rs", "README.md"] {
    /// #     let path = root.join(file);
    /// #     std::fs::create_dir_all(path.parent().expect("a file has a parent"))?;
    /// #     std::fs::write(path, "")?;
    /// # }
    /// let mut rust_files = Vec::new();
    /// for item in Walker::new(&root)
    ///     .include("**/*.rs")?
    ///     .threads(4)
    ///     .stream_parallel()
    /// {
    ///     match item {
    ///         Ok(entry) => rust_files.push(entry.relative_path().to_path_buf()),
    ///         Err(error) => eprintln!("not walked: {error}"),
    ///     }
    /// }
    /// // Workers interleave, so sort before comparing.
    /// rust_files.sort();
    /// assert_eq!(rust_files, ["src/lib.rs", "src/parser/mod.rs"].map(std::path::PathBuf::from));
    /// # std::fs::remove_dir_all(&root)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn stream_parallel(mut self) -> ParallelWalkStream {
        self.prepare_walk();
        self.reset_filesystems();
        ParallelWalkStream::new(self)
    }

    /// Settles what a walk derives from the builder once instead of per
    /// entry: the default worker budget, for a walker that was given none,
    /// and each root's merged extension prefilter.
    fn prepare_walk(&mut self) {
        self.followed_links = Arc::default();
        if self.threads == 0 {
            self.threads = thread_budget::default_threads();
        }
        for root in &mut self.roots {
            root.file_filter = FileFilter::for_includes(&root.includes);
        }
    }

    fn reset_filesystems(&mut self) {
        if self.options.same_file_system {
            for root in &mut self.roots {
                root.filesystem = std::sync::OnceLock::new();
            }
        }
    }

    pub(crate) fn reserve_followed_link(&self) -> bool {
        use std::sync::atomic::Ordering::Relaxed;

        let mut count = self.followed_links.load(Relaxed);
        while count < 4_096 {
            match self
                .followed_links
                .compare_exchange_weak(count, count + 1, Relaxed, Relaxed)
            {
                Ok(_) => return true,
                Err(actual) => count = actual,
            }
        }
        false
    }

    fn may_descend_into(&self, root: usize, relative: &[u8]) -> bool {
        let includes = &self.roots[root].includes;
        includes.is_empty()
            || includes
                .iter()
                .any(|pattern| pattern.could_match_descendant(relative))
    }

    /// Whether the walk may traverse into a directory found at `depth`. The
    /// caller counted the components once and passes the result in.
    fn may_descend_at(&self, root: usize, depth: usize, bytes: &[u8]) -> bool {
        self.options
            .max_depth
            .is_none_or(|max_depth| depth < max_depth)
            && self.may_descend_into(root, bytes)
    }

    fn may_include_file(&self, root: usize, relative: &[u8]) -> bool {
        let plan = &self.roots[root];
        match &plan.file_filter {
            FileFilter::AcceptAll => return true,
            FileFilter::Suffixes(suffixes) => return suffixes.accepts(relative),
            FileFilter::Unprepared => {}
        }
        let includes = &plan.includes;
        includes.is_empty()
            || includes
                .iter()
                .any(|pattern| pattern.matches_extension(relative))
    }

    /// Whether a queued directory can be consumed without resolving its
    /// reported path for any later filesystem operation.
    ///
    /// Descriptor-relative opens deliberately stay out of modes that load
    /// ignore files, identify symlink cycles, or request entry metadata. Until
    /// those operations also accept a directory capability, mixing them with
    /// an `openat` listing could observe two trees after an ancestor rename.
    fn allows_descriptor_relative_descent(&self) -> bool {
        !self.respect_git_ignore
            && !self.options.follow_symlinks
            && !self.options.same_file_system
            && !self.options.metadata
            && !self.options.resolve_symlink_kind
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    /// Builds the initial [`RootTask`] for root `index`, lazily discovering
    /// its ignore scope without staging all roots in a `Vec<RootTask>`.
    ///
    /// Returns `None` if cancellation was observed before or after building
    /// this root task so callers never mistake an abbreviated root set for a
    /// completed walk.
    fn build_root_task<B: DirectoryBackend + ?Sized>(
        &self,
        backend: &B,
        index: usize,
    ) -> Option<RootTask> {
        if self.is_cancelled() {
            return None;
        }
        let plan = &self.roots[index];
        let (ignores, ignore_errors) = IgnoreScope::for_root(self, backend, &plan.path);
        if self.is_cancelled() {
            return None;
        }
        Some(RootTask {
            task: DirectoryTask {
                path: plan.path.clone(),
                open: DirectoryOpen::default(),
                depth: 0,
                root: index,
                ancestors: AncestorChain::default(),
                ignores,
            },
            ignore_errors,
        })
    }
}

/// Per-directory classification facts computed once before iterating its
/// entries.
#[derive(Clone, Copy)]
pub(crate) struct DirectoryClassification {
    pub(crate) dir_has_hidden: bool,
    pub(crate) exact_recursive_dir: bool,
}

/// Computes ancestor visibility and exact recursive-extension prefix match for
/// `directory` under `root`, once per directory instead of per entry.
pub(crate) fn classify_directory_context(
    walker: &Walker,
    root: usize,
    directory: &Path,
) -> DirectoryClassification {
    let plan = &walker.roots[root];
    let exact_recursive_dir = walker.wildcard_mode == WildcardMode::ComponentScoped
        && plan
            .file_filter
            .exact_recursive_prefix()
            .is_some_and(|prefix| {
                if prefix.is_empty() {
                    true
                } else {
                    let bytes = directory.as_os_str().as_encoded_bytes();
                    let relative = &bytes[plan.relative_start.min(bytes.len())..];
                    let normalized = glob_bytes(relative);
                    let rel = normalized.as_ref();
                    rel == prefix
                        || (rel.len() > prefix.len()
                            && rel.starts_with(prefix)
                            && rel[prefix.len()] == b'/')
                }
            });
    let need_hidden = walker.options.skip_hidden || (!walker.match_hidden && exact_recursive_dir);
    let dir_has_hidden = if need_hidden {
        let bytes = directory.as_os_str().as_encoded_bytes();
        let relative = &bytes[plan.relative_start.min(bytes.len())..];
        has_hidden_component(relative)
    } else {
        false
    };
    DirectoryClassification {
        dir_has_hidden,
        exact_recursive_dir,
    }
}

/// How a collecting frontend on Unix may emit non-dot plain files in the
/// current directory directly into [`EntryCollector`] without building a
/// scratch `PathBuf` or running `classify_entry`.
#[cfg(unix)]
#[derive(Clone, Copy)]
pub(crate) enum PlainFileFastPath {
    Disabled,
    /// Every non-dot plain file in the listing matches unconditionally.
    EmitAll,
    /// Every non-dot plain file accepted by [`Walker::may_include_file`]
    /// matches (used when the directory backend did not prefilter via
    /// [`Listing::admit`]).
    EmitIfExtensionMatches,
}

#[cfg(unix)]
pub(crate) fn plain_file_fast_path(
    walker: &Walker,
    root: usize,
    entry_depth: usize,
    listing: &Listing,
    dir_ctx: DirectoryClassification,
) -> PlainFileFastPath {
    let plan = &walker.roots[root];
    if walker.respect_git_ignore
        || walker.options.directories_only
        || walker.options.metadata
        || walker
            .options
            .max_depth
            .is_some_and(|max| entry_depth > max)
        || !plan.excludes.is_empty()
        || (walker.options.skip_hidden && dir_ctx.dir_has_hidden)
    {
        return PlainFileFastPath::Disabled;
    }
    if plan.includes.is_empty() {
        return PlainFileFastPath::EmitAll;
    }
    if dir_ctx.exact_recursive_dir && (walker.match_hidden || !dir_ctx.dir_has_hidden) {
        if listing.is_admitted_by_reader() {
            PlainFileFastPath::EmitAll
        } else {
            PlainFileFastPath::EmitIfExtensionMatches
        }
    } else {
        PlainFileFastPath::Disabled
    }
}

fn has_hidden_component(path: &[u8]) -> bool {
    path.split(is_path_separator)
        .any(|component| component.first() == Some(&b'.'))
}

/// Gives glob matchers a root-relative path with `/` separators on every
/// platform. Native `Path` values retain their platform representation; only
/// the byte-oriented pattern language is normalized.
pub(crate) fn glob_path_bytes(path: &Path) -> Cow<'_, [u8]> {
    glob_bytes(path.as_os_str().as_encoded_bytes())
}

/// The same normalization for a path the caller already has as bytes.
pub(crate) fn glob_bytes(bytes: &[u8]) -> Cow<'_, [u8]> {
    #[cfg(windows)]
    {
        Cow::Owned(
            bytes
                .iter()
                .map(|&byte| if byte == b'\\' { b'/' } else { byte })
                .collect(),
        )
    }
    #[cfg(not(windows))]
    {
        Cow::Borrowed(bytes)
    }
}

/// Normalizes a path into caller-owned reusable storage on Windows.
#[cfg(windows)]
pub(crate) fn glob_bytes_into<'a>(bytes: &[u8], scratch: &'a mut Vec<u8>) -> &'a [u8] {
    scratch.clear();
    scratch.extend(
        bytes
            .iter()
            .map(|&byte| if byte == b'\\' { b'/' } else { byte }),
    );
    scratch
}

/// The compiled pattern of `source` for `root`: `shared`, the copy another
/// root holds under the same options, when `source` is relative and the root
/// therefore changes nothing, and a fresh compile otherwise.
fn share_or_compile_for_root(
    source: &[u8],
    root: &[u8],
    options: PatternOptions,
    shared: Option<&Arc<TraversalPattern>>,
) -> Result<Arc<TraversalPattern>, PatternError> {
    if let Some(shared) = shared
        && absolute::is_relative(source, absolute::Syntax::NATIVE)
    {
        return Ok(Arc::clone(shared));
    }
    compile_for_root(source, root, options).map(Arc::new)
}

/// Compiles one include or exclude for one root, rewriting it if it is
/// absolute.
///
/// Free rather than a method, because a root is compiled against before it
/// belongs to the walker, and because it is the unit a multi-root walk repeats.
fn compile_for_root(
    pattern: &[u8],
    root: &[u8],
    options: PatternOptions,
) -> Result<TraversalPattern, PatternError> {
    match walker_pattern_for_root(pattern, root, absolute::Syntax::NATIVE, options)? {
        Some((usable, matcher)) => TraversalPattern::with_matcher(&usable, options, matcher),
        // Compiled even though it can never match, so that a pattern the caller
        // wrote badly is still reported, and kept rather than dropped, because
        // dropping an include would widen the walk to everything instead of
        // narrowing it to nothing.
        None => {
            let mut compiled = TraversalPattern::compile(pattern, options)?;
            compiled.never_matches = true;
            Ok(compiled)
        }
    }
}

/// The bytes the walker will compile for `root`, with the matcher they compile
/// to, or the reason it will not.
///
/// `None` is the verdict that the pattern names paths outside this root and can
/// select nothing here. The path-shaped check runs after the rewrite and only
/// on the outcomes that still have to match something: a pattern already known
/// to select nothing needs no second reason, and refusing it would turn the
/// verdict a multi-root walk depends on into an error.
fn walker_pattern_for_root(
    pattern: &[u8],
    root: &[u8],
    syntax: absolute::Syntax,
    options: PatternOptions,
) -> Result<Option<(Vec<u8>, Pattern)>, PatternError> {
    let Some(rewritten) = rewrite_pattern_for_root_with_source(pattern, root, syntax)? else {
        return Ok(None);
    };
    let parsed = Pattern::compile(pattern_without_directory_marker(&rewritten.bytes), options)
        .map_err(|error| rebase_pattern_error(error, rewritten.source_start))?;
    reject_unwalkable_relative_pattern(
        parsed.walker_path_viability(),
        parsed.walker_path_problem_offset(),
    )
    .map_err(|error| rebase_pattern_error(error, rewritten.source_start))?;
    Ok(Some((rewritten.bytes, parsed)))
}

struct RewrittenPattern {
    bytes: Vec<u8>,
    source_start: usize,
}

fn rebase_pattern_error(error: PatternError, source_start: usize) -> PatternError {
    PatternError::new(source_start + error.offset(), error.message())
}

/// Applies only the root-to-pattern relation shared by the walk and corpus
/// harness. Walker construction adds the compiled root-relative candidate
/// validation afterwards; the corpus records absolute rewrite semantics even
/// for synthetic platform spellings that do not describe this host's walker.
#[cfg(feature = "unstable-test-hooks")]
fn rewrite_pattern_for_root(
    pattern: &[u8],
    root: &[u8],
    syntax: absolute::Syntax,
) -> Result<Option<Vec<u8>>, PatternError> {
    Ok(rewrite_pattern_for_root_with_source(pattern, root, syntax)?
        .map(|rewritten| rewritten.bytes))
}

fn rewrite_pattern_for_root_with_source(
    pattern: &[u8],
    root: &[u8],
    syntax: absolute::Syntax,
) -> Result<Option<RewrittenPattern>, PatternError> {
    match absolute::rewrite_in(pattern, root, syntax)? {
        absolute::Rewrite::Relative => {
            reject_list_negation(pattern)?;
            absolute::reject_path_shaped(pattern, syntax)?;
            Ok(Some(RewrittenPattern {
                bytes: pattern.to_vec(),
                source_start: 0,
            }))
        }
        absolute::Rewrite::Rooted {
            bytes,
            source_start,
        } => {
            absolute::reject_path_shaped(&bytes, syntax)
                .map_err(|error| rebase_pattern_error(error, source_start))?;
            Ok(Some(RewrittenPattern {
                bytes,
                source_start,
            }))
        }
        absolute::Rewrite::Outside => Ok(None),
    }
}

const LEADING_NEGATION: &str = "a leading `!` does not negate a walker pattern; pass the pattern without it to `exclude()` instead, or write `\\!` for a literal `!`";
const BRACE_ALTERNATIVE_NEGATION: &str = "a brace alternative starting with `!` does not negate a walker pattern; pass that alternative without it to `exclude()` instead, or write `\\!` for a literal `!`";

/// Rejects a relative pattern that list-oriented globbers read as a negation.
///
/// fast-glob, globby and `.gitignore` treat a leading `!` as "not this", and
/// fast-glob expands braces first, so `{!a,b}` negates `a` there as well. A
/// walker include or exclude has no negation: the `!` would ask for a
/// component literally named that way and silently select nothing, so the
/// shape is refused at the `!` that starts the alternative. `!(` stays the
/// negated extglob it is everywhere, `\!` keeps spelling a literal `!`, and
/// an absolute pattern never reaches this check, because a `!` below its root
/// is not at the start of anything a caller wrote.
fn reject_list_negation(pattern: &[u8]) -> Result<(), PatternError> {
    if !pattern.contains(&b'!') {
        return Ok(());
    }
    // An expansion the brace limits refuse is reported by the compiler, with
    // its own message, when the pattern is compiled.
    let Ok(alternatives) =
        ferralk_glob::expand_braces_with_first_offsets(pattern, traversal_pattern_options(false))
    else {
        return Ok(());
    };
    for (alternative, first) in alternatives {
        if alternative.first() == Some(&b'!') && alternative.get(1) != Some(&b'(') {
            let offset = first.unwrap_or(0);
            let message = if offset == 0 {
                LEADING_NEGATION
            } else {
                BRACE_ALTERNATIVE_NEGATION
            };
            return Err(PatternError::new(offset, message));
        }
    }
    Ok(())
}

/// The one trailing slash [`TraversalPattern`] treats as a directory-only
/// marker is not part of the root-relative candidate spelling. Validation uses
/// the same marker-free bytes so `aaa/` remains valid while `src//bar` and
/// other leading or interior empty components stay unselectable.
fn pattern_without_directory_marker(pattern: &[u8]) -> &[u8] {
    if pattern.len() > 1 {
        pattern.strip_suffix(b"/").unwrap_or(pattern)
    } else {
        pattern
    }
}

/// Rejects root-relative path spellings that name no walk candidate.
///
/// A leading `./` remains the conventional harmless spelling for a pattern
/// below the root, but `.` and `./` name the root itself, which a walk never
/// emits. Any other real `.` component (`src/./x` or `src/.`) likewise names
/// a spelling no root-relative candidate uses, and so does an empty component
/// (`src//x`, `/x`, or `src/{}/x`). Brace alternatives are expanded
/// and reject every arm containing `..`, including mixed forms such as
/// `{src,..}`, while an extglob-only
/// component such as `@(.)` remains deliberately opaque matcher text and
/// selects nothing. The glob compiler summarizes its actual expanded
/// alternatives and extglob branches, so this policy never reparses matcher
/// syntax.
fn reject_unwalkable_relative_pattern(
    viability: WalkerPathViability,
    offset: Option<usize>,
) -> Result<(), PatternError> {
    let message = match viability {
        WalkerPathViability::Viable => return Ok(()),
        WalkerPathViability::ParentComponent => {
            "`..` in a walker-relative pattern is not resolved, because resolving it lexically would be wrong across a symlink"
        }
        WalkerPathViability::Root => {
            "a walker-relative pattern that names the walk root itself selects nothing; add `/**` to select what is inside it"
        }
        WalkerPathViability::TrailingDot => {
            "a walker-relative pattern ending in `/.` selects that directory itself; add `/**` to select what is inside it"
        }
        WalkerPathViability::DotComponent => {
            "a walker-relative pattern with a `.` component is not normalized; remove `/.` to name the entry below that directory"
        }
        WalkerPathViability::EmptyComponent => {
            "a walker-relative pattern with an empty path component selects nothing; remove the repeated separator, leading `/`, or empty alternative that produces it"
        }
        _ => "a walker-relative pattern has a shape this ferralk version cannot consume",
    };
    // Brace expansion can create several equally valid source locations. The
    // compiler carries an offset whenever it is determinate and uses this
    // established fallback only for genuinely ambiguous expanded branches.
    Err(PatternError::new(offset.unwrap_or(0), message))
}

/// The pattern dialect every walker include is compiled in.
///
/// [`PatternOptions::walker`] is the public name for it, so a consumer who
/// validates or re-matches a walker pattern gets the same semantics. Only
/// `match_hidden` is caller-selectable; the rest of the preset is what a
/// filesystem glob means here and is not negotiable per walk.
fn traversal_pattern_options(match_hidden: bool) -> PatternOptions {
    PatternOptions::walker().match_hidden(match_hidden)
}

/// The dialect every walker exclude is compiled in: the include dialect with
/// `match_hidden` always on.
///
/// An exclude applies in every directory the walk enters, hidden ones
/// included, the way a `.gitignore` line does (#424). [`Walker::match_hidden`]
/// decides what a wildcard may *select*; it never narrows what an exclude
/// removes. It also lets a subtree exclude cover every descendant, so
/// `x/**` closes `x` whatever an include names below it.
fn exclude_pattern_options() -> PatternOptions {
    traversal_pattern_options(true)
}

#[derive(Debug, Clone)]
struct TraversalPattern {
    /// The pattern as the caller wrote it, so a later
    /// [`Walker::match_hidden`] can recompile an include instead of forcing the
    /// caller to order the builder calls.
    source: Vec<u8>,
    matcher: Pattern,
    directories_only: bool,
    subtree_root: Option<Pattern>,
    /// Literal root of every brace alternative, or `None` when one of them has
    /// none. A prefilter that does not hold for every alternative would prune
    /// something the pattern can still match.
    literal_roots: Option<Vec<Vec<u8>>>,
    /// Literal final extension of every brace alternative, on the same terms.
    extensions: Option<Vec<Vec<u8>>>,
    /// Whether the pattern was compiled with ASCII case folding, which the
    /// two literal prefilters above must then apply too: a literal root of
    /// `src` that refused `SRC` would prune what the matcher selects.
    case_insensitive: bool,
    /// Set for an absolute pattern that named paths outside this walk root.
    /// Such a pattern selects nothing and prunes nothing, and saying so once
    /// here keeps the decision out of every caller of the four predicates.
    never_matches: bool,
    /// Common literal prefix when every brace alternative has the exact shape
    /// `**/*.<ext>` (empty prefix) or `<prefix>/**/*.<ext>` (case-sensitive
    /// visible literal prefix) for a plain literal extension and the pattern is
    /// not directory-only.
    exact_recursive_prefix: Option<Vec<u8>>,
}

impl TraversalPattern {
    fn compile(source: &[u8], options: PatternOptions) -> Result<Self, PatternError> {
        Self::build(source, options, None)
    }

    /// Builds the pattern around `matcher`, which [`walker_pattern_for_root`]
    /// already compiled from these bytes under these options to validate
    /// them. Compiling it a second time would build the same pattern.
    fn with_matcher(
        source: &[u8],
        options: PatternOptions,
        matcher: Pattern,
    ) -> Result<Self, PatternError> {
        Self::build(source, options, Some(matcher))
    }

    fn build(
        source: &[u8],
        options: PatternOptions,
        matcher: Option<Pattern>,
    ) -> Result<Self, PatternError> {
        let directories_only = source.len() > 1 && source.ends_with(b"/");
        let pattern = if directories_only {
            &source[..source.len() - 1]
        } else {
            source
        };
        // Walker candidates are always root-relative, so zlob glob's
        // conventional leading `./` spelling is accepted without becoming part
        // of the candidate path. The matcher's path readings ignore it once on
        // every brace-expanded alternative, and the prefilters below do the
        // same. Stripping it once from the source instead (#395) left the
        // `./` arm of `{./src/*.rs,lib/*.rs}` pruned and unmatched.
        let subtree_root = pattern
            .strip_suffix(b"/**")
            // Behind an escaped `/` the `**` is an ordinary star run, not a
            // whole component (#419), so it covers no subtree.
            .filter(|root| root.iter().rev().take_while(|&&byte| byte == b'\\').count() % 2 == 0)
            .map(|root| Pattern::compile(root, options))
            .transpose()?;
        // The matcher expands braces before it compiles; the prefilters are
        // derived from the same expansion, so `**/*.{ts,tsx}` keeps the
        // extension filter and `{src,lib}/**` keeps its roots. A pattern
        // without braces expands to itself, which is the previous behavior.
        // Each alternative loses its one leading `./` as the matcher reads it.
        let alternatives = ferralk_glob::expand_braces(pattern, options)?
            .into_iter()
            .map(|alternative| match alternative.strip_prefix(b"./") {
                Some(relative) => relative.to_vec(),
                None => alternative,
            })
            .collect::<Vec<_>>();
        let matcher = match matcher {
            Some(matcher) => matcher,
            None => Pattern::compile(pattern, options)?,
        };
        let extensions = prefilter_of_every_alternative(&alternatives, literal_extension);
        // `PatternOptions` has setters only, and a setter that changes
        // nothing is how to read one back.
        let case_insensitive = options.case_insensitive(true) == options;
        let exact_recursive_prefix = if !directories_only
            && extensions.is_some()
            && !alternatives.is_empty()
        {
            exact_recursive_extension_prefix(&alternatives[0], case_insensitive).filter(|prefix| {
                alternatives[1..].iter().all(|alternative| {
                    exact_recursive_extension_prefix(alternative, case_insensitive).as_deref()
                        == Some(prefix.as_slice())
                })
            })
        } else {
            None
        };
        Ok(Self {
            source: source.to_vec(),
            matcher,
            directories_only,
            subtree_root,
            // The prefilters are literal prefixes and literal extensions, so
            // they are the same under either `match_hidden`: a hidden
            // component below a visible literal root stays reachable, and a
            // hidden literal root stays its own root.
            literal_roots: prefilter_of_every_alternative(&alternatives, literal_pattern_root),
            extensions,
            case_insensitive,
            never_matches: false,
            exact_recursive_prefix,
        })
    }

    /// The pattern recompiled under changed matcher options.
    ///
    /// `match_hidden` is a matching-time policy - it decides whether a wildcard
    /// may cover a leading period - and never a question of syntax, so a source
    /// that compiled once compiles again.
    fn recompiled(&self, options: PatternOptions) -> Self {
        let mut recompiled = Self::compile(&self.source, options)
            .expect("a compiled pattern stays valid when only match_hidden changes");
        // Whether the pattern can reach this root is a question about the root,
        // which `match_hidden` does not change.
        recompiled.never_matches = self.never_matches;
        recompiled
    }

    /// Whether the pattern selects this candidate under `mode`.
    ///
    /// The two readings differ only in how far an ordinary wildcard reaches, so
    /// they are the same compiled pattern asked a different question rather
    /// than two compilations.
    fn matches(&self, path: &[u8], is_dir: bool, mode: WildcardMode) -> bool {
        if self.never_matches || (self.directories_only && !is_dir) {
            return false;
        }
        match mode {
            WildcardMode::ComponentScoped => self.matcher.is_match_glob_path(path),
            WildcardMode::SeparatorCrossing => self.matcher.is_match_crossing_path(path),
        }
    }

    /// Whether the exclude covers everything below `path`, so the walk may skip
    /// opening it.
    ///
    /// The subtree root is asked under the same mode as the pattern itself.
    /// Reading it as separator-crossing while the walk scopes wildcards to a
    /// component prunes subtrees the exclude does not cover: `*.tmp/**` would
    /// close `a/b.tmp` even though a component-scoped `*.tmp` cannot match the
    /// component `a`.
    ///
    /// A cover also requires the pattern to match `path` itself. `X/**`
    /// accepts every directory `X` accepts, so a real cover keeps pruning.
    /// Where the two disagree, as for `a/**/**`, which refuses `a`, pruning
    /// `a` would drop `a` itself, which the exclude does not match (#422).
    /// Everything below a real cover is excluded, hidden entries included,
    /// because excludes are compiled with `match_hidden` on (#424).
    fn covers_subtree(&self, path: &[u8], mode: WildcardMode) -> bool {
        if self.never_matches || self.directories_only {
            return false;
        }
        self.subtree_root.as_ref().is_some_and(|root| match mode {
            WildcardMode::ComponentScoped => root.is_match_glob_path(path),
            WildcardMode::SeparatorCrossing => root.is_match_crossing_path(path),
        }) && self.matches(path, true, mode)
    }

    fn could_match_descendant(&self, path: &[u8]) -> bool {
        if self.never_matches {
            return false;
        }
        let Some(roots) = &self.literal_roots else {
            return true;
        };
        roots
            .iter()
            .any(|root| shares_a_line_of_descent(root, path, self.case_insensitive))
    }

    fn matches_extension(&self, path: &[u8]) -> bool {
        if self.never_matches {
            return false;
        }
        let Some(extensions) = &self.extensions else {
            return true;
        };
        // The same answer as comparing `final_extension(path)`: a literal
        // extension holds neither a period nor a separator, so it is the
        // final extension exactly when the path ends in it behind a period.
        // Asking that directly is what every entry pays, and it skips the
        // separator and period scans that dominated on short names.
        extensions
            .iter()
            .any(|extension| ends_with_extension(path, extension, self.case_insensitive))
    }
}

/// Whether `path` ends in `.` followed by `extension`, with ASCII case
/// folding when the pattern was compiled with it.
///
/// The period is checked first and the extension compared byte by byte: this
/// runs for every entry against every literal extension, and a two- or
/// three-byte comparison through `memcmp` cost more than the comparison.
fn ends_with_extension(path: &[u8], extension: &[u8], case_insensitive: bool) -> bool {
    let Some(start) = path.len().checked_sub(extension.len()) else {
        return false;
    };
    start > 0
        && path[start - 1] == b'.'
        && if case_insensitive {
            path[start..].eq_ignore_ascii_case(extension)
        } else {
            path[start..]
                .iter()
                .zip(extension)
                .all(|(actual, expected)| actual == expected)
        }
}

/// Whether `path` is the literal root, or one of the two contains the other:
/// only then can something under `path` still match. The comparison folds
/// ASCII case when the pattern does; the separator it checks has no case.
fn shares_a_line_of_descent(root: &[u8], path: &[u8], case_insensitive: bool) -> bool {
    let (shorter, longer) = if root.len() <= path.len() {
        (root, path)
    } else {
        (path, root)
    };
    let head = &longer[..shorter.len()];
    let same_head = if case_insensitive {
        head.eq_ignore_ascii_case(shorter)
    } else {
        head == shorter
    };
    same_head && longer.get(shorter.len()).is_none_or(|&byte| byte == b'/')
}

/// Collects one prefilter value per brace alternative, or `None` as soon as an
/// alternative has none. Pruning on a value that only some alternatives share
/// would drop paths the pattern still matches, so the filter is either complete
/// or off.
fn prefilter_of_every_alternative(
    alternatives: &[Vec<u8>],
    of_alternative: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<Vec<u8>>> {
    if alternatives.is_empty() {
        return None;
    }
    let mut values = alternatives
        .iter()
        .map(|alternative| of_alternative(alternative))
        .collect::<Option<Vec<_>>>()?;
    values.sort_unstable();
    values.dedup();
    Some(values)
}

/// Offset of the first byte that stops the pattern from being a literal path.
///
/// A brace or an extglob opener only counts once its closer is present, because
/// an unpaired one is an ordinary byte. Shared with the absolute-pattern rewrite
/// so that "how far is this pattern a plain path" has one answer.
pub(crate) fn first_metacharacter(pattern: &[u8]) -> Option<usize> {
    for (index, &byte) in pattern.iter().enumerate() {
        match byte {
            b'*' | b'?' | b'[' | b'\\' => return Some(index),
            b'{' => {
                return metacharacters(pattern)
                    .into_iter()
                    .position(|matched| matched);
            }
            b'@' | b'+' | b'!' if pattern.get(index + 1) == Some(&b'(') => {
                return metacharacters(pattern)
                    .into_iter()
                    .position(|matched| matched);
            }
            _ => {}
        }
    }
    None
}

/// Mark syntax in one pass so unmatched openers do not repeatedly scan the suffix.
pub(crate) fn metacharacters(pattern: &[u8]) -> Vec<bool> {
    let mut matched = vec![false; pattern.len()];
    let mut braces = Vec::new();
    let mut parentheses = Vec::new();
    let mut extglob_opener = None;
    let mut index = 0;
    while let Some(&byte) = pattern.get(index) {
        match byte {
            b'\\' => {
                matched[index] = true;
                index += 2;
                continue;
            }
            b'*' | b'?' | b'[' => matched[index] = true,
            b'{' => braces.push(index),
            b'}' => {
                if let Some(open) = braces.pop() {
                    matched[open] = true;
                }
            }
            b'@' | b'+' | b'!' if pattern.get(index + 1) == Some(&b'(') => {
                extglob_opener = Some(index);
            }
            b'(' => parentheses.push(extglob_opener.take()),
            b')' => {
                if let Some(Some(open)) = parentheses.pop() {
                    matched[open] = true;
                }
            }
            _ => {}
        }
        index += 1;
    }
    matched
}

fn literal_pattern_root(pattern: &[u8]) -> Option<Vec<u8>> {
    let magic = first_metacharacter(pattern);
    let prefix = &pattern[..magic.unwrap_or(pattern.len())];
    let root = if magic.is_some() {
        match prefix.strip_suffix(b"/") {
            // The wildcard starts its own component, so everything before it is
            // a proven prefix.
            Some(complete) => complete,
            // Otherwise the wildcard shares a component with the literal before
            // it, and that literal proves nothing about a directory: `src*`
            // selects inside `srcfoo` as readily as inside `src`. Only what
            // precedes the last separator is proven, and a prefix without one
            // proves nothing at all.
            None => {
                let separator = prefix.iter().rposition(|byte| *byte == b'/')?;
                &prefix[..separator]
            }
        }
    } else {
        prefix
    };
    (!root.is_empty()).then(|| root.to_vec())
}

/// Whether `extension` is a non-empty plain extension without metacharacters,
/// periods, or separators.
fn is_plain_recursive_extension(extension: &[u8]) -> bool {
    !extension.is_empty()
        && !extension.iter().any(|&byte| {
            matches!(
                byte,
                b'.' | b'/' | b'*' | b'?' | b'[' | b']' | b'{' | b'}' | b'\\' | b'(' | b')' | b'|'
            )
        })
}

/// Extracts the literal directory prefix when `pattern` is literally
/// `**/*.<ext>` (empty prefix) or `<prefix>/**/*.<ext>` (case-sensitive visible
/// literal prefix) for a plain non-empty extension.
fn exact_recursive_extension_prefix(pattern: &[u8], case_insensitive: bool) -> Option<Vec<u8>> {
    if let Some(extension) = pattern.strip_prefix(b"**/*.") {
        return is_plain_recursive_extension(extension).then(Vec::new);
    }
    if case_insensitive {
        return None;
    }
    let marker = b"/**/*.";
    let pos = memchr::memmem::rfind(pattern, marker)?;
    let prefix = &pattern[..pos];
    let extension = &pattern[pos + marker.len()..];
    if !is_plain_recursive_extension(extension)
        || prefix.is_empty()
        || prefix.starts_with(b"/")
        || prefix.ends_with(b"/")
        || prefix.iter().any(|&byte| {
            matches!(
                byte,
                b'*' | b'?' | b'[' | b']' | b'{' | b'}' | b'\\' | b'(' | b')' | b'|'
            )
        })
        || !prefix
            .split(|&byte| byte == b'/')
            .all(|component| !component.is_empty() && component.first() != Some(&b'.'))
    {
        return None;
    }
    Some(prefix.to_vec())
}

fn literal_extension(pattern: &[u8]) -> Option<Vec<u8>> {
    let extension = final_extension(pattern)?;
    if extension.is_empty()
        || extension.iter().any(|byte| {
            matches!(
                byte,
                b'*' | b'?' | b'[' | b']' | b'{' | b'}' | b'\\' | b'(' | b')' | b'|'
            )
        })
    {
        return None;
    }
    Some(extension.to_vec())
}

fn final_extension(path: &[u8]) -> Option<&[u8]> {
    let name = path.rsplit(is_path_separator).next().unwrap_or(path);
    let dot = name.iter().rposition(|byte| *byte == b'.')?;
    name.get(dot + 1..)
}

fn is_path_separator(byte: &u8) -> bool {
    *byte == b'/' || (cfg!(windows) && *byte == b'\\')
}

/// A backend-specific capability retained when a child directory is queued.
#[derive(Debug, Clone, Default)]
pub(crate) enum DirectoryOpen {
    #[default]
    None,
    #[cfg(all(feature = "native-macos", target_os = "macos"))]
    MacosRelative(macos_native::RelativeDirectoryOpen),
    #[cfg(all(feature = "native-linux", target_os = "linux"))]
    LinuxRelative(linux_native::RelativeDirectoryOpen),
    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    Suspended(DirectoryIdentity),
}

#[cfg(any(
    all(feature = "native-macos", target_os = "macos"),
    all(feature = "native-linux", target_os = "linux")
))]
type DirectoryIdentity = (u64, u64);
#[cfg(not(any(
    all(feature = "native-macos", target_os = "macos"),
    all(feature = "native-linux", target_os = "linux")
)))]
type DirectoryIdentity = ();

/// Retained descriptors at which a serial frame that is being suspended
/// releases its own instead of keeping it across its subtree. Half of the
/// budget stays free for the directories below it and for the other walkers
/// sharing the process-wide budget.
#[cfg(any(
    all(feature = "native-macos", target_os = "macos"),
    all(feature = "native-linux", target_os = "linux")
))]
const fn retention_release_threshold(limit: usize) -> usize {
    limit / 2
}

/// The error a resumed serial frame reports when its path no longer reaches
/// the directory whose listing it holds.
#[cfg(any(
    all(feature = "native-macos", target_os = "macos"),
    all(feature = "native-linux", target_os = "linux")
))]
fn directory_replaced_while_suspended() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "directory replaced while its listing was suspended; its remaining entries were not walked",
    )
}

impl DirectoryOpen {
    fn suspended(_identity: DirectoryIdentity) -> Self {
        #[cfg(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        ))]
        return Self::Suspended(_identity);
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        {
            Self::None
        }
    }

    fn suspended_identity(&self) -> Option<DirectoryIdentity> {
        #[cfg(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        ))]
        if let Self::Suspended(identity) = self {
            return Some(*identity);
        }
        None
    }
}

/// The filesystem calls that traversal and classification make, so one mock
/// can drive the serial and the parallel frontend alike.
trait DirectoryBackend {
    /// Reads one directory into `listing`, replacing whatever it held.
    ///
    /// The listing is the caller's, and the caller reuses it for every
    /// directory it reads, so a backend that can name an entry without
    /// allocating leaves the walk allocating nothing per entry at all.
    fn read_directory(
        &self,
        path: &Path,
        follow_symlinks: bool,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()>;

    /// Reads a queued directory through a retained capability when the backend
    /// has one. Path-based backends and tests keep the ordinary method above.
    fn read_scheduled_directory(
        &self,
        path: &Path,
        open: &DirectoryOpen,
        follow_symlinks: bool,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        let _ = open;
        self.read_directory(path, follow_symlinks, refuse_final_symlink, listing)
    }

    /// Retains what this backend needs to open one child relative to the
    /// directory represented by `listing`.
    fn child_directory_open(
        &self,
        listing: &Listing,
        name: &OsStr,
        allow_relative: bool,
    ) -> DirectoryOpen {
        let _ = (listing, name, allow_relative);
        DirectoryOpen::default()
    }

    /// Prepares process-wide backend state for one walk. The system backend
    /// re-reads the descriptor limit here, so a walk runs under the limit in
    /// force when it starts rather than the one an earlier walk measured.
    fn begin_walk(&self) {}

    /// Releases the directory capability of a serial frame that is being
    /// suspended when holding it across the subtree would crowd the backend's
    /// retention budget. Returns the identity `restore_directory_open` must
    /// find again; `None` keeps the capability in the frame.
    fn suspend_directory_open(&self, listing: &mut Listing) -> Option<DirectoryIdentity> {
        let _ = listing;
        None
    }

    /// Reacquires a suspended serial frame's directory capability and verifies
    /// it still names the directory that was suspended. An error means the
    /// rest of the cached listing cannot be walked: the path can no longer be
    /// opened, or it reaches a different identity, whose cached entries must
    /// not be used as names below that replacement. The caller reports it
    /// like any other directory read failure.
    fn restore_directory_open(
        &self,
        path: &Path,
        expected: Option<DirectoryIdentity>,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        let _ = (path, expected, refuse_final_symlink, listing);
        Ok(())
    }

    /// Follows symlinks; decides whether a link points at a directory.
    fn metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
        fs::metadata(path)
    }

    /// Identifies the filesystem reached by a directory path, following links.
    fn filesystem_id(&self, path: &Path) -> std::io::Result<u64> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            self.metadata(path).map(|metadata| metadata.dev())
        }
        #[cfg(windows)]
        {
            let handle = winapi_util::Handle::from_path_any(path)?;
            winapi_util::file::information(handle).map(|info| info.volume_serial_number())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = path;
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "filesystem identity is unavailable on this platform",
            ))
        }
    }

    /// Does not follow symlinks; fills in the metadata option of an entry.
    fn symlink_metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
        fs::symlink_metadata(path)
    }

    /// Resolves a directory for the follow-symlinks loop guard.
    #[cfg(not(unix))]
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        fs::canonicalize(path)
    }

    /// Reads an in-tree ignore file. Missing and non-regular paths (including
    /// refused symlinks) return `Ok(BoundedFileRead::Missing | NotRegular)` so
    /// genuine read errors from confirmed regular files are never masked.
    ///
    /// On Unix this refuses symlinks atomically. Git likewise refuses an
    /// in-tree `.gitignore` that resolves through a link, so its rules cannot
    /// redirect a walk to an arbitrary file outside the tree.
    fn read_ignore_file(&self, path: &Path) -> std::io::Result<BoundedFileRead> {
        read_in_tree_ignore_file(path)
    }

    /// Reads repository metadata such as `.git/info/exclude`.
    ///
    /// Unlike in-tree rule files, Git permits this file to be a link. Keeping
    /// this separate prevents a repository-wide exclude from weakening the
    /// in-tree no-follow rule above.
    fn read_repository_file(&self, path: &Path) -> std::io::Result<BoundedFileRead> {
        read_bounded_file(path)
    }

    /// Identifies a directory for the follow-symlinks loop guard.
    ///
    /// The call follows symlinks, which is what the guard needs: every path
    /// that reaches one directory has to produce one key.
    fn cycle_key(&self, path: &Path) -> std::io::Result<CycleKey> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;

            let metadata = self.metadata(path)?;
            Ok((metadata.dev(), metadata.ino()))
        }
        #[cfg(not(unix))]
        {
            self.canonicalize(path)
        }
    }

    /// Returns both the filesystem identity (`st_dev`) and the follow-symlinks
    /// cycle key (`(st_dev, st_ino)`) from one `metadata` call on Unix.
    ///
    /// Used when both `same_file_system` and `follow_symlinks` are enabled so
    /// each directory pays one `stat` syscall rather than two back-to-back.
    #[cfg(unix)]
    fn filesystem_id_and_cycle_key(&self, path: &Path) -> std::io::Result<(u64, CycleKey)> {
        use std::os::unix::fs::MetadataExt;

        let metadata = self.metadata(path)?;
        let dev = metadata.dev();
        Ok((dev, (dev, metadata.ino())))
    }
}

/// Ignore and repository-metadata files are configuration, not bulk input.
/// Eight MiB leaves orders of magnitude above measured repository files while
/// bounding one attacker-controlled read below the matcher's own 64 MiB brace
/// expansion ceiling.
pub(crate) const MAX_IGNORE_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Outcome of reading a bounded ignore or repository metadata file.
///
/// Separating missing and non-regular paths from `Err(io::Error)` ensures that
/// genuine read errors from a confirmed regular file (such as `EINVAL`,
/// `EOPNOTSUPP`, or `PermissionDenied`) are never masked as skipped entries.
#[derive(Debug)]
pub(crate) enum BoundedFileRead {
    Contents(Vec<u8>),
    Missing,
    NotRegular,
}

/// Reads a bounded repository metadata or ignore file, following symlinks.
///
/// Unix opens with `O_NONBLOCK` so a FIFO cannot stall the walk before
/// [`is_regular_disk_file`] checks that the opened descriptor is a regular
/// file; Windows opens once and checks handle type before metadata. Other
/// platforms check metadata before opening.
pub(crate) fn read_bounded_file(path: &Path) -> std::io::Result<BoundedFileRead> {
    read_file_following_links(path, read_bounded_contents)
}

/// Reads up to `max_bytes` from a regular file without following a final
/// symlink or reparse point and without rejecting files larger than
/// `max_bytes`. Used for fixed-prefix probes such as Git's 255-byte `HEAD`
/// validation.
pub(crate) fn read_bounded_prefix_no_follow(
    path: &Path,
    max_bytes: u64,
) -> std::io::Result<BoundedFileRead> {
    read_file_no_follow(path, |file| read_prefix_contents(file, max_bytes))
}

#[cfg(unix)]
fn read_file_following_links(
    path: &Path,
    read: impl FnOnce(fs::File) -> std::io::Result<BoundedFileRead>,
) -> std::io::Result<BoundedFileRead> {
    use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};

    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) => return classify_open_error(path, true, error),
    };
    if !is_regular_disk_file(&file)? {
        return Ok(BoundedFileRead::NotRegular);
    }
    read(file)
}

#[cfg(windows)]
fn read_file_following_links(
    path: &Path,
    read: impl FnOnce(fs::File) -> std::io::Result<BoundedFileRead>,
) -> std::io::Result<BoundedFileRead> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) => return classify_open_error(path, true, error),
    };
    if !is_regular_disk_file(&file)? {
        return Ok(BoundedFileRead::NotRegular);
    }
    read(file)
}

#[cfg(not(any(unix, windows)))]
fn read_file_following_links(
    path: &Path,
    read: impl FnOnce(fs::File) -> std::io::Result<BoundedFileRead>,
) -> std::io::Result<BoundedFileRead> {
    match fs::metadata(path) {
        Ok(metadata) if !metadata.file_type().is_file() => return Ok(BoundedFileRead::NotRegular),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BoundedFileRead::Missing);
        }
        Err(error) => return Err(error),
    }
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BoundedFileRead::Missing);
        }
        Err(error) => return Err(error),
    };
    if !is_regular_disk_file(&file)? {
        return Ok(BoundedFileRead::NotRegular);
    }
    read(file)
}

#[cfg(unix)]
fn read_file_no_follow(
    path: &Path,
    read: impl FnOnce(fs::File) -> std::io::Result<BoundedFileRead>,
) -> std::io::Result<BoundedFileRead> {
    use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt};

    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) => return classify_open_error(path, false, error),
    };
    if !is_regular_disk_file(&file)? {
        return Ok(BoundedFileRead::NotRegular);
    }
    read(file)
}

#[cfg(not(unix))]
fn read_file_no_follow(
    path: &Path,
    read: impl FnOnce(fs::File) -> std::io::Result<BoundedFileRead>,
) -> std::io::Result<BoundedFileRead> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_file() => return Ok(BoundedFileRead::NotRegular),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BoundedFileRead::Missing);
        }
        Err(error) => return Err(error),
    }
    read_file_following_links(path, read)
}

fn is_regular_disk_file(file: &fs::File) -> std::io::Result<bool> {
    #[cfg(windows)]
    if !winapi_util::file::typ(file)?.is_disk() {
        return Ok(false);
    }
    Ok(file.metadata()?.file_type().is_file())
}

fn read_prefix_contents(file: fs::File, max_bytes: u64) -> std::io::Result<BoundedFileRead> {
    use std::io::Read;

    let mut contents = Vec::new();
    file.take(max_bytes).read_to_end(&mut contents)?;
    Ok(BoundedFileRead::Contents(contents))
}

#[cfg(any(unix, windows))]
fn classify_open_error(
    path: &Path,
    follow_symlinks: bool,
    error: std::io::Error,
) -> std::io::Result<BoundedFileRead> {
    if error.kind() == std::io::ErrorKind::NotFound {
        return Ok(BoundedFileRead::Missing);
    }
    #[cfg(unix)]
    if !follow_symlinks && error.raw_os_error() == Some(libc::ELOOP) {
        return Ok(BoundedFileRead::NotRegular);
    }
    let metadata = if follow_symlinks {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    };
    match metadata {
        Ok(metadata) => {
            let file_type = metadata.file_type();
            let is_regular = file_type.is_file() && (follow_symlinks || !file_type.is_symlink());
            if is_regular {
                Err(error)
            } else {
                Ok(BoundedFileRead::NotRegular)
            }
        }
        Err(meta_error) if meta_error.kind() == std::io::ErrorKind::NotFound => {
            Ok(BoundedFileRead::Missing)
        }
        Err(_) => Err(error),
    }
}

fn read_bounded_contents(file: fs::File) -> std::io::Result<BoundedFileRead> {
    use std::io::Read;

    let mut contents = Vec::new();
    file.take(MAX_IGNORE_FILE_BYTES + 1)
        .read_to_end(&mut contents)?;
    if contents.len() as u64 > MAX_IGNORE_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "configuration file exceeds the 8 MiB safety limit",
        ));
    }
    Ok(BoundedFileRead::Contents(contents))
}

/// Reads a rule file found in the tree being walked.
///
/// Unix opens the final path component atomically with `O_NOFOLLOW | O_NONBLOCK`
/// so exchanging a regular rule file for a symlink or FIFO between a metadata
/// check and an open cannot redirect a walk outside the tree or stall on a pipe
/// with no writer. Windows and other platforms reject symlinks, junctions, and
/// non-regular files via `symlink_metadata` before a regular `File::open` (plus
/// a `GetFileType` disk-handle check via `winapi-util` on Windows): opening
/// with `FILE_FLAG_OPEN_REPARSE_POINT` would bypass logical-data filter drivers
/// such as Windows Data Deduplication and cloud placeholders, and safe `std`
/// does not expose raw `ReparseTag` or `ReOpenFile` without `unsafe`; Windows
/// will receive an atomic implementation once a stable safe API exposes one.
fn read_in_tree_ignore_file(path: &Path) -> std::io::Result<BoundedFileRead> {
    read_file_no_follow(path, read_bounded_contents)
}

/// What identifies a directory for the follow-symlinks ancestor-chain guard.
///
/// On Unix this is `(st_dev, st_ino)`: sixteen `Copy` bytes from the one
/// `metadata` call the guard already has to make, with no path resolution and
/// no allocation. Two names for one directory, a symlink and the real path
/// among them, share an inode and are therefore recognized as one place --
/// which a resolved path only manages when the resolution agrees.
///
/// Elsewhere the resolved path stays the key. Windows exposes a file index
/// through `std::os::windows::fs::MetadataExt`, but only on the unstable
/// `windows_by_handle` feature, and a walker on stable cannot depend on that.
#[cfg(unix)]
type CycleKey = (u64, u64);
#[cfg(not(unix))]
type CycleKey = PathBuf;

/// Directories on the path from one follow-mode task's root to itself.
///
/// A link may name a directory reached by a sibling path without forming a
/// loop, so the key is compared only with this task's ancestors. Persistent
/// links make extending the chain cheap when a task is queued to a worker.
#[derive(Debug, Default, Clone)]
pub(crate) struct AncestorChain(Option<Arc<AncestorLink>>);

#[derive(Debug)]
struct AncestorLink {
    key: CycleKey,
    parent: Option<Arc<AncestorLink>>,
}

impl Drop for AncestorLink {
    fn drop(&mut self) {
        let mut current = self.parent.take();
        while let Some(mut inner) = current.and_then(Arc::into_inner) {
            current = inner.parent.take();
        }
    }
}

impl AncestorChain {
    /// Extends this task's chain with `key`, unless it would revisit an
    /// ancestor and therefore close a directory cycle.
    fn enter(&self, key: CycleKey) -> Option<Self> {
        let mut ancestor = self.0.as_deref();
        while let Some(link) = ancestor {
            if link.key == key {
                return None;
            }
            ancestor = link.parent.as_deref();
        }
        Some(Self(Some(Arc::new(AncestorLink {
            key,
            parent: self.0.clone(),
        }))))
    }
}

/// Checks a filesystem id against the root's boundary; the root records its own.
fn check_filesystem_id(
    current: u64,
    root: &std::sync::OnceLock<u64>,
    is_root: bool,
) -> std::io::Result<bool> {
    if is_root {
        let _ = root.set(current);
        Ok(true)
    } else {
        let expected = root
            .get()
            .ok_or_else(|| std::io::Error::other("root filesystem identity is unavailable"))?;
        Ok(*expected == current)
    }
}

/// Checks a scheduled directory before reading it; the root establishes its own boundary.
fn enter_filesystem(
    backend: &(impl DirectoryBackend + ?Sized),
    path: &Path,
    root: &std::sync::OnceLock<u64>,
    is_root: bool,
) -> std::io::Result<bool> {
    check_filesystem_id(backend.filesystem_id(path)?, root, is_root)
}

/// Outcome of the per-directory `same_file_system` and `follow_symlinks`
/// checks run before reading a directory.
pub(crate) enum DirectoryEntryCheck {
    Enter(AncestorChain),
    Skip,
    Failed(WalkOperation, std::io::Error),
}

/// Runs `same_file_system` and `follow_symlinks` entry checks for a directory.
///
/// On Unix, when both switches are enabled, this issues a single `metadata`
/// syscall via [`DirectoryBackend::filesystem_id_and_cycle_key`] instead of
/// separate `filesystem_id` and `cycle_key` calls.
pub(crate) fn check_directory_entry(
    walker: &Walker,
    backend: &(impl DirectoryBackend + ?Sized),
    path: &Path,
    root: usize,
    ancestors: AncestorChain,
    is_root: bool,
) -> DirectoryEntryCheck {
    #[cfg(unix)]
    if walker.options.same_file_system && walker.options.follow_symlinks {
        return match backend.filesystem_id_and_cycle_key(path) {
            Ok((dev, key)) => {
                match check_filesystem_id(dev, &walker.roots[root].filesystem, is_root) {
                    Ok(true) => match ancestors.enter(key) {
                        Some(ancestors) => DirectoryEntryCheck::Enter(ancestors),
                        None => DirectoryEntryCheck::Skip,
                    },
                    Ok(false) => DirectoryEntryCheck::Skip,
                    Err(source) => DirectoryEntryCheck::Failed(WalkOperation::Metadata, source),
                }
            }
            Err(source) => DirectoryEntryCheck::Failed(WalkOperation::Metadata, source),
        };
    }
    if walker.options.same_file_system {
        match enter_filesystem(backend, path, &walker.roots[root].filesystem, is_root) {
            Ok(true) => {}
            Ok(false) => return DirectoryEntryCheck::Skip,
            Err(source) => return DirectoryEntryCheck::Failed(WalkOperation::Metadata, source),
        }
    }
    if walker.options.follow_symlinks {
        return match backend.cycle_key(path) {
            Ok(key) => match ancestors.enter(key) {
                Some(ancestors) => DirectoryEntryCheck::Enter(ancestors),
                None => DirectoryEntryCheck::Skip,
            },
            Err(source) => DirectoryEntryCheck::Failed(CYCLE_KEY_OPERATION, source),
        };
    }
    DirectoryEntryCheck::Enter(ancestors)
}

/// Names the call whose failure ends a directory in follow mode, so the
/// reported operation stays the one that actually ran.
#[cfg(unix)]
const CYCLE_KEY_OPERATION: WalkOperation = WalkOperation::Metadata;
#[cfg(not(unix))]
const CYCLE_KEY_OPERATION: WalkOperation = WalkOperation::Canonicalize;

const IGNORE_FILE_OPERATION: WalkOperation = WalkOperation::ReadIgnore;

/// One directory's entries, held in buffers the walk reuses.
///
/// An entry is its name, not its path. The walk builds a whole path only for
/// the entries it acts on, by pushing the name onto the scratch path it
/// already holds for the directory — where a `PathBuf` per entry copied the
/// parent path as well and allocated for it, once for every entry the walk
/// was about to throw away.
///
/// The name buffers are cleared rather than dropped between directories, so a
/// listing that has been used once names further entries without allocating.
/// It holds no more than the `Vec<PathBuf>` it replaced: a name is a suffix of
/// the path that used to be stored whole.
/// Maximum entry buffers a [`Listing`] retains across directories.
///
/// Ordinary directories stay below this cap and reuse their buffers with zero
/// reallocations, while a one-time wide directory (for example 100k entries)
/// releases its peak capacity as soon as the listing is cleared.
const MAX_RETAINED_LISTING_ENTRIES: usize = 4_096;

/// Maximum deferred-error slots a [`Listing`] retains across directories.
const MAX_RETAINED_DEFERRED_ERRORS: usize = 64;

/// Maximum finished [`DirectoryScratch`] frames pooled by `WalkStream` /
/// `WalkState`. Covers ordinary directory depths without retaining peak depth
/// memory from pathological deep chains.
const MAX_RETAINED_SCRATCH_FRAMES: usize = 32;

/// Maximum byte capacity retained in reusable path / normalization buffers of a
/// pooled [`DirectoryScratch`].
const MAX_RETAINED_SCRATCH_BYTES: usize = 64 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Listing {
    #[cfg(unix)]
    entries: Vec<ListedSlot>,
    #[cfg(unix)]
    names: Vec<u8>,
    #[cfg(not(unix))]
    entries: Vec<OwnedListedEntry>,
    #[cfg(all(feature = "native-macos", target_os = "macos"))]
    native_directory: Option<Arc<macos_native::RetainedDirectory>>,
    #[cfg(all(feature = "native-linux", target_os = "linux"))]
    native_directory: Option<Arc<linux_native::RetainedDirectory>>,
    /// Entries in use. On non-Unix targets `entries` may be longer because its
    /// tail retains `OsString` buffers for the next directory.
    #[cfg(not(unix))]
    len: usize,
    /// Per-entry failures discovered while a backend was completing an
    /// otherwise usable listing. They are delivered after its siblings in FIFO
    /// order, so a persistent stat failure cannot make those siblings
    /// disappear.
    deferred_errors: VecDeque<DeferredListingError>,
    /// The extension filter of the root this directory belongs to. A reader
    /// that knows an entry is a plain file drops it here when no include can
    /// accept its name, so it never enters `entries`; see [`Listing::admit`].
    prefilter: Option<Arc<ExtensionSuffixes>>,
    /// Entries dropped by `prefilter` in this listing, counted so the
    /// listing still reports how much the directory held.
    filtered: usize,
    /// The reader passes this listing's entries through [`Listing::admit`]
    /// with a prefilter in place; see [`Listing::admit_entries`].
    admitted: bool,
    /// Whether this listing contains at least one directory entry. Native
    /// backends use this to skip retaining a parent descriptor for leaf
    /// directories that have no subdirectories to open relative to it.
    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    has_directories: bool,
    /// Whether any entry in this listing starts with `.` (used to skip
    /// scanning for `.gitignore`/`.ignore` when no dot-entry is present).
    has_dot_entry: bool,
}

#[derive(Debug)]
pub(crate) struct DeferredListingError {
    path: PathBuf,
    source: DeferredIoError,
}

// `std::io::RawOsError` is still unstable (rust-lang/rust#107792), so match
// stdlib's platform alias locally to stay portable across UEFI and all other
// targets without nightly features.
#[cfg(target_os = "uefi")]
type RawOsError = usize;
#[cfg(not(target_os = "uefi"))]
type RawOsError = i32;

/// An `io::Error` representation that can live in the public stream without
/// changing its auto-trait contract. `std::io::Error` may carry an arbitrary
/// error object, which is not necessarily unwind-safe; preserving raw OS error
/// codes keeps [`std::io::Error::raw_os_error`] intact while staying
/// unwind-safe, and non-OS errors retain their kind and message.
#[derive(Debug)]
pub(crate) enum DeferredIoError {
    Os(RawOsError),
    Custom {
        kind: std::io::ErrorKind,
        message: String,
    },
}

impl From<std::io::Error> for DeferredIoError {
    fn from(source: std::io::Error) -> Self {
        match source.raw_os_error() {
            Some(code) => Self::Os(code),
            None => Self::Custom {
                kind: source.kind(),
                message: source.to_string(),
            },
        }
    }
}

impl DeferredIoError {
    pub(crate) fn into_io_error(self) -> std::io::Error {
        match self {
            Self::Os(code) => std::io::Error::from_raw_os_error(code),
            Self::Custom { kind, message } => std::io::Error::new(kind, message),
        }
    }

    #[cfg(test)]
    pub(crate) fn kind(&self) -> std::io::ErrorKind {
        match self {
            Self::Os(code) => std::io::Error::from_raw_os_error(*code).kind(),
            Self::Custom { kind, .. } => *kind,
        }
    }
}

#[cfg(unix)]
const LISTED_FLAG_DIR: u8 = 1 << 0;
#[cfg(unix)]
const LISTED_FLAG_SYMLINK: u8 = 1 << 1;

#[cfg(unix)]
#[derive(Debug, Default, Clone, Copy)]
struct ListedSlot {
    name_start: u32,
    name_len: u32,
    flags: u8,
}

#[cfg(not(unix))]
#[derive(Debug, Default, Clone)]
struct OwnedListedEntry {
    name: OsString,
    is_dir: bool,
    is_symlink: bool,
}

/// Borrowed view of one entry in a [`Listing`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct ListedEntry<'a> {
    name: &'a OsStr,
    is_dir: bool,
    is_symlink: bool,
}

impl<'a> ListedEntry<'a> {
    #[inline]
    pub(crate) const fn name(self) -> &'a OsStr {
        self.name
    }

    #[inline]
    pub(crate) const fn is_dir(self) -> bool {
        self.is_dir
    }

    #[inline]
    pub(crate) const fn is_symlink(self) -> bool {
        self.is_symlink
    }
}

impl Listing {
    /// Drops the previous directory's entries, keeping reusable buffers up to
    /// [`MAX_RETAINED_LISTING_ENTRIES`].
    pub(crate) fn clear(&mut self) {
        #[cfg(unix)]
        {
            self.entries.clear();
            self.names.clear();
        }
        #[cfg(not(unix))]
        {
            self.len = 0;
        }
        self.filtered = 0;
        self.admitted = false;
        self.has_dot_entry = false;
        #[cfg(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        ))]
        {
            self.has_directories = false;
            self.native_directory = None;
        }
        self.deferred_errors.clear();
        self.shrink_if_oversized();
    }

    /// Releases peak buffers left behind by an unusually wide directory while
    /// leaving ordinary directories untouched.
    pub(crate) fn shrink_if_oversized(&mut self) {
        if self.entries.len() > MAX_RETAINED_LISTING_ENTRIES {
            self.entries.truncate(MAX_RETAINED_LISTING_ENTRIES);
            #[cfg(not(unix))]
            if self.len > MAX_RETAINED_LISTING_ENTRIES {
                self.len = MAX_RETAINED_LISTING_ENTRIES;
            }
        }
        if self.entries.capacity() > MAX_RETAINED_LISTING_ENTRIES {
            self.entries.shrink_to(MAX_RETAINED_LISTING_ENTRIES);
        }
        #[cfg(unix)]
        if self.names.capacity() > MAX_RETAINED_SCRATCH_BYTES
            && self.names.len() <= MAX_RETAINED_SCRATCH_BYTES
        {
            self.names.shrink_to(MAX_RETAINED_SCRATCH_BYTES);
        }
        if self.deferred_errors.capacity() > MAX_RETAINED_DEFERRED_ERRORS
            && self.deferred_errors.len() <= MAX_RETAINED_DEFERRED_ERRORS
        {
            self.deferred_errors.shrink_to(MAX_RETAINED_DEFERRED_ERRORS);
        }
    }

    /// Applies the extension filter of the root the next directory belongs
    /// to, or none. Cheap to call before every read: the filter is replaced
    /// only when the root's differs.
    pub(crate) fn set_prefilter(&mut self, filter: &FileFilter) {
        match filter {
            FileFilter::Suffixes(suffixes) => {
                if !self
                    .prefilter
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, suffixes))
                {
                    self.prefilter = Some(Arc::clone(suffixes));
                }
            }
            FileFilter::Unprepared | FileFilter::AcceptAll => self.prefilter = None,
        }
    }

    /// Adds one entry unless it is a plain file whose name no include can
    /// accept. Such a file could only be skipped later: every other filter
    /// can only skip it too, and none has a side effect. A name with a
    /// leading period is always kept, so the ignore files a walk looks for in
    /// the listing (in any spelling) stay visible.
    pub(crate) fn admit(&mut self, name: &OsStr, is_dir: bool, is_symlink: bool) {
        if !is_dir
            && !is_symlink
            && let Some(prefilter) = &self.prefilter
        {
            let bytes = name.as_encoded_bytes();
            if bytes.first() != Some(&b'.') && !prefilter.accepts(bytes) {
                self.filtered += 1;
                return;
            }
        }
        self.push(name, is_dir, is_symlink);
    }

    /// Declares that the reader adds every entry of this read through
    /// [`Listing::admit`]. Once per batch rather than per entry, so the record
    /// loop carries no bookkeeping.
    pub(crate) fn admit_entries(&mut self) {
        self.admitted = self.prefilter.is_some();
    }

    /// Whether the reader's [`Listing::admit`] already accepted this plain
    /// file by name: true for every kept file except a link and a name with
    /// a leading period, which `admit` keeps without asking.
    pub(crate) fn admitted_by_reader(&self, entry: ListedEntry<'_>) -> bool {
        self.admitted
            && !entry.is_symlink()
            && entry.name().as_encoded_bytes().first() != Some(&b'.')
    }

    /// Whether the directory reader populated this listing through
    /// [`Listing::admit`] with an active extension prefilter.
    #[cfg(unix)]
    #[inline]
    pub(crate) const fn is_admitted_by_reader(&self) -> bool {
        self.admitted
    }

    /// Number of entries currently stored in this listing.
    #[inline]
    pub(crate) const fn len(&self) -> usize {
        #[cfg(unix)]
        {
            self.entries.len()
        }
        #[cfg(not(unix))]
        {
            self.len
        }
    }

    /// Entries the directory held, including the ones [`Listing::admit`]
    /// dropped: the measure of how much work reading it was.
    pub(crate) const fn listed(&self) -> usize {
        self.len() + self.filtered
    }

    /// Whether this listing contains at least one directory entry.
    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    pub(crate) const fn has_directories(&self) -> bool {
        self.has_directories
    }

    /// Adds one entry, reusing the buffer left by the directory before.
    pub(crate) fn push(&mut self, name: &OsStr, is_dir: bool, is_symlink: bool) {
        let bytes = name.as_encoded_bytes();
        self.has_dot_entry |= bytes.first() == Some(&b'.');
        #[cfg(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        ))]
        {
            self.has_directories |= is_dir;
        }
        #[cfg(unix)]
        {
            let name_start =
                u32::try_from(self.names.len()).expect("directory listing names fit in u32");
            let name_len = u32::try_from(bytes.len()).expect("entry name fits in u32");
            self.names.extend_from_slice(bytes);
            let flags =
                (u8::from(is_dir) * LISTED_FLAG_DIR) | (u8::from(is_symlink) * LISTED_FLAG_SYMLINK);
            self.entries.push(ListedSlot {
                name_start,
                name_len,
                flags,
            });
        }
        #[cfg(not(unix))]
        {
            if self.len == self.entries.len() {
                self.entries.push(OwnedListedEntry::default());
            }
            let entry = &mut self.entries[self.len];
            entry.name.clear();
            entry.name.push(name);
            entry.is_dir = is_dir;
            entry.is_symlink = is_symlink;
            self.len += 1;
        }
    }

    /// Returns a borrowed view of entry `index`.
    #[inline]
    pub(crate) fn entry(&self, index: usize) -> ListedEntry<'_> {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let slot = self.entries[index];
            let start = slot.name_start as usize;
            let end = start + slot.name_len as usize;
            ListedEntry {
                name: OsStr::from_bytes(&self.names[start..end]),
                is_dir: slot.flags & LISTED_FLAG_DIR != 0,
                is_symlink: slot.flags & LISTED_FLAG_SYMLINK != 0,
            }
        }
        #[cfg(not(unix))]
        {
            let entry = &self.entries[index];
            ListedEntry {
                name: &entry.name,
                is_dir: entry.is_dir,
                is_symlink: entry.is_symlink,
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn entries(&self) -> Vec<ListedEntry<'_>> {
        (0..self.len()).map(|index| self.entry(index)).collect()
    }

    /// Records a failure for one entry without throwing away the successfully
    /// read siblings. Consumers report these after the listing is consumed.
    pub(crate) fn defer_error(&mut self, path: PathBuf, source: std::io::Error) {
        self.deferred_errors.push_back(DeferredListingError {
            path,
            source: source.into(),
        });
    }

    pub(crate) fn take_deferred_error(&mut self) -> Option<DeferredListingError> {
        self.deferred_errors.pop_front()
    }

    /// Whether the directory holds an entry of this name.
    #[cfg(all(
        test,
        any(
            all(feature = "native-linux", target_os = "linux"),
            all(feature = "native-macos", target_os = "macos")
        )
    ))]
    pub(crate) fn contains(&self, name: &str) -> bool {
        (0..self.len()).any(|index| self.entry(index).name() == name)
    }

    /// Checks in a single pass whether the listing contains a possible spelling
    /// of `.gitignore` and/or `.ignore`, matching ASCII case-insensitively.
    ///
    /// The caller still opens the canonical name: on a case-sensitive
    /// filesystem that open fails for `.GITIGNORE`, while on APFS/NTFS it
    /// resolves exactly as Git's `open(".gitignore")` does.
    pub(crate) fn present_git_ignore_files(&self) -> [bool; 2] {
        if !self.has_dot_entry {
            return [false, false];
        }
        let mut present = [false; 2];
        for index in 0..self.len() {
            let bytes = self.entry(index).name().as_encoded_bytes();
            if bytes.first() != Some(&b'.') {
                continue;
            }
            if !present[0] && bytes.eq_ignore_ascii_case(b".gitignore") {
                present[0] = true;
                if present[1] {
                    break;
                }
            } else if !present[1] && bytes.eq_ignore_ascii_case(b".ignore") {
                present[1] = true;
                if present[0] {
                    break;
                }
            }
        }
        present
    }
}

#[cfg_attr(
    any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ),
    allow(dead_code)
)]
struct StdBackend;

impl DirectoryBackend for StdBackend {
    fn read_directory(
        &self,
        path: &Path,
        _follow_symlinks: bool,
        _refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        read_portable_directory(path, path, listing)
    }
}

/// Reads a directory through the portable `std::fs` backend. `directory` is
/// the path opened by the operating system; `reported_path` keeps deferred
/// per-entry errors anchored at the caller's path when a native no-follow
/// descriptor is exposed through `/dev/fd` for a safe fallback.
#[cfg_attr(
    any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ),
    allow(dead_code)
)]
fn read_portable_directory(
    directory: &Path,
    reported_path: &Path,
    listing: &mut Listing,
) -> std::io::Result<()> {
    listing.clear();
    listing.admit_entries();
    for entry in fs::read_dir(directory)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                defer_entry_stat_error(listing, reported_path.to_path_buf(), error)?;
                continue;
            }
        };
        // `DirEntry` only exposes its name by value. Retain that one
        // allocation for the listing and do not construct a full path unless
        // the uncommon `file_type` failure needs it for error reporting.
        let name = entry.file_name();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                defer_entry_stat_error(listing, reported_path.join(&name), error)?;
                continue;
            }
        };
        // The `file_name` allocation is the portable backend's visible floor.
        // On Linux, `ReadDir` has already copied the readdir name into its own
        // CString as well. Native backends read names out of a buffer they own
        // and reach zero.
        listing.admit(&name, file_type.is_dir(), file_type.is_symlink());
    }
    Ok(())
}

/// Keeps the three directory readers on the same `DT_UNKNOWN` contract.
///
/// `NotFound` and `NotADirectory` describe a path that changed after its
/// directory record was read, so that one entry is dropped. `PermissionDenied`
/// is persistent often enough that silently treating it as a race loses data;
/// it is delayed until the usable listing has been delivered. Other failures
/// make the directory read fail normally.
pub(crate) fn defer_entry_stat_error(
    listing: &mut Listing,
    path: PathBuf,
    error: std::io::Error,
) -> std::io::Result<()> {
    match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Ok(()),
        std::io::ErrorKind::PermissionDenied => {
            listing.defer_error(path, error);
            Ok(())
        }
        _ => Err(error),
    }
}

/// Selects the native backend where it is available and enabled (on Linux by
/// default, through the `native-linux` default feature) and the portable
/// backend everywhere else.
struct SystemBackend;

#[cfg(any(
    all(feature = "native-macos", target_os = "macos"),
    all(feature = "native-linux", target_os = "linux")
))]
#[cfg_attr(
    any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ),
    allow(dead_code)
)]
fn read_native_or_portable(
    listing: &mut Listing,
    native: impl FnOnce(&mut Listing) -> std::io::Result<()>,
    fallback: impl FnOnce(&mut Listing) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match native(listing) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::Unsupported => fallback(listing),
        Err(error) => Err(error),
    }
}

impl DirectoryBackend for SystemBackend {
    fn read_directory(
        &self,
        path: &Path,
        follow_symlinks: bool,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        {
            // macOS performs its capability fallback inside the native module,
            // where it still owns the protected directory descriptor. Keeping
            // ordinary `Unsupported` I/O errors out of the generic adapter is
            // essential: a DT_UNKNOWN stat may report that kind after a batch,
            // and a path fallback would discard the usable siblings.
            let _ = follow_symlinks;
            macos_native::read_directory(path, None, refuse_final_symlink, listing)
                .map_err(macos_native::NativeDirectoryReadError::into_io_error)
        }
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        {
            // Linux performs its capability fallback inside the native module,
            // where it still owns the `O_NOFOLLOW` directory descriptor. A
            // generic path fallback would reopen a scheduled descendant after
            // a replacement race; an ordinary Unsupported after a batch must
            // also remain an ordinary walker error rather than restart it.
            let _ = follow_symlinks;
            linux_native::read_directory(path, None, refuse_final_symlink, listing)
        }
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        StdBackend.read_directory(path, follow_symlinks, refuse_final_symlink, listing)
    }

    fn read_scheduled_directory(
        &self,
        path: &Path,
        _open: &DirectoryOpen,
        follow_symlinks: bool,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        {
            let _ = follow_symlinks;
            let relative = match _open {
                DirectoryOpen::MacosRelative(relative) => Some(relative),
                _ => None,
            };
            macos_native::read_directory(path, relative, refuse_final_symlink, listing)
                .map_err(macos_native::NativeDirectoryReadError::into_io_error)
        }
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        {
            let _ = follow_symlinks;
            let relative = match _open {
                DirectoryOpen::LinuxRelative(relative) => Some(relative),
                _ => None,
            };
            linux_native::read_directory(path, relative, refuse_final_symlink, listing)
        }
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        self.read_directory(path, follow_symlinks, refuse_final_symlink, listing)
    }

    fn child_directory_open(
        &self,
        listing: &Listing,
        name: &OsStr,
        allow_relative: bool,
    ) -> DirectoryOpen {
        if !allow_relative {
            return DirectoryOpen::default();
        }
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        {
            listing
                .native_directory
                .as_ref()
                .map_or_else(DirectoryOpen::default, |directory| {
                    DirectoryOpen::MacosRelative(macos_native::RelativeDirectoryOpen {
                        parent: Arc::clone(directory),
                        name: name.to_os_string(),
                    })
                })
        }
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        {
            // The task's path ends in `name`; the open takes it from there.
            let _ = name;
            listing
                .native_directory
                .as_ref()
                .map_or_else(DirectoryOpen::default, |directory| {
                    DirectoryOpen::LinuxRelative(linux_native::RelativeDirectoryOpen {
                        parent: Arc::clone(directory),
                    })
                })
        }
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        {
            let _ = (listing, name, allow_relative);
            DirectoryOpen::default()
        }
    }

    fn begin_walk(&self) {
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        macos_native::refresh_retained_directory_limit();
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        linux_native::refresh_retained_directory_limit();
    }

    fn suspend_directory_open(&self, listing: &mut Listing) -> Option<DirectoryIdentity> {
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        return macos_native::suspend_retained_directory(listing);
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        return linux_native::suspend_retained_directory(listing);
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        {
            let _ = listing;
            None
        }
    }

    fn restore_directory_open(
        &self,
        path: &Path,
        expected: Option<DirectoryIdentity>,
        refuse_final_symlink: bool,
        listing: &mut Listing,
    ) -> std::io::Result<()> {
        #[cfg(all(feature = "native-macos", target_os = "macos"))]
        return macos_native::restore_retained_directory(
            path,
            expected,
            refuse_final_symlink,
            listing,
        );
        #[cfg(all(
            feature = "native-linux",
            target_os = "linux",
            not(all(feature = "native-macos", target_os = "macos"))
        ))]
        return linux_native::restore_retained_directory(
            path,
            expected,
            refuse_final_symlink,
            listing,
        );
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux")
        )))]
        {
            let _ = (path, expected, refuse_final_symlink, listing);
            Ok(())
        }
    }
}

/// Incremental portable traversal produced by Walker stream.
///
/// Each item is a `Result<WalkEntry, WalkError>`: recoverable errors that the
/// [`ErrorPolicy`] keeps arrive in place, between the entries. Adapters that
/// count items therefore count errors too, and `stream().take(10)` can yield
/// fewer than ten entries. Decide what an error means *before* counting:
///
/// ```no_run
/// use ferralk::Walker;
///
/// // Ten entries, ignoring errors. Dropping them is a choice made here, in
/// // the open, rather than by the adapter.
/// let first_ten: Vec<_> = Walker::new("workspace")
///     .stream()
///     .filter_map(Result::ok)
///     .take(10)
///     .collect();
///
/// // Ten entries, reporting errors as they pass.
/// let first_ten: Vec<_> = Walker::new("workspace")
///     .stream()
///     .filter_map(|item| item.inspect_err(|error| eprintln!("{error}")).ok())
///     .take(10)
///     .collect();
///
/// // Ten entries, or the first error.
/// let first_ten = Walker::new("workspace")
///     .stream()
///     .take(10)
///     .collect::<Result<Vec<_>, _>>()?;
/// # let _ = first_ten;
/// # Ok::<(), ferralk::WalkError>(())
/// ```
///
/// The last form still counts an error toward the ten, but it cannot come back
/// short without saying why: an error among the first ten items is the `Err`.
/// Every form returns fewer than ten entries when the tree has fewer.
///
/// A stream is single-threaded and never sorted; [`WalkOptions::sort`] does
/// not apply to it. [`Walker::stream_parallel`] yields the same items from a
/// walk on the configured workers.
#[must_use = "a walk stream does nothing unless iterated"]
#[derive(Debug)]
pub struct WalkStream {
    walker: Walker,
    /// LIFO traversal work. A suspended listing is one frame rather than one
    /// task per child, so a flat directory has a constant-size frontier.
    pending: Vec<SerialTask>,
    /// Completed frames return their buffers here for later directories.
    scratch: Vec<DirectoryScratch>,
    /// Reusable Gitignore evaluation scratch shared across all frames.
    ignore_scratch: gitignore::IgnoreScratch,
    /// Ignore-file failures discovered while preparing the current directory.
    pending_errors: Vec<PendingWalkError>,
    /// Whether root tasks have been queued. Deferred until the first `next`
    /// call so a pre-cancelled or unused stream performs no I/O.
    started: bool,
    cancelled: bool,
    stopped: bool,
}

/// Unwind-safe error data kept between iterator calls. `std::io::Error` may own
/// arbitrary error objects that are not unwind-safe, while `WalkStream` has
/// historically guaranteed the standard unwind auto traits.
#[derive(Debug)]
struct PendingWalkError {
    operation: WalkOperation,
    path: PathBuf,
    source: DeferredIoError,
}

impl PendingWalkError {
    fn from_ignore(error: IgnoreReadError) -> Self {
        let (path, source) = error.into_deferred_parts();
        Self {
            operation: IGNORE_FILE_OPERATION,
            path,
            source,
        }
    }

    fn into_walk_error(self) -> WalkError {
        WalkError::new(self.operation, self.path, self.source.into_io_error())
    }
}

impl WalkStream {
    /// Whether a cancellation request ended this stream.
    #[must_use]
    pub const fn was_cancelled(&self) -> bool {
        self.cancelled
    }

    fn check_cancellation(&mut self) -> bool {
        if self.cancelled {
            return true;
        }
        self.cancelled = self
            .walker
            .cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled);
        self.cancelled
    }

    fn error(
        &mut self,
        operation: WalkOperation,
        path: PathBuf,
        source: std::io::Error,
        is_root: bool,
    ) -> Option<Result<WalkEntry, WalkError>> {
        let error = WalkError::new(operation, path, source);
        match self.walker.error_policy {
            ErrorPolicy::Abort => {
                self.stopped = true;
                Some(Err(error))
            }
            ErrorPolicy::Skip if !is_root => None,
            ErrorPolicy::Skip | ErrorPolicy::Collect => Some(Err(error)),
        }
    }

    fn queue_ignore_errors(
        &mut self,
        errors: Vec<IgnoreReadError>,
    ) -> Option<Result<WalkEntry, WalkError>> {
        match self.walker.error_policy {
            ErrorPolicy::Skip => None,
            ErrorPolicy::Abort => errors.into_iter().next().map(|error| {
                self.stopped = true;
                let (path, source) = error.into_parts();
                Err(WalkError::new(IGNORE_FILE_OPERATION, path, source))
            }),
            ErrorPolicy::Collect => {
                self.pending_errors
                    .extend(errors.into_iter().rev().map(PendingWalkError::from_ignore));
                self.pending_errors
                    .pop()
                    .map(PendingWalkError::into_walk_error)
                    .map(Err)
            }
        }
    }

    fn start(&mut self, backend: &impl DirectoryBackend) -> bool {
        self.started = true;
        backend.begin_walk();
        // Reserve exact slots up front — one per root, with rare ancestor
        // ignore errors boxed inside `SerialTask::RootWithIgnoreErrors` — so
        // multi-root streams avoid both staging vectors and geometric doubling.
        // Build in forward root order, then reverse in place because the stream
        // pops from the back.
        self.pending.reserve_exact(self.walker.roots.len());
        for index in 0..self.walker.roots.len() {
            let Some(root) = self.walker.build_root_task(backend, index) else {
                self.pending = Vec::new();
                self.cancelled = true;
                self.stopped = true;
                return false;
            };
            self.pending.push(if root.ignore_errors.is_empty() {
                SerialTask::Directory(root.task)
            } else {
                SerialTask::RootWithIgnoreErrors(Box::new(root))
            });
        }
        self.pending.reverse();
        true
    }

    fn prepare_directory(
        &mut self,
        backend: &impl DirectoryBackend,
        mut task: DirectoryTask,
    ) -> Option<Result<WalkEntry, WalkError>> {
        let is_root = task.depth == 0;
        task.ancestors = match check_directory_entry(
            &self.walker,
            backend,
            &task.path,
            task.root,
            std::mem::take(&mut task.ancestors),
            is_root,
        ) {
            DirectoryEntryCheck::Enter(ancestors) => ancestors,
            DirectoryEntryCheck::Skip => return None,
            DirectoryEntryCheck::Failed(operation, source) => {
                return self.error(operation, task.path, source, is_root);
            }
        };
        let mut scratch = self.scratch.pop().unwrap_or_default();
        scratch
            .listing
            .set_prefilter(&self.walker.roots[task.root].file_filter);
        let read_result = backend.read_scheduled_directory(
            &task.path,
            &task.open,
            self.walker.options.follow_symlinks,
            !self.walker.options.follow_symlinks && task.depth > 0,
            &mut scratch.listing,
        );
        task.open = DirectoryOpen::default();
        if let Err(source) = read_result {
            // A backend can fail after appending entries. They belong to the
            // failed directory and must never survive in reusable scratch.
            recycle_scratch(&mut self.scratch, scratch);
            return self.error(WalkOperation::ReadDir, task.path, source, is_root);
        }
        let (ignores, entered_errors) = std::mem::take(&mut task.ignores).enter(
            &self.walker,
            backend,
            &task.path,
            &scratch.listing,
        );
        scratch.path.clear();
        scratch.path.push(&task.path);
        self.pending.push(SerialTask::Resume(DirectoryFrame {
            task,
            ignores,
            scratch,
            next_entry: 0,
        }));
        self.queue_ignore_errors(entered_errors)
    }

    /// Continues one listing until it emits, fails, descends, or finishes.
    /// Descending suspends the whole listing in one frame; it never expands
    /// the remaining siblings into a directory-task queue.
    fn resume_directory(
        &mut self,
        backend: &impl DirectoryBackend,
        mut frame: DirectoryFrame,
    ) -> Option<Result<WalkEntry, WalkError>> {
        let path = frame.task.path.as_path();
        let depth = frame.task.depth;
        let suspended_identity = frame.task.open.suspended_identity();
        if frame.next_entry < frame.scratch.listing.len()
            && let Err(source) = backend.restore_directory_open(
                path,
                suspended_identity,
                !self.walker.options.follow_symlinks && depth > 0,
                &mut frame.scratch.listing,
            )
        {
            let path = path.to_path_buf();
            self.finish_directory(frame);
            return self.error(WalkOperation::ReadDir, path, source, depth == 0);
        }
        frame.task.open = DirectoryOpen::default();
        let dir_ctx = classify_directory_context(&self.walker, frame.task.root, path);
        while frame.next_entry < frame.scratch.listing.len() {
            if frame.next_entry.is_multiple_of(CANCELLATION_STRIDE) && self.check_cancellation() {
                self.stopped = true;
                self.finish_directory(frame);
                return None;
            }
            let index = frame.next_entry;
            frame.next_entry += 1;
            let entry = frame.scratch.listing.entry(index);
            // Most entries of an extension-only query end here, before their
            // path is assembled.
            if rejected_by_extension(&self.walker, frame.task.root, &frame.scratch.listing, entry) {
                continue;
            }
            push_entry_name(&mut frame.scratch.path, entry.name());
            let action = classify_entry(
                &self.walker,
                backend,
                &frame.scratch.path,
                entry,
                &frame.ignores,
                depth,
                TraversalContext {
                    root: frame.task.root,
                    ancestors: &frame.task.ancestors,
                    listing: &frame.scratch.listing,
                    glob_bytes_scratch: &mut frame.scratch.glob_bytes,
                    ignore_scratch: &mut self.ignore_scratch,
                    extension_prefiltered: true,
                    dir_has_hidden: dir_ctx.dir_has_hidden,
                    exact_recursive_dir: dir_ctx.exact_recursive_dir,
                },
            );
            match action {
                EntryAction::Skip => reset_to_directory(&mut frame.scratch.path, path),
                EntryAction::Emit(entry) => {
                    let root = Arc::clone(&self.walker.roots[entry.root].shared);
                    let entry = entry.with_path(frame.scratch.path.clone(), root);
                    reset_to_directory(&mut frame.scratch.path, path);
                    self.pending.push(SerialTask::Resume(frame));
                    return Some(Ok(entry));
                }
                EntryAction::Descend(task) => {
                    reset_to_directory(&mut frame.scratch.path, path);
                    frame.suspend(backend);
                    self.pending.push(SerialTask::Resume(frame));
                    self.pending.push(SerialTask::Directory(task));
                    return None;
                }
                EntryAction::DescendAndEmit(entry, task) => {
                    let root = Arc::clone(&self.walker.roots[entry.root].shared);
                    let entry = entry.with_path(frame.scratch.path.clone(), root);
                    reset_to_directory(&mut frame.scratch.path, path);
                    frame.suspend(backend);
                    self.pending.push(SerialTask::Resume(frame));
                    self.pending.push(SerialTask::Directory(task));
                    // Streaming has always delivered a directory before its
                    // subtree. Keep that observable order while the parent
                    // listing itself is now suspended depth-first.
                    return Some(Ok(entry));
                }
                EntryAction::Failed { failure, descend } => {
                    reset_to_directory(&mut frame.scratch.path, path);
                    let result = self.error(failure.operation, failure.path, failure.source, false);
                    if self.stopped {
                        self.finish_directory(frame);
                        return result;
                    }
                    if let Some(task) = descend {
                        frame.suspend(backend);
                        self.pending.push(SerialTask::Resume(frame));
                        self.pending.push(SerialTask::Directory(task));
                        return result;
                    }
                    if result.is_some() {
                        self.pending.push(SerialTask::Resume(frame));
                        return result;
                    }
                }
            }
        }
        let mut deferred_errors = Vec::new();
        while let Some(error) = frame.scratch.listing.take_deferred_error() {
            if self.check_cancellation() {
                self.stopped = true;
                self.finish_directory(frame);
                return None;
            }
            deferred_errors.push(PendingWalkError {
                operation: WalkOperation::ReadDir,
                path: error.path,
                source: error.source,
            });
        }
        self.finish_directory(frame);
        match self.walker.error_policy {
            ErrorPolicy::Skip => None,
            ErrorPolicy::Abort => deferred_errors.into_iter().next().map(|error| {
                self.stopped = true;
                Err(error.into_walk_error())
            }),
            ErrorPolicy::Collect => {
                self.pending_errors
                    .extend(deferred_errors.into_iter().rev());
                self.pending_errors
                    .pop()
                    .map(PendingWalkError::into_walk_error)
                    .map(Err)
            }
        }
    }

    fn finish_directory(&mut self, frame: DirectoryFrame) {
        self.ignore_scratch
            .reset_for_reuse(MAX_RETAINED_SCRATCH_BYTES);
        recycle_scratch(&mut self.scratch, frame.scratch);
    }

    fn next_with(
        &mut self,
        backend: &impl DirectoryBackend,
    ) -> Option<Result<WalkEntry, WalkError>> {
        while !self.stopped {
            if self.check_cancellation() {
                self.stopped = true;
                return None;
            }
            if !self.started {
                if !self.start(backend) {
                    return None;
                }
                continue;
            }
            if let Some(error) = self.pending_errors.pop() {
                return Some(Err(error.into_walk_error()));
            }
            let Some(task) = self.pending.pop() else {
                self.stopped = true;
                return None;
            };
            let result = match task {
                SerialTask::Directory(task) => self.prepare_directory(backend, task),
                SerialTask::RootWithIgnoreErrors(root) => {
                    let RootTask {
                        task,
                        ignore_errors,
                    } = *root;
                    match self.queue_ignore_errors(ignore_errors) {
                        Some(error) => {
                            if !self.stopped {
                                self.pending.push(SerialTask::Directory(task));
                            }
                            Some(error)
                        }
                        None => self.prepare_directory(backend, task),
                    }
                }
                SerialTask::Resume(frame) => self.resume_directory(backend, frame),
                SerialTask::Record(entry) => Some(Ok(entry)),
            };
            if result.is_some() {
                return result;
            }
        }
        None
    }
}

impl Iterator for WalkStream {
    type Item = Result<WalkEntry, WalkError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_with(&SystemBackend)
    }
}

struct WalkState<'walker> {
    walker: &'walker Walker,
    visitor: Option<EntryVisitor<'walker>>,
    entries: Vec<WalkEntry>,
    collector: EntryCollector,
    errors: Vec<WalkError>,
    /// Buffers of directories this frontend has finished with. A paused
    /// directory owns its scratch while a child is being processed; completed
    /// frames return it here for the next directory.
    scratch: Vec<DirectoryScratch>,
    /// Reusable Gitignore evaluation scratch shared across all frames.
    ignore_scratch: gitignore::IgnoreScratch,
    /// Reusable entry allocation left behind by the last dropped visitor entry.
    spare: EntrySpare,
    cancelled: bool,
}

/// What reading one directory needs: its listing, and the path buffer its
/// entries are assembled onto.
#[derive(Debug, Default)]
struct DirectoryScratch {
    listing: Listing,
    path: PathBuf,
    glob_bytes: Vec<u8>,
}

impl DirectoryScratch {
    fn reset_for_reuse(&mut self) {
        self.listing.clear();
        self.path.clear();
        if self.path.capacity() > MAX_RETAINED_SCRATCH_BYTES {
            self.path.shrink_to(MAX_RETAINED_SCRATCH_BYTES);
        }
        self.glob_bytes.clear();
        if self.glob_bytes.capacity() > MAX_RETAINED_SCRATCH_BYTES {
            self.glob_bytes.shrink_to(MAX_RETAINED_SCRATCH_BYTES);
        }
    }
}

/// Returns a finished scratch frame to the bounded pool, dropping excess
/// frames and shrinking oversized buffers so peak memory from deep or wide
/// directories is not retained for the rest of the walk.
fn recycle_scratch(pool: &mut Vec<DirectoryScratch>, mut scratch: DirectoryScratch) {
    if pool.len() >= MAX_RETAINED_SCRATCH_FRAMES {
        return;
    }
    scratch.reset_for_reuse();
    pool.push(scratch);
}

/// One suspended serial-directory listing. A child directory is scheduled
/// separately, then this frame resumes at the next entry, which retains the
/// serial walk's depth-first order without borrowing a call-stack frame. The
/// listing keeps its entry buffers while suspended. It keeps its native
/// handle too while the backend's retention budget has room, and otherwise
/// hands one clone to the child and releases it, so that a deep tree does not
/// pin one descriptor per ancestor; resume then reacquires a verified handle.
#[derive(Debug)]
struct DirectoryFrame {
    task: DirectoryTask,
    ignores: IgnoreScope,
    scratch: DirectoryScratch,
    next_entry: usize,
}

impl DirectoryFrame {
    fn suspend(&mut self, backend: &impl DirectoryBackend) {
        if let Some(identity) = backend.suspend_directory_open(&mut self.scratch.listing) {
            self.task.open = DirectoryOpen::suspended(identity);
        }
    }
}

/// Work the serial frontend has yet to carry out. The LIFO order models the
/// former recursive calls while keeping arbitrarily deep trees off the Rust
/// call stack.
#[derive(Debug)]
enum SerialTask {
    Directory(DirectoryTask),
    /// A root directory carrying repository-level ignore errors discovered
    /// while building its root [`IgnoreScope`]. Boxed so multi-root streams
    /// keep one pending slot per root.
    RootWithIgnoreErrors(Box<RootTask>),
    Resume(DirectoryFrame),
    /// A directory entry the visitor has already kept, recorded once its
    /// subtree has been walked.
    Record(WalkEntry),
}

/// Entries between two cancellation checks inside one directory.
///
/// Both frontends check when they take a directory and then once every this
/// many entries. Checking per entry bought a granularity nothing observes: a
/// walk is already free to finish the directory it has started, and the check
/// reads shared state — an atomic the parallel frontend's workers all load, and
/// a token behind an `Arc` in the serial one.
///
/// A power of two, so the test is a mask, and small enough that a cancelled
/// walk keeps classifying for the width of a stride rather than the width of a
/// listing.
const CANCELLATION_STRIDE: usize = 64;

/// Puts `path` back to the directory its entries are assembled onto.
///
/// `PathBuf::pop` finds the parent by walking the path's components backwards,
/// which is a question the caller already knows the answer to: it pushed one
/// name onto `directory`, so the directory is the buffer's first
/// `directory.len()` bytes. On Unix the buffer is truncated there through its
/// byte vector, which only moves the allocation. Re-copying the directory
/// instead ran once per entry and was the largest single user-space cost of a
/// native Linux walk (about 12% of its instructions under Callgrind).
/// `OsString::truncate` is unstable (rust#133262), so Windows keeps the copy.
fn reset_to_directory(path: &mut PathBuf, directory: &Path) {
    debug_assert!(
        path.as_os_str()
            .as_encoded_bytes()
            .starts_with(directory.as_os_str().as_encoded_bytes()),
        "the scratch path must extend the directory it is reset to"
    );
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;

        let mut bytes = std::mem::take(path).into_os_string().into_vec();
        bytes.truncate(directory.as_os_str().len());
        *path = PathBuf::from(OsString::from_vec(bytes));
    }
    #[cfg(not(unix))]
    {
        path.clear();
        path.as_mut_os_string().push(directory.as_os_str());
    }
}

/// Appends one directory entry's name below the directory already in `path`.
///
/// `PathBuf::push` inspects every value it is given for a root or a prefix,
/// which a name from a directory listing never carries. This runs once per
/// entry, so the separator and the name go straight onto the buffer instead.
/// The separator rule is `PathBuf::push`'s; see [`needs_separator_before_name`].
pub(crate) fn push_entry_name(path: &mut PathBuf, name: &OsStr) {
    let buffer = path.as_mut_os_string();
    if needs_separator_before_name(buffer.as_encoded_bytes()) {
        buffer.push(std::path::MAIN_SEPARATOR_STR);
    }
    buffer.push(name);
}

/// Whether a name appended below `directory` needs a separator first, by
/// `PathBuf::push`'s rule: not after an empty directory, not after one that
/// already ends in a separator, and on Windows not after a bare drive.
///
/// A bare drive such as `C:` names the current directory on that drive, so
/// its entries are `C:x`. `C:\x` is below the drive's root, which is
/// somewhere else (#436). The walker's paths, the root-relative offset, and
/// every prefix stripped from them follow this one rule.
pub(crate) fn needs_separator_before_name(directory: &[u8]) -> bool {
    directory
        .last()
        .is_some_and(|&byte| byte != b'/' && !(cfg!(windows) && byte == b'\\'))
        && !is_bare_drive(directory)
}

/// Whether `bytes` is exactly a Windows drive prefix, such as `C:`. Always
/// false elsewhere, where `C:` is an ordinary relative name.
pub(crate) fn is_bare_drive(bytes: &[u8]) -> bool {
    cfg!(windows) && matches!(bytes, [letter, b':'] if letter.is_ascii_alphabetic())
}

/// Copies `path` into a buffer of its own, reusing `spare` when an entry the
/// walk dropped left one behind.
///
/// This is what makes a `Verdict::Skip` free: the visitor needs a `WalkEntry`
/// and a `WalkEntry` owns its path, so one has to be built — but the buffer it
/// is built in can be the one the previous skipped entry gave back, and then
/// no allocator call happens at all.
#[cfg(not(unix))]
fn own_path(spare: &mut PathBuf, path: &Path) -> PathBuf {
    let mut owned = std::mem::take(spare);
    if owned.capacity() == 0 {
        // Nothing came back, so this entry buys its own buffer, sized exactly.
        return path.to_path_buf();
    }
    owned.clear();
    owned.as_mut_os_string().push(path.as_os_str());
    owned
}

impl<'walker> WalkState<'walker> {
    fn new(walker: &'walker Walker, visitor: EntryVisitor<'walker>) -> Self {
        Self {
            walker,
            visitor: Some(visitor),
            entries: Vec::new(),
            collector: EntryCollector::default(),
            errors: Vec::new(),
            scratch: Vec::new(),
            ignore_scratch: gitignore::IgnoreScratch::default(),
            spare: EntrySpare::default(),
            cancelled: false,
        }
    }

    fn new_collect(walker: &'walker Walker) -> Self {
        Self {
            walker,
            visitor: None,
            entries: Vec::new(),
            collector: EntryCollector::default(),
            errors: Vec::new(),
            scratch: Vec::new(),
            ignore_scratch: gitignore::IgnoreScratch::default(),
            spare: EntrySpare::default(),
            cancelled: false,
        }
    }

    fn take_entries(&mut self) -> Vec<WalkEntry> {
        if self.visitor.is_none() {
            self.collector.materialize(self.walker)
        } else {
            std::mem::take(&mut self.entries)
        }
    }

    /// Asks the visitor about one entry and keeps it if it said so.
    ///
    /// A verdict that drops the entry hands its allocation back, so the next
    /// entry is assembled in it rather than in a fresh allocation.
    fn emit(&mut self, path: &Path, emitted: EmittedEntry) {
        if self.visitor.is_none() {
            self.collector.push_emitted(self.walker, path, emitted);
            return;
        }
        let root = Arc::clone(&self.walker.roots[emitted.root].shared);
        let entry = self.spare.build_entry(path, root, emitted);
        self.emit_owned(entry);
    }

    fn emit_owned(&mut self, entry: WalkEntry) {
        // Nothing lies below an entry emitted without a subtree to walk, so
        // `Prune` is `Skip` for it.
        if let (Some(entry), _) = self.decide(entry) {
            self.entries.push(entry);
        }
    }

    /// Asks the visitor about one entry, before anything below it is walked.
    ///
    /// Returns the entry if the visitor kept it, and whether its subtree may
    /// still be walked: a pruned directory is not, and after a stop nothing is.
    fn decide(&mut self, entry: WalkEntry) -> (Option<WalkEntry>, bool) {
        let Some(visitor) = self.visitor else {
            return (Some(entry), true);
        };
        match visitor(&entry) {
            Verdict::Keep => (Some(entry), true),
            Verdict::Skip => {
                self.spare.recycle(entry);
                (None, true)
            }
            Verdict::Prune => {
                self.spare.recycle(entry);
                (None, false)
            }
            Verdict::Stop => {
                self.spare.recycle(entry);
                self.cancelled = true;
                (None, false)
            }
        }
    }

    fn walk_root(
        &mut self,
        backend: &impl DirectoryBackend,
        root: RootTask,
    ) -> Result<(), WalkError> {
        if self.check_cancellation() {
            return Ok(());
        }
        for error in root.ignore_errors {
            let (path, source) = error.into_parts();
            self.handle_error(IGNORE_FILE_OPERATION, path, source, false)?;
        }
        self.walk_directory(backend, root.task)
    }

    fn walk_directory(
        &mut self,
        backend: &impl DirectoryBackend,
        task: DirectoryTask,
    ) -> Result<(), WalkError> {
        let mut pending = vec![SerialTask::Directory(task)];
        while let Some(task) = pending.pop() {
            match task {
                SerialTask::Directory(task) => self.start_directory(backend, task, &mut pending)?,
                SerialTask::RootWithIgnoreErrors(root) => {
                    let RootTask {
                        task,
                        ignore_errors,
                    } = *root;
                    for error in ignore_errors {
                        let (path, source) = error.into_parts();
                        self.handle_error(IGNORE_FILE_OPERATION, path, source, false)?;
                    }
                    self.start_directory(backend, task, &mut pending)?;
                }
                SerialTask::Resume(frame) => self.resume_directory(backend, frame, &mut pending)?,
                SerialTask::Record(entry) => {
                    if self.visitor.is_none() {
                        self.collector.push_entry(entry);
                    } else {
                        self.entries.push(entry);
                    }
                }
            }
        }
        Ok(())
    }

    /// Opens one directory and schedules its first listing step. Its scratch
    /// moves into that step, so a child cannot overwrite its parent's path.
    fn start_directory(
        &mut self,
        backend: &impl DirectoryBackend,
        mut task: DirectoryTask,
        pending: &mut Vec<SerialTask>,
    ) -> Result<(), WalkError> {
        if self.check_cancellation() {
            return Ok(());
        }
        let is_root = task.depth == 0;
        task.ancestors = match check_directory_entry(
            self.walker,
            backend,
            &task.path,
            task.root,
            std::mem::take(&mut task.ancestors),
            is_root,
        ) {
            DirectoryEntryCheck::Enter(ancestors) => ancestors,
            DirectoryEntryCheck::Skip => return Ok(()),
            DirectoryEntryCheck::Failed(operation, source) => {
                return self.handle_error(operation, task.path, source, is_root);
            }
        };
        let mut scratch = self.scratch.pop().unwrap_or_default();
        let path = task.path.as_path();
        let depth = task.depth;
        let is_root = depth == 0;
        scratch
            .listing
            .set_prefilter(&self.walker.roots[task.root].file_filter);
        let read_result = backend.read_scheduled_directory(
            path,
            &task.open,
            self.walker.options.follow_symlinks,
            !self.walker.options.follow_symlinks && depth > 0,
            &mut scratch.listing,
        );
        // The capability has done its one job: opening this scheduled child.
        // Keeping it in the child's suspended frame would pin its parent for
        // the rest of the depth-first subtree.
        task.open = DirectoryOpen::default();
        if let Err(source) = read_result {
            let result =
                self.handle_error(WalkOperation::ReadDir, path.to_path_buf(), source, is_root);
            recycle_scratch(&mut self.scratch, scratch);
            return result;
        }
        // The directory's own ignore files join the chain here, once,
        // recognized in the listing that was just read.
        let (ignores, ignore_errors) =
            std::mem::take(&mut task.ignores).enter(self.walker, backend, path, &scratch.listing);
        for error in ignore_errors {
            let (path, source) = error.into_parts();
            if let Err(error) = self.handle_error(IGNORE_FILE_OPERATION, path, source, false) {
                recycle_scratch(&mut self.scratch, scratch);
                return Err(error);
            }
        }
        scratch.path.clear();
        scratch.path.push(path);
        pending.push(SerialTask::Resume(DirectoryFrame {
            task,
            ignores,
            scratch,
            next_entry: 0,
        }));
        Ok(())
    }

    /// Continues a paused directory until it needs to descend, at which point
    /// it requeues itself above the child. That is the iterative equivalent of
    /// a recursive call followed by a return to this listing.
    fn resume_directory(
        &mut self,
        backend: &impl DirectoryBackend,
        mut frame: DirectoryFrame,
        pending: &mut Vec<SerialTask>,
    ) -> Result<(), WalkError> {
        if self.check_cancellation() {
            return self.finish_directory(frame);
        }
        let path = frame.task.path.as_path();
        let depth = frame.task.depth;
        let suspended_identity = frame.task.open.suspended_identity();
        if frame.next_entry < frame.scratch.listing.len()
            && let Err(source) = backend.restore_directory_open(
                path,
                suspended_identity,
                !self.walker.options.follow_symlinks && depth > 0,
                &mut frame.scratch.listing,
            )
        {
            // The rest of this listing is unreachable. That is a directory
            // read failure like any other and goes through the error policy;
            // ending the directory quietly would truncate the walk without
            // a trace, even under `ErrorPolicy::Abort`.
            let result = self.handle_error(
                WalkOperation::ReadDir,
                path.to_path_buf(),
                source,
                depth == 0,
            );
            self.finish_directory(frame)?;
            return result;
        }
        frame.task.open = DirectoryOpen::default();
        let dir_ctx = classify_directory_context(self.walker, frame.task.root, path);
        #[cfg(unix)]
        let fast_plain = if self.visitor.is_none() {
            plain_file_fast_path(
                self.walker,
                frame.task.root,
                depth + 1,
                &frame.scratch.listing,
                dir_ctx,
            )
        } else {
            PlainFileFastPath::Disabled
        };
        #[cfg(unix)]
        let dir_bytes = path.as_os_str().as_encoded_bytes();
        #[cfg(unix)]
        let needs_sep = needs_separator_before_name(dir_bytes);
        while frame.next_entry < frame.scratch.listing.len() {
            // A `Verdict::Stop` is this walk's own decision, already on a local
            // field, and is honoured on the very next entry. The caller's token
            // is polled every [`CANCELLATION_STRIDE`] entries instead of every
            // one, which is what costs a load through the shared `Arc`.
            if self.cancelled
                || (frame.next_entry.is_multiple_of(CANCELLATION_STRIDE)
                    && self.check_cancellation())
            {
                return self.finish_directory(frame);
            }
            // The entry's path exists only for as long as it is being decided
            // about; anything that outlives that copies it out.
            let index = frame.next_entry;
            frame.next_entry += 1;
            let entry = frame.scratch.listing.entry(index);
            #[cfg(unix)]
            if !matches!(fast_plain, PlainFileFastPath::Disabled)
                && !entry.is_dir()
                && !entry.is_symlink()
            {
                let name_bytes = entry.name().as_encoded_bytes();
                if name_bytes.first() != Some(&b'.') {
                    if matches!(fast_plain, PlainFileFastPath::EmitAll)
                        || self.walker.may_include_file(frame.task.root, name_bytes)
                    {
                        self.collector.push_plain_file(
                            self.walker,
                            frame.task.root,
                            dir_bytes,
                            needs_sep,
                            name_bytes,
                            depth + 1,
                        );
                    }
                    continue;
                }
            }
            // Most entries of an extension-only query end here, before their
            // path is assembled.
            if rejected_by_extension(self.walker, frame.task.root, &frame.scratch.listing, entry) {
                continue;
            }
            push_entry_name(&mut frame.scratch.path, entry.name());
            let action = classify_entry(
                self.walker,
                backend,
                &frame.scratch.path,
                entry,
                &frame.ignores,
                depth,
                TraversalContext {
                    root: frame.task.root,
                    ancestors: &frame.task.ancestors,
                    listing: &frame.scratch.listing,
                    glob_bytes_scratch: &mut frame.scratch.glob_bytes,
                    ignore_scratch: &mut self.ignore_scratch,
                    extension_prefiltered: true,
                    dir_has_hidden: dir_ctx.dir_has_hidden,
                    exact_recursive_dir: dir_ctx.exact_recursive_dir,
                },
            );
            match action {
                EntryAction::Skip => reset_to_directory(&mut frame.scratch.path, path),
                EntryAction::Emit(entry) => {
                    self.emit(&frame.scratch.path, entry);
                    reset_to_directory(&mut frame.scratch.path, path);
                }
                EntryAction::Descend(task) => {
                    reset_to_directory(&mut frame.scratch.path, path);
                    frame.suspend(backend);
                    pending.push(SerialTask::Resume(frame));
                    pending.push(SerialTask::Directory(task));
                    return Ok(());
                }
                // The visitor is asked before the subtree is walked, because
                // its verdict may prune it. A kept directory is still recorded
                // after its subtree, the depth-first result order this
                // frontend has always exposed, so its path must now outlive
                // the paused frame.
                EntryAction::DescendAndEmit(entry, task) => {
                    let root = Arc::clone(&self.walker.roots[entry.root].shared);
                    let entry = self.spare.build_entry(&frame.scratch.path, root, entry);
                    reset_to_directory(&mut frame.scratch.path, path);
                    let (kept, descend) = self.decide(entry);
                    if !descend {
                        // Pruned or stopped: the task is dropped unopened. A
                        // stop ends this listing at the next entry.
                        continue;
                    }
                    frame.suspend(backend);
                    pending.push(SerialTask::Resume(frame));
                    if let Some(entry) = kept {
                        pending.push(SerialTask::Record(entry));
                    }
                    pending.push(SerialTask::Directory(task));
                    return Ok(());
                }
                EntryAction::Failed { failure, descend } => {
                    reset_to_directory(&mut frame.scratch.path, path);
                    if let Err(error) =
                        self.handle_error(failure.operation, failure.path, failure.source, false)
                    {
                        self.finish_directory(frame)?;
                        return Err(error);
                    }
                    if let Some(task) = descend {
                        frame.suspend(backend);
                        pending.push(SerialTask::Resume(frame));
                        pending.push(SerialTask::Directory(task));
                        return Ok(());
                    }
                }
            }
        }
        while let Some(error) = frame.scratch.listing.take_deferred_error() {
            if self.check_cancellation() {
                break;
            }
            if let Err(error) = self.handle_error(
                WalkOperation::ReadDir,
                error.path,
                error.source.into_io_error(),
                false,
            ) {
                self.finish_directory(frame)?;
                return Err(error);
            }
        }
        self.finish_directory(frame)
    }

    fn finish_directory(&mut self, frame: DirectoryFrame) -> Result<(), WalkError> {
        self.ignore_scratch
            .reset_for_reuse(MAX_RETAINED_SCRATCH_BYTES);
        recycle_scratch(&mut self.scratch, frame.scratch);
        Ok(())
    }

    fn handle_error(
        &mut self,
        operation: WalkOperation,
        path: PathBuf,
        source: std::io::Error,
        is_root: bool,
    ) -> Result<(), WalkError> {
        let error = WalkError::new(operation, path, source);
        match self.walker.error_policy {
            ErrorPolicy::Abort => Err(error),
            ErrorPolicy::Skip if !is_root => Ok(()),
            ErrorPolicy::Skip | ErrorPolicy::Collect => {
                self.errors.push(error);
                Ok(())
            }
        }
    }

    fn check_cancellation(&mut self) -> bool {
        if self.cancelled {
            return true;
        }
        self.cancelled = self
            .walker
            .cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled);
        self.cancelled
    }
}

fn should_skip_git_directory(walker: &Walker, name: &OsStr) -> bool {
    walker.respect_git_ignore && !walker.options.keep_git_dir && name == ".git"
}

/// Crate version exposed for build and integration diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        collections::{HashMap, HashSet},
        fs,
        path::{Path, PathBuf},
        process::Command,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::{SystemTime, UNIX_EPOCH},
    };

    /// A listing given its root's filter drops only plain files no include
    /// can accept, counts them, and keeps directories, links and every name
    /// with a leading period (the ignore files a walk looks for).
    #[test]
    fn a_prefiltered_listing_drops_only_rejected_plain_files() {
        let mut walker = Walker::new(".").include("**/*.ts").expect("valid include");
        walker.prepare_walk();
        let mut listing = super::Listing::default();
        listing.set_prefilter(&walker.roots[0].file_filter);
        listing.admit(std::ffi::OsStr::new("a.ts"), false, false);
        listing.admit(std::ffi::OsStr::new("b.js"), false, false);
        listing.admit(std::ffi::OsStr::new("lib.js"), true, false);
        listing.admit(std::ffi::OsStr::new("link.js"), false, true);
        listing.admit(std::ffi::OsStr::new(".GITIGNORE"), false, false);
        listing.admit(std::ffi::OsStr::new(".ignore"), false, false);
        let kept = listing
            .entries()
            .iter()
            .map(|entry| entry.name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(kept, ["a.ts", "lib.js", "link.js", ".GITIGNORE", ".ignore"]);
        assert_eq!(listing.listed(), 6);
        assert_eq!(listing.present_git_ignore_files(), [true, true]);

        listing.clear();
        assert_eq!(listing.listed(), 0);
        let unfiltered = Walker::new(".");
        listing.set_prefilter(&unfiltered.roots[0].file_filter);
        listing.admit(std::ffi::OsStr::new("b.js"), false, false);
        assert_eq!(
            listing.entries().len(),
            1,
            "an unprepared walker filters nothing"
        );
    }

    /// The merged extension filter a walk builds must give every name the
    /// answer the includes give one by one.
    #[test]
    fn merged_extension_filter_agrees_with_each_include() {
        let include_sets: &[&[&str]] = &[
            &["**/*.{ts,tsx}"],
            &["**/*.rs", "src/**/*.toml"],
            &["**/*.tar.gz", "**/*.gz"],
            &["**/*.longextension"],
            &["**/*.rs", "src/**"],
            &["**/*.{c,h}", "**/*.S"],
        ];
        let names: &[&[u8]] = &[
            b"",
            b"ts",
            b".ts",
            b"a.ts",
            b"a.TS",
            b"a.tsx",
            b"view-1.tsx",
            b"x.d.ts",
            b"chunk-12.js",
            b"Cargo.toml",
            b"lib.rs",
            b"lib.RS",
            b"a.tar.gz",
            b"gz",
            b".gz",
            b"file.longextension",
            b"a.longextensio",
            b"main.c",
            b"main.C",
            b"entry.S",
            b"x.s",
            b"README",
            b"dir/a.ts",
            b"dir.ts/README",
        ];
        for includes in include_sets {
            for case_insensitive in [false, true] {
                let mut walker = Walker::new(".");
                for include in *includes {
                    walker = walker.include(include).expect("valid include");
                }
                let walker = walker
                    .case_insensitive(case_insensitive)
                    .expect("valid recompilation");
                let mut prepared = walker.clone();
                prepared.prepare_walk();
                assert!(
                    !matches!(prepared.roots[0].file_filter, super::FileFilter::Unprepared),
                    "a walk always merges the filter"
                );
                for name in names {
                    assert_eq!(
                        prepared.may_include_file(0, name),
                        walker.may_include_file(0, name),
                        "{includes:?}, case_insensitive {case_insensitive}, {:?}",
                        String::from_utf8_lossy(name)
                    );
                }
            }
        }
    }

    use super::{
        CancellationToken, DirectoryFrame, DirectoryScratch, ErrorPolicy, Pattern, PatternOptions,
        SerialTask, TraversalPattern, Verdict, WalkEntry, WalkEntryKind, WalkOptions, WalkStream,
        Walker, WildcardMode, ends_with_extension, exclude_pattern_options, glob_path_bytes,
        literal_extension, literal_pattern_root, push_entry_name, shares_a_line_of_descent,
        traversal_pattern_options,
    };

    #[test]
    fn push_entry_name_follows_path_buf_push() {
        // The drive spellings are ordinary relative names off Windows, and
        // there a bare drive takes no separator (#436).
        for root in [
            "", "/", ".", "./", "dir", "dir/", "/a/b", "a//b", "C:", "c:", "C:.", "C:/", "C:\\",
            "C:x", "1:",
        ] {
            let mut expected = PathBuf::from(root);
            expected.push("name.rs");
            let mut actual = PathBuf::from(root);
            push_entry_name(&mut actual, std::ffi::OsStr::new("name.rs"));
            assert_eq!(actual, expected, "root {root:?}");
        }
    }

    /// The component walk that stands in for byte slicing where an `OsStr`
    /// cannot be sliced safely lands on the same suffix as the slice.
    #[test]
    fn component_suffix_agrees_with_the_byte_offset() {
        for root in [
            "", "/", ".", "./", ".//", "dir", "dir/", "dir//", "/a/b", "a//b/", "a/.", "a/./",
            "./a/../b", "..", "../..", "C:", "C:.", "C:/",
        ] {
            let root = Path::new(root);
            let start = super::RootPlan::relative_start(root);
            for relative in ["x", ".x", "x/y", "x/.y/z", "..x"] {
                let mut path = root.to_path_buf();
                let mut native_relative = PathBuf::new();
                for name in relative.split('/') {
                    push_entry_name(&mut path, std::ffi::OsStr::new(name));
                    push_entry_name(&mut native_relative, std::ffi::OsStr::new(name));
                }
                let bytes = path.as_os_str().as_encoded_bytes();
                assert_eq!(
                    super::path_suffix_by_components(&path, start)
                        .as_os_str()
                        .as_encoded_bytes(),
                    &bytes[start..],
                    "root {root:?}, relative {relative:?}"
                );
                assert_eq!(
                    super::path_from(&path, start).as_os_str(),
                    native_relative.as_os_str(),
                    "root {root:?}, relative {relative:?}"
                );
            }
        }
    }

    /// `relative_path` is the spelling the walker's patterns saw, whatever the
    /// root's spelling, and a pattern compiled in the walker's dialect agrees
    /// with the walk about it.
    #[test]
    fn relative_path_is_what_the_walker_patterns_matched() {
        let fixture = Fixture::new();
        for file in ["a/b/lib.rs", "a/b/.hidden.rs", "a/notes.md", "top.rs"] {
            fixture.write(file);
        }
        let base = fixture.root.as_os_str().to_owned();
        let spell = |suffix: &str| {
            let mut root = base.clone();
            root.push(suffix);
            PathBuf::from(root)
        };
        let separator = std::path::MAIN_SEPARATOR_STR;
        let spellings = [
            spell(""),
            spell(separator),
            spell(&format!("{separator}{separator}")),
            spell(&format!("{separator}.")),
            spell(&format!("{separator}.{separator}")),
            spell(&format!("{separator}a{separator}..")),
            spell(&format!(
                "{separator}a{separator}{separator}b{separator}..{separator}.."
            )),
        ];
        let expected_all = [
            "a",
            "a/b",
            "a/b/.hidden.rs",
            "a/b/lib.rs",
            "a/notes.md",
            "top.rs",
        ]
        .map(PathBuf::from);
        for root in &spellings {
            let all = Walker::new(root)
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("unfiltered walk succeeds");
            assert!(all.errors().is_empty(), "root {root:?}: {:?}", all.errors());
            let relative = all
                .entries()
                .iter()
                .map(|entry| {
                    assert_eq!(entry.root(), root.as_path());
                    assert_eq!(entry.root().join(entry.relative_path()), entry.path());
                    let path = entry.path().as_os_str().as_encoded_bytes();
                    let tail = entry.relative_path().as_os_str().as_encoded_bytes();
                    assert!(path.ends_with(tail) && !tail.is_empty());
                    entry.relative_path().to_path_buf()
                })
                .collect::<Vec<_>>();
            assert_eq!(relative, expected_all, "root {root:?}");

            for glob in [
                "**/*.rs",
                "a/*",
                "*.rs",
                "a/**",
                "**/b/*.rs",
                "{top,a/b/lib}.rs",
            ] {
                let matcher = Pattern::compile(glob, PatternOptions::walker())
                    .expect("the test pattern compiles");
                let selected = Walker::new(root)
                    .include(glob)
                    .expect("the walker accepts the test pattern")
                    .options(WalkOptions::default().sort(true))
                    .collect()
                    .expect("filtered walk succeeds");
                let walked = selected
                    .entries()
                    .iter()
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect::<Vec<_>>();
                let matched = all
                    .entries()
                    .iter()
                    .filter(|entry| {
                        matcher.is_match_glob_path(ferralk_glob::path_bytes(entry.relative_path()))
                    })
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect::<Vec<_>>();
                assert_eq!(walked, matched, "root {root:?}, include {glob:?}");
            }
        }
    }

    #[test]
    fn walk_entry_debug_prints_its_root_as_a_path() {
        let fixture = Fixture::new();
        fixture.write("lib.rs");
        let result = Walker::new(&fixture.root).collect().expect("walk succeeds");
        let entry = &result.entries()[0];
        let debug = format!("{entry:?}");
        assert!(
            debug.contains(&format!("root: {:?}", fixture.root)),
            "{debug}"
        );
        assert_eq!(entry.clone().into_path(), entry.path());
    }

    #[test]
    fn io_kind_is_the_kind_of_the_source() {
        let fixture = Fixture::new();
        let missing = fixture.root.join("missing");
        let result = Walker::new(&missing)
            .collect()
            .expect("collect keeps the error");
        let error = &result.errors()[0];
        let source = std::error::Error::source(error)
            .and_then(|cause| cause.downcast_ref::<std::io::Error>())
            .expect("the source is an io::Error");
        assert_eq!(error.io_kind(), source.kind());
        assert_eq!(error.io_kind(), std::io::ErrorKind::NotFound);
    }

    /// Iterating a result yields its entries as `Ok` in order, then its errors
    /// as `Err` in order, owned and borrowed alike, and says how many are left.
    #[test]
    fn walk_result_iterates_entries_then_errors() {
        let fixture = Fixture::new();
        for file in ["a.rs", "b.rs", "c/d.rs"] {
            fixture.write(file);
        }
        let missing = [
            fixture.root.join("missing-1"),
            fixture.root.join("missing-2"),
        ];
        let walk = || {
            Walker::new(&fixture.root)
                .add_roots(missing.clone())
                .expect("roots are accepted")
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("collect keeps the errors")
        };
        let result = walk();
        let entries = result
            .entries()
            .iter()
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<_>>();
        let errors = result
            .errors()
            .iter()
            .map(|error| error.path().to_path_buf())
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 4);
        assert_eq!(errors.len(), 2);

        let mut borrowed = (&result).into_iter();
        assert_eq!(borrowed.len(), 6);
        assert_eq!(borrowed.size_hint(), (6, Some(6)));
        let borrowed_items = borrowed
            .by_ref()
            .map(|item| match item {
                Ok(entry) => Ok(entry.path().to_path_buf()),
                Err(error) => Err(error.path().to_path_buf()),
            })
            .collect::<Vec<_>>();
        assert_eq!(borrowed.len(), 0);
        assert!(borrowed.next().is_none(), "the iterator is fused");

        let mut owned = walk().into_iter();
        assert_eq!(owned.len(), 6);
        let first = owned.next();
        assert!(matches!(first, Some(Ok(_))));
        assert_eq!(owned.len(), 5);
        let owned_items = first
            .into_iter()
            .chain(owned.by_ref())
            .map(|item| {
                item.map(WalkEntry::into_path)
                    .map_err(|error| error.path().to_path_buf())
            })
            .collect::<Vec<_>>();
        assert!(owned.next().is_none(), "the iterator is fused");

        let expected = entries
            .into_iter()
            .map(Ok)
            .chain(errors.into_iter().map(Err))
            .collect::<Vec<_>>();
        assert_eq!(borrowed_items, expected);
        assert_eq!(owned_items, expected);
    }

    #[test]
    fn extension_check_requires_a_period_before_the_literal_extension() {
        for case_insensitive in [false, true] {
            let ends_with = |path: &[u8], extension: &[u8]| {
                ends_with_extension(path, extension, case_insensitive)
            };
            assert!(ends_with(b"src/lib.rs", b"rs"));
            assert!(ends_with(b"lib.rs", b"rs"));
            assert!(ends_with(b".rs", b"rs"));
            assert!(ends_with(b"types.d.ts", b"ts"));
            assert!(!ends_with(b"rs", b"rs"));
            assert!(!ends_with(b"lib.rsx", b"rs"));
            assert!(!ends_with(b"lib.ts", b"tsx"));
            assert!(!ends_with(b"librs", b"rs"));
            assert!(!ends_with(b"dir.rs/main", b"rs"));
            assert!(!ends_with(b"", b"rs"));
            assert_eq!(ends_with(b"src/LIB.RS", b"rs"), case_insensitive);
            assert_eq!(ends_with(b"lib.Rs", b"rS"), case_insensitive);
        }
        // Folding is ASCII-only, as the matcher's is.
        assert!(!ends_with_extension(
            "a.\u{c9}".as_bytes(),
            "\u{e9}".as_bytes(),
            true
        ));
    }

    #[test]
    fn literal_root_prefilter_folds_only_under_case_insensitive() {
        for case_insensitive in [false, true] {
            let shares =
                |root: &[u8], path: &[u8]| shares_a_line_of_descent(root, path, case_insensitive);
            assert!(shares(b"src", b"src"));
            assert!(shares(b"src/app", b"src"));
            assert!(shares(b"src", b"src/app/main.rs"));
            assert!(!shares(b"src", b"srcfoo"));
            assert!(!shares(b"srcfoo", b"src"));
            assert!(!shares(b"src/app", b"lib"));
            assert_eq!(shares(b"src", b"SRC"), case_insensitive);
            assert_eq!(shares(b"src/app", b"Src"), case_insensitive);
            assert_eq!(shares(b"SRC", b"src/APP/main.rs"), case_insensitive);
            assert!(!shares(b"src", b"SRCfoo"));
        }
    }

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    const HOSTILE_GIT_CONFIG_FIXTURE: &str = "FERRALK_HOSTILE_GIT_CONFIG_FIXTURE";
    const PARENT_ROOT_IGNORE_FIXTURE: &str = "FERRALK_PARENT_ROOT_IGNORE_FIXTURE";
    const RELATIVE_ROOT_IGNORE_FIXTURE: &str = "FERRALK_RELATIVE_ROOT_IGNORE_FIXTURE";
    const RELATIVE_ROOT_SPELLING: &str = "FERRALK_RELATIVE_ROOT_SPELLING";
    #[cfg(unix)]
    const SYMLINK_PARENT_ROOT_FIXTURE: &str = "FERRALK_SYMLINK_PARENT_ROOT_FIXTURE";

    #[test]
    fn walk_stream_keeps_its_unwind_auto_traits() {
        fn assert_unwind_safe<T: std::panic::UnwindSafe + std::panic::RefUnwindSafe>() {}

        assert_unwind_safe::<WalkStream>();
    }

    #[test]
    fn worker_budget_is_bounded_at_both_ends() {
        assert_eq!(Walker::new(".").threads(0).threads, 1);
        assert_eq!(
            Walker::new(".").threads(usize::MAX).threads,
            super::MAX_WORKERS
        );
    }

    #[test]
    fn descriptor_relative_descent_requires_path_independent_options() {
        assert!(Walker::new(".").allows_descriptor_relative_descent());
        assert!(
            Walker::new(".")
                .options(WalkOptions::default().files_only(true))
                .allows_descriptor_relative_descent(),
            "kind filters use the listing unless symlink resolution is requested"
        );
        assert!(
            !Walker::new(".")
                .respect_git_ignore(true)
                .allows_descriptor_relative_descent()
        );
        for options in [
            WalkOptions::default().follow_symlinks(true),
            WalkOptions::default().metadata(true),
            WalkOptions::default().resolve_symlink_kind(true),
            WalkOptions::default().same_file_system(true),
        ] {
            assert!(
                !Walker::new(".")
                    .options(options)
                    .allows_descriptor_relative_descent()
            );
        }
    }

    /// Compiles one walker pattern the way `include` does, in the default
    /// dialect where a wildcard does not cover a leading period.
    fn traversal_pattern(pattern: &[u8]) -> TraversalPattern {
        TraversalPattern::compile(pattern, traversal_pattern_options(false))
            .expect("valid walker pattern")
    }

    /// Compiles one walker pattern the way `exclude` does, where a wildcard
    /// covers a leading period (#424).
    fn exclude_pattern(pattern: &[u8]) -> TraversalPattern {
        TraversalPattern::compile(pattern, exclude_pattern_options()).expect("valid walker pattern")
    }

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let unique = format!(
                "ferralk-test-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .expect("system clock is after unix epoch")
                    .as_nanos(),
                NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
            );
            let root = std::env::temp_dir().join(unique);
            fs::create_dir_all(&root).expect("create fixture root");
            Self { root }
        }

        fn write(&self, relative: impl AsRef<Path>) {
            let path = self.root.join(relative);
            fs::create_dir_all(path.parent().expect("fixture file has parent"))
                .expect("create fixture parent");
            fs::write(path, b"fixture").expect("write fixture file");
        }
    }

    impl Fixture {
        /// The fixture root spelled the way an absolute pattern must spell it:
        /// `/` separators on every platform, drive letter and all. Built at run
        /// time so the absolute-pattern tests are the same test everywhere
        /// rather than one test per platform.
        fn absolute(&self, suffix: &str) -> String {
            let root = String::from_utf8(glob_path_bytes(&self.root).into_owned())
                .expect("the temporary directory is UTF-8 on a test host");
            format!("{root}{suffix}")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    struct FilesystemBackend {
        first: PathBuf,
        second: PathBuf,
        failing: Option<PathBuf>,
        calls: AtomicUsize,
    }

    impl super::DirectoryBackend for FilesystemBackend {
        fn read_directory(
            &self,
            path: &Path,
            follow: bool,
            refuse: bool,
            listing: &mut super::Listing,
        ) -> std::io::Result<()> {
            super::DirectoryBackend::read_directory(
                &super::StdBackend,
                path,
                follow,
                refuse,
                listing,
            )
        }
        fn filesystem_id(&self, path: &Path) -> std::io::Result<u64> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if self.failing.as_deref() == Some(path) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected identity failure",
                ));
            }
            if path == self.first.join("boundary") || path.starts_with(self.second.as_path()) {
                Ok(2)
            } else {
                Ok(1)
            }
        }
        #[cfg(unix)]
        fn filesystem_id_and_cycle_key(
            &self,
            path: &Path,
        ) -> std::io::Result<(u64, super::CycleKey)> {
            let dev = self.filesystem_id(path)?;
            let (_, ino) = self.cycle_key(path)?;
            Ok((dev, (dev, ino)))
        }
    }

    #[test]
    fn filesystem_boundaries_are_per_root_and_identity_errors_obey_policy() {
        let first = Fixture::new();
        let second = Fixture::new();
        first.write("local/one");
        first.write("boundary/hidden");
        second.write("nested/two");
        let mut backend = FilesystemBackend {
            first: first.root.clone(),
            second: second.root.clone(),
            failing: None,
            calls: AtomicUsize::new(0),
        };
        for threads in [1, 4] {
            let walker = Walker::new(&first.root)
                .add_root(&second.root)
                .unwrap()
                .add_root(&first.root)
                .unwrap()
                .threads(threads);
            let default = walker.clone().collect_with(&backend).unwrap();
            assert!(
                default
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("boundary/hidden"))
            );
            assert_eq!(
                backend.calls.load(Ordering::Relaxed),
                0,
                "the default must not query identity"
            );
            let restricted = walker
                .clone()
                .options(WalkOptions::default().same_file_system(true))
                .collect_with(&backend)
                .unwrap();
            assert!(restricted.errors().is_empty());
            assert_eq!(
                restricted
                    .entries()
                    .iter()
                    .filter(|entry| entry.path() == first.root.join("boundary"))
                    .count(),
                2
            );
            assert!(
                !restricted
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("boundary/hidden"))
            );
            assert!(
                restricted
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("nested/two"))
            );
            let fused = walker
                .options(
                    WalkOptions::default()
                        .same_file_system(true)
                        .follow_symlinks(true),
                )
                .collect_with(&backend)
                .unwrap();
            assert!(fused.errors().is_empty());
            assert_eq!(
                fused
                    .entries()
                    .iter()
                    .filter(|entry| entry.path() == first.root.join("boundary"))
                    .count(),
                2
            );
            assert!(
                !fused
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("boundary/hidden"))
            );
            assert!(
                fused
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("nested/two"))
            );
            let visited = Walker::new(&first.root)
                .threads(threads)
                .options(WalkOptions::default().same_file_system(true))
                .walk(&backend, &|_| Verdict::Keep)
                .unwrap();
            assert!(
                visited
                    .entries()
                    .iter()
                    .any(|entry| entry.path() == first.root.join("boundary"))
            );
            assert!(
                !visited
                    .entries()
                    .iter()
                    .any(|entry| entry.path().ends_with("boundary/hidden"))
            );
            backend.calls.store(0, Ordering::Relaxed);
        }
        // A cloned builder never retains an identity from a previous execution.
        let walker =
            Walker::new(&first.root).options(WalkOptions::default().same_file_system(true));
        walker.roots[0].filesystem.set(99).unwrap();
        let fresh = walker.clone().collect_with(&backend).unwrap();
        assert!(
            fresh
                .entries()
                .iter()
                .any(|entry| entry.path().ends_with("local/one"))
        );
        backend.calls.store(0, Ordering::Relaxed);
        let shallow = Walker::new(&first.root)
            .options(WalkOptions::default().same_file_system(true).max_depth(1))
            .collect_with(&backend)
            .unwrap();
        assert!(
            shallow
                .entries()
                .iter()
                .any(|entry| entry.path() == first.root.join("boundary"))
        );
        assert_eq!(
            backend.calls.swap(0, Ordering::Relaxed),
            1,
            "a depth-limited child is never queried"
        );
        let pruned = Walker::new(&first.root)
            .options(WalkOptions::default().same_file_system(true))
            .walk(&backend, &|_| Verdict::Prune)
            .unwrap();
        assert!(pruned.entries().is_empty());
        assert_eq!(
            backend.calls.swap(0, Ordering::Relaxed),
            1,
            "a visitor-pruned child is never queried"
        );
        let files = Walker::new(&first.root)
            .options(
                WalkOptions::default()
                    .same_file_system(true)
                    .files_only(true),
            )
            .collect_with(&backend)
            .unwrap();
        assert!(
            !files
                .entries()
                .iter()
                .any(|entry| entry.path() == first.root.join("boundary"))
        );
        assert!(
            !files
                .entries()
                .iter()
                .any(|entry| entry.path().ends_with("boundary/hidden"))
        );
        for failing in [first.root.clone(), first.root.join("boundary")] {
            backend.failing = Some(failing.clone());
            for threads in [1, 4] {
                for policy in [ErrorPolicy::Collect, ErrorPolicy::Skip, ErrorPolicy::Abort] {
                    let result = Walker::new(&first.root)
                        .threads(threads)
                        .error_policy(policy)
                        .options(WalkOptions::default().same_file_system(true))
                        .collect_with(&backend);
                    if policy == ErrorPolicy::Abort {
                        let error = result.unwrap_err();
                        assert_eq!(error.path(), failing);
                        assert_eq!(error.operation(), super::WalkOperation::Metadata);
                    } else {
                        let result = result.unwrap();
                        let expected =
                            usize::from(policy == ErrorPolicy::Collect || failing == first.root);
                        assert_eq!(result.errors().len(), expected);
                        if failing != first.root {
                            assert!(result.entries().iter().any(|entry| entry.path() == failing));
                        }
                        assert!(
                            !result
                                .entries()
                                .iter()
                                .any(|entry| entry.path().ends_with("boundary/hidden"))
                        );
                    }
                }
            }
        }
    }

    /// What one frontend observed for a walk. Under `Abort` only the operation
    /// that stopped the walk is comparable: which entry loses the race is up to
    /// the traversal order, which the three frontends are free to differ on.
    #[derive(Debug, PartialEq, Eq)]
    enum FrontendOutcome {
        Completed {
            entries: Vec<PathBuf>,
            errors: Vec<(&'static str, PathBuf)>,
        },
        Aborted(&'static str),
    }

    fn error_multiset(errors: &[super::WalkError], root: &Path) -> Vec<(&'static str, PathBuf)> {
        let mut errors = errors
            .iter()
            .map(|error| {
                (
                    error.operation().as_str(),
                    error
                        .path()
                        .strip_prefix(root)
                        .unwrap_or(error.path())
                        .to_path_buf(),
                )
            })
            .collect::<Vec<_>>();
        errors.sort_unstable();
        errors
    }

    fn collect_outcome(
        result: Result<super::WalkResult, super::WalkError>,
        root: &Path,
    ) -> FrontendOutcome {
        match result {
            Ok(result) => {
                let mut entries = relative_paths(result.entries(), root);
                entries.sort_unstable();
                FrontendOutcome::Completed {
                    entries,
                    errors: error_multiset(result.errors(), root),
                }
            }
            Err(error) => FrontendOutcome::Aborted(error.operation().as_str()),
        }
    }

    fn stream_outcome(
        stream: impl IntoIterator<Item = Result<WalkEntry, super::WalkError>>,
        root: &Path,
        policy: ErrorPolicy,
    ) -> FrontendOutcome {
        let mut entries = Vec::new();
        let mut errors = Vec::new();
        for item in stream {
            match item {
                Ok(entry) => entries.push(
                    entry
                        .path()
                        .strip_prefix(root)
                        .expect("entry is rooted in fixture")
                        .to_path_buf(),
                ),
                Err(error) => {
                    if policy == ErrorPolicy::Abort {
                        return FrontendOutcome::Aborted(error.operation().as_str());
                    }
                    errors.push(error);
                }
            }
        }
        entries.sort_unstable();
        FrontendOutcome::Completed {
            entries,
            errors: error_multiset(&errors, root),
        }
    }

    /// Serial `collect`, parallel `collect`, `stream` and `visit` share one
    /// classification pipeline, so they have to report the same entries and the
    /// same errors for the same tree under every policy.
    ///
    /// `visit` is checked twice: keeping everything has to reproduce `collect`
    /// exactly, and filtering in the visitor has to reproduce the same filter
    /// applied to `collect`'s result. The second is the property the API
    /// exists for — a caller moves its predicate into the workers and must get
    /// the same set back.
    fn assert_frontends_agree(label: &str, root: &Path, build: impl Fn() -> Walker) {
        for policy in [ErrorPolicy::Collect, ErrorPolicy::Skip, ErrorPolicy::Abort] {
            let serial = collect_outcome(build().threads(1).error_policy(policy).collect(), root);
            let parallel = collect_outcome(build().threads(4).error_policy(policy).collect(), root);
            let streamed = stream_outcome(build().error_policy(policy).stream(), root, policy);
            assert_eq!(
                parallel, serial,
                "{label}: parallel and serial disagree under {policy:?}"
            );
            assert_eq!(
                streamed, serial,
                "{label}: stream and serial disagree under {policy:?}"
            );
            for threads in [1, 2, 8] {
                let streamed = stream_outcome(
                    build()
                        .threads(threads)
                        .error_policy(policy)
                        .stream_parallel(),
                    root,
                    policy,
                );
                assert_eq!(
                    streamed, serial,
                    "{label}: stream_parallel on {threads} threads and serial disagree under {policy:?}"
                );
            }

            for threads in [1, 4] {
                let visited = collect_outcome(
                    build()
                        .threads(threads)
                        .error_policy(policy)
                        .visit(|_| Verdict::Keep),
                    root,
                );
                assert_eq!(
                    visited, serial,
                    "{label}: keep-everything visit on {threads} threads disagrees under {policy:?}"
                );

                // An arbitrary predicate that splits the tree, applied in the
                // workers here and to the collected list below.
                let keeps = |entry: &WalkEntry| {
                    entry
                        .path()
                        .to_string_lossy()
                        .bytes()
                        .filter(|byte| *byte == b'a')
                        .count()
                        % 2
                        == 0
                };
                let filtered = collect_outcome(
                    build()
                        .threads(threads)
                        .error_policy(policy)
                        .visit(|entry| {
                            if keeps(entry) {
                                Verdict::Keep
                            } else {
                                Verdict::Skip
                            }
                        }),
                    root,
                );
                let expected = match &serial {
                    FrontendOutcome::Aborted(operation) => FrontendOutcome::Aborted(operation),
                    FrontendOutcome::Completed { errors, .. } => {
                        let mut entries = collect_outcome(
                            build().threads(threads).error_policy(policy).collect(),
                            root,
                        );
                        if let FrontendOutcome::Completed {
                            entries: collected, ..
                        } = &mut entries
                        {
                            collected.retain(|path| keeps_relative(path, root, keeps));
                        }
                        match entries {
                            FrontendOutcome::Completed { entries, .. } => {
                                FrontendOutcome::Completed {
                                    entries,
                                    errors: errors.clone(),
                                }
                            }
                            aborted => aborted,
                        }
                    }
                };
                assert_eq!(
                    filtered, expected,
                    "{label}: filtering visit on {threads} threads disagrees under {policy:?}"
                );
            }
        }
    }

    /// Re-applies a visitor predicate to a path `collect_outcome` made relative.
    fn keeps_relative(relative: &Path, root: &Path, keeps: impl Fn(&WalkEntry) -> bool) -> bool {
        let entry = WalkEntry::from_owned(
            root.join(relative),
            super::RootPlan::new(root.to_path_buf()).shared,
            false,
            false,
            0,
            None,
        );
        keeps(&entry)
    }

    /// Builds the root task the way the walk frontends do, for tests that
    /// drive `WalkState` directly.
    fn directory_task(
        walker: &Walker,
        backend: &impl super::DirectoryBackend,
        path: PathBuf,
    ) -> super::RootTask {
        let (ignores, ignore_errors) = super::IgnoreScope::for_root(walker, backend, &path);
        super::RootTask {
            task: super::DirectoryTask {
                path: path.clone(),
                open: super::DirectoryOpen::default(),
                depth: 0,
                root: 0,
                ancestors: super::AncestorChain::default(),
                ignores,
            },
            ignore_errors,
        }
    }

    /// `collect` used to keep one Rust call frame per directory. A mock tree
    /// avoids host path-length limits while still reaching past the depth that
    /// previously exhausted the serial walk's stack.
    #[test]
    fn serial_collect_handles_a_deep_directory_chain_without_recursion() {
        const DEPTH: usize = 4_096;

        struct DeepChainBackend {
            root: PathBuf,
        }

        impl super::DirectoryBackend for DeepChainBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let depth = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root")
                    .components()
                    .count();
                if depth < DEPTH {
                    listing.push("child".as_ref(), true, false);
                }
                Ok(())
            }
        }

        let backend = DeepChainBackend {
            root: PathBuf::from("/serial-deep-chain"),
        };
        let result = Walker::new(&backend.root)
            .threads(1)
            .options(WalkOptions::default().files_only(true))
            .collect_with(&backend)
            .expect("the serial walker does not consume one call frame per directory");

        assert!(
            result.entries().is_empty(),
            "the mock tree has only directories"
        );
        assert!(result.errors().is_empty());
    }

    /// The explicit task stack must model the old recursive call exactly:
    /// finish one directory's subtree, emit that directory, then continue with
    /// its next sibling in the backend's listing order.
    #[test]
    fn serial_unsorted_directories_are_emitted_after_their_own_subtrees() {
        struct OrderedTreeBackend {
            root: PathBuf,
        }

        impl super::DirectoryBackend for OrderedTreeBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root");
                match relative.to_str().expect("fixture paths are UTF-8") {
                    "" => {
                        listing.push("b".as_ref(), true, false);
                        listing.push("a".as_ref(), true, false);
                    }
                    "b" => listing.push("f2.txt".as_ref(), false, false),
                    "a" => listing.push("f1.txt".as_ref(), false, false),
                    other => panic!("unexpected directory read: {other}"),
                }
                Ok(())
            }
        }

        let backend = OrderedTreeBackend {
            root: PathBuf::from("/serial-emission-order"),
        };
        let result = Walker::new(&backend.root)
            .threads(1)
            .collect_with(&backend)
            .expect("mock walk succeeds");

        assert_eq!(
            relative_paths(result.entries(), &backend.root),
            [
                PathBuf::from("b/f2.txt"),
                PathBuf::from("b"),
                PathBuf::from("a/f1.txt"),
                PathBuf::from("a"),
            ]
        );
    }

    /// The serial frontend asks the visitor about a directory before it walks
    /// the subtree, which is what lets `Verdict::Prune` keep it unread, and
    /// still records a kept directory after its subtree, so the result order
    /// above is unchanged.
    #[test]
    fn serial_visit_asks_before_the_subtree_and_never_reads_a_pruned_one() {
        struct PruningBackend {
            root: PathBuf,
        }

        impl super::DirectoryBackend for PruningBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root");
                match relative.to_str().expect("fixture paths are UTF-8") {
                    "" => {
                        listing.push("b".as_ref(), true, false);
                        listing.push("a".as_ref(), true, false);
                        listing.push("c".as_ref(), true, false);
                    }
                    "a" => listing.push("f1.txt".as_ref(), false, false),
                    "c" => listing.push("f3.txt".as_ref(), false, false),
                    "b" => panic!("a pruned directory was read"),
                    other => panic!("unexpected directory read: {other}"),
                }
                Ok(())
            }
        }

        let backend = PruningBackend {
            root: PathBuf::from("/serial-prune-order"),
        };
        let asked = std::sync::Mutex::new(Vec::new());
        let visitor = |entry: &WalkEntry| {
            let relative = entry
                .path()
                .strip_prefix(&backend.root)
                .expect("entry below the root")
                .to_path_buf();
            let verdict = match relative.to_str() {
                Some("b") => Verdict::Prune,
                Some("c") => Verdict::Skip,
                _ => Verdict::Keep,
            };
            asked.lock().expect("visitor lock").push(relative);
            verdict
        };
        let result = Walker::new(&backend.root)
            .threads(1)
            .walk(&backend, &visitor)
            .expect("mock walk succeeds");

        assert_eq!(
            asked.into_inner().expect("visitor lock"),
            [
                PathBuf::from("b"),
                PathBuf::from("a"),
                PathBuf::from("a/f1.txt"),
                PathBuf::from("c"),
                PathBuf::from("c/f3.txt"),
            ]
        );
        assert_eq!(
            relative_paths(result.entries(), &backend.root),
            [
                PathBuf::from("a/f1.txt"),
                PathBuf::from("a"),
                PathBuf::from("c/f3.txt"),
            ]
        );
    }

    /// A stream suspends a wide parent listing around each child instead of
    /// materializing every sibling as a pending directory task.
    #[test]
    fn stream_keeps_a_constant_frontier_for_a_wide_listing() {
        let fixture = Fixture::new();
        for child in 0..300 {
            fs::create_dir_all(fixture.root.join(format!("child-{child:03}")))
                .expect("create child directory");
        }
        let mut stream = Walker::new(&fixture.root).stream();
        let mut peak_capacity = 0;
        while let Some(item) = stream.next() {
            item.expect("fixture walk succeeds");
            peak_capacity = peak_capacity.max(stream.pending.capacity());
        }
        assert!(
            peak_capacity <= 8,
            "a flat listing needs only its frame, child and deferred emission: {peak_capacity}"
        );

        let cancellation = CancellationToken::default();
        let mut stream = Walker::new(&fixture.root)
            .cancellation(cancellation.clone())
            .stream();
        stream
            .next()
            .expect("the wide stream yields before cancellation")
            .expect("fixture walk succeeds");
        assert!(
            stream
                .pending
                .iter()
                .any(|task| matches!(task, SerialTask::Resume(_))),
            "the parent listing is suspended between yields"
        );
        cancellation.cancel();
        assert!(stream.next().is_none());
        assert!(stream.was_cancelled());
    }

    #[test]
    fn stream_discards_partial_listing_after_a_directory_read_error() {
        let fixture = Fixture::new();
        let missing = fixture.root.join("missing");
        let mut stream = Walker::new(&missing)
            .error_policy(ErrorPolicy::Collect)
            .stream();

        // Model a backend that appended an entry before it reported its error.
        let mut scratch = DirectoryScratch::default();
        scratch
            .listing
            .push(std::ffi::OsStr::new("must-not-leak"), false, false);
        stream.scratch.push(scratch);

        assert!(stream.start(&super::SystemBackend));
        let SerialTask::Directory(task) = stream
            .pending
            .pop()
            .expect("the root is queued for reading")
        else {
            panic!("a started stream starts with its root directory task");
        };
        let error = stream
            .prepare_directory(&super::SystemBackend, task)
            .expect("the failed root produces an error")
            .expect_err("a missing root cannot yield an entry");
        assert_eq!(error.operation().as_str(), "read_dir");
        assert!(
            stream
                .scratch
                .last()
                .expect("failed scratch is reusable")
                .listing
                .entries()
                .is_empty()
        );
        assert!(stream.next().is_none(), "partial entries must not leak");
    }

    /// Root-level ancestor ignore-file errors must be delivered even when the
    /// root directory itself cannot be read, matching `collect()` and
    /// `stream_parallel()` under every `ErrorPolicy`.
    #[test]
    fn stream_preserves_root_ignore_errors_when_root_fails() {
        let fixture = Fixture::new();
        // Mark the fixture as a Git repository and write regular ancestor
        // `.gitignore` files that exceed the 100,000-rule safety limit so
        // reading them fails portably on every OS (including when running as
        // root).
        fs::create_dir_all(fixture.root.join(".git")).expect("create .git dir");
        fs::create_dir_all(fixture.root.join("sub")).expect("create sub dir");
        let root_gitignore = fixture.root.join(".gitignore");
        let sub_gitignore = fixture.root.join("sub").join(".gitignore");
        let over_rule_limit = vec![b'\n'; 100_001];
        fs::write(&root_gitignore, &over_rule_limit).expect("write oversized root .gitignore");
        fs::write(&sub_gitignore, &over_rule_limit).expect("write oversized sub .gitignore");
        let missing_root = fixture.root.join("sub").join("missing-root");

        let describe_errors = |errors: &[super::WalkError]| {
            errors
                .iter()
                .map(|error| {
                    (
                        error.operation().as_str().to_owned(),
                        error.path().to_path_buf(),
                    )
                })
                .collect::<Vec<_>>()
        };

        // ErrorPolicy::Collect: both ancestor ignore errors arrive first in
        // order, followed by the root `read_dir` error.
        let expected_collect = vec![
            ("read_ignore".to_owned(), root_gitignore.clone()),
            ("read_ignore".to_owned(), sub_gitignore.clone()),
            ("read_dir".to_owned(), missing_root.clone()),
        ];
        for threads in [1, 4] {
            let collected = Walker::new(&missing_root)
                .threads(threads)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("Collect returns Ok with recorded errors");
            assert!(collected.entries().is_empty());
            assert_eq!(
                describe_errors(collected.errors()),
                expected_collect,
                "collect({threads} threads)"
            );
        }
        let streamed_errors = Walker::new(&missing_root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream()
            .map(|item| item.expect_err("only errors are expected"))
            .collect::<Vec<_>>();
        assert_eq!(
            describe_errors(&streamed_errors),
            expected_collect,
            "stream() must preserve root ignore errors when root fails"
        );
        let parallel_stream_errors = Walker::new(&missing_root)
            .threads(4)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream_parallel()
            .map(|item| item.expect_err("only errors are expected"))
            .collect::<Vec<_>>();
        assert_eq!(
            describe_errors(&parallel_stream_errors),
            expected_collect,
            "stream_parallel() must preserve root ignore errors when root fails"
        );

        // ErrorPolicy::Abort: the first root ignore error aborts before the
        // root directory is opened.
        for threads in [1, 4] {
            let error = Walker::new(&missing_root)
                .threads(threads)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .expect_err("Abort returns the first ignore error");
            assert_eq!(error.operation().as_str(), "read_ignore");
            assert_eq!(error.path(), root_gitignore);
        }
        let stream_abort = Walker::new(&missing_root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .stream()
            .collect::<Vec<_>>();
        assert_eq!(stream_abort.len(), 1);
        let error = stream_abort[0]
            .as_ref()
            .expect_err("Abort yields the first root ignore error");
        assert_eq!(error.operation().as_str(), "read_ignore");
        assert_eq!(error.path(), root_gitignore);

        // ErrorPolicy::Skip: non-root ignore errors are dropped and the root
        // `read_dir` error is still reported.
        let stream_skip = Walker::new(&missing_root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Skip)
            .stream()
            .map(|item| item.expect_err("root error is kept under Skip"))
            .collect::<Vec<_>>();
        assert_eq!(
            describe_errors(&stream_skip),
            vec![("read_dir".to_owned(), missing_root)]
        );
    }

    /// Unwinding suspended serial ancestor frames after `Verdict::Stop` or
    /// cancellation must not call `restore_directory_open` (which would re-open
    /// vanished ancestors and turn a stopped walk into a `ReadDir` error) and
    /// must not drain deferred errors after stopping on the last entry.
    #[test]
    fn serial_resume_skips_restore_directory_open_and_deferred_errors_after_stop_or_cancel() {
        struct SuspendedAncestorBackend {
            root: PathBuf,
            suspend_calls: std::sync::atomic::AtomicUsize,
            after_stop: std::sync::atomic::AtomicBool,
            restore_after_stop_calls: std::sync::atomic::AtomicUsize,
            deferred_on_leaf: bool,
        }

        impl super::DirectoryBackend for SuspendedAncestorBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root")
                    .to_str()
                    .expect("fixture paths are UTF-8")
                    .replace('\\', "/");
                match relative.as_str() {
                    "" => {
                        listing.push("a".as_ref(), true, false);
                        listing.push("after-a.txt".as_ref(), false, false);
                    }
                    "a" => {
                        listing.push("b".as_ref(), true, false);
                        listing.push("after-b.txt".as_ref(), false, false);
                    }
                    "a/b" => {
                        listing.push("c.txt".as_ref(), false, false);
                        if self.deferred_on_leaf {
                            listing.defer_error(
                                path.join("deferred"),
                                std::io::Error::new(
                                    std::io::ErrorKind::PermissionDenied,
                                    "deferred",
                                ),
                            );
                        }
                    }
                    other => panic!("unexpected directory read: {other}"),
                }
                Ok(())
            }

            fn suspend_directory_open(
                &self,
                _listing: &mut super::Listing,
            ) -> Option<super::DirectoryIdentity> {
                self.suspend_calls.fetch_add(1, Ordering::Relaxed);
                #[cfg(any(
                    all(feature = "native-macos", target_os = "macos"),
                    all(feature = "native-linux", target_os = "linux")
                ))]
                {
                    Some((1, 1))
                }
                #[cfg(not(any(
                    all(feature = "native-macos", target_os = "macos"),
                    all(feature = "native-linux", target_os = "linux")
                )))]
                {
                    None
                }
            }

            fn restore_directory_open(
                &self,
                _path: &Path,
                _expected: Option<super::DirectoryIdentity>,
                _refuse_final_symlink: bool,
                _listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                if self.after_stop.load(Ordering::Acquire) {
                    self.restore_after_stop_calls
                        .fetch_add(1, Ordering::Relaxed);
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "suspended ancestor vanished",
                    ));
                }
                Ok(())
            }
        }

        let root = PathBuf::from("/serial-resume-stop");

        for policy in [ErrorPolicy::Abort, ErrorPolicy::Collect] {
            // Verdict::Stop on the sole (and last) entry of `a/b`, which also
            // carries a deferred error, while `a` and `root` are suspended with
            // unvisited siblings.
            let backend = SuspendedAncestorBackend {
                root: root.clone(),
                suspend_calls: std::sync::atomic::AtomicUsize::new(0),
                after_stop: std::sync::atomic::AtomicBool::new(false),
                restore_after_stop_calls: std::sync::atomic::AtomicUsize::new(0),
                deferred_on_leaf: true,
            };
            let result = Walker::new(&root)
                .threads(1)
                .error_policy(policy)
                .walk(&backend, &|entry| {
                    if entry.basename() == Some("c.txt".as_ref()) {
                        backend.after_stop.store(true, Ordering::Release);
                        Verdict::Stop
                    } else {
                        Verdict::Keep
                    }
                })
                .expect("Verdict::Stop must not fail restoring suspended ancestors or draining deferred errors");
            assert_eq!(
                backend.suspend_calls.load(Ordering::Relaxed),
                2,
                "{policy:?}: both `root` and `a` were suspended"
            );
            assert_eq!(
                backend.restore_after_stop_calls.load(Ordering::Relaxed),
                0,
                "{policy:?}: restore_directory_open must not run after Verdict::Stop"
            );
            assert!(result.was_cancelled(), "{policy:?}");
            assert!(
                result.errors().is_empty(),
                "{policy:?}: {:?}",
                result.errors()
            );

            // External cancellation fired on the last entry of `a/b` (so `a/b`
            // finishes its loop before the next stride check, and suspended
            // ancestors `a` and `root` are unwound).
            let backend = SuspendedAncestorBackend {
                root: root.clone(),
                suspend_calls: std::sync::atomic::AtomicUsize::new(0),
                after_stop: std::sync::atomic::AtomicBool::new(false),
                restore_after_stop_calls: std::sync::atomic::AtomicUsize::new(0),
                deferred_on_leaf: true,
            };
            let token = CancellationToken::default();
            let walk_token = token.clone();
            let result = Walker::new(&root)
                .threads(1)
                .error_policy(policy)
                .cancellation(walk_token)
                .walk(&backend, &|entry| {
                    if entry.basename() == Some("c.txt".as_ref()) {
                        backend.after_stop.store(true, Ordering::Release);
                        token.cancel();
                    }
                    Verdict::Keep
                })
                .expect("external cancellation must not fail restoring suspended ancestors");
            assert_eq!(
                backend.suspend_calls.load(Ordering::Relaxed),
                2,
                "{policy:?}: both `root` and `a` were suspended"
            );
            assert_eq!(
                backend.restore_after_stop_calls.load(Ordering::Relaxed),
                0,
                "{policy:?}: restore_directory_open must not run after cancellation"
            );
            assert!(result.was_cancelled(), "{policy:?}");
            assert!(
                result.errors().is_empty(),
                "{policy:?}: {:?}",
                result.errors()
            );
        }
    }

    /// Counts what a walk reads, so tests can pin how often it happens.
    #[derive(Default)]
    struct CountingBackend {
        ignore_reads: std::sync::Mutex<HashMap<PathBuf, usize>>,
    }

    impl CountingBackend {
        fn ignore_reads(&self) -> Vec<(PathBuf, usize)> {
            let mut reads = self
                .ignore_reads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .map(|(path, count)| (path.clone(), *count))
                .collect::<Vec<_>>();
            reads.sort_unstable();
            reads
        }
    }

    impl super::DirectoryBackend for CountingBackend {
        fn read_directory(
            &self,
            path: &Path,
            follow_symlinks: bool,
            refuse_final_symlink: bool,
            listing: &mut super::Listing,
        ) -> std::io::Result<()> {
            super::StdBackend.read_directory(path, follow_symlinks, refuse_final_symlink, listing)
        }

        fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
            *self
                .ignore_reads
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .entry(path.to_path_buf())
                .or_default() += 1;
            super::read_in_tree_ignore_file(path)
        }
    }

    /// `entry.path().strip_prefix(root)`. Whenever `root` is the entry's own
    /// root this also holds [`WalkEntry::relative_path`] to the same bytes, so
    /// every walk these helpers read checks the accessor as well.
    fn stripped(entry: &WalkEntry, root: &Path) -> PathBuf {
        let stripped = entry
            .path()
            .strip_prefix(root)
            .expect("entry is rooted in fixture");
        if entry.root() == root {
            assert_eq!(
                entry.relative_path().as_os_str(),
                stripped.as_os_str(),
                "relative_path of {:?} under root {:?}",
                entry.path(),
                entry.root(),
            );
        }
        stripped.to_path_buf()
    }

    fn relative_paths(entries: &[WalkEntry], root: &Path) -> Vec<PathBuf> {
        entries.iter().map(|entry| stripped(entry, root)).collect()
    }

    fn relative_paths_and_depths(entries: &[WalkEntry], root: &Path) -> Vec<(PathBuf, usize)> {
        entries
            .iter()
            .map(|entry| (stripped(entry, root), entry.depth()))
            .collect()
    }

    fn rooted_relative_paths(entries: &[WalkEntry]) -> Vec<(PathBuf, PathBuf)> {
        let mut paths = entries
            .iter()
            .map(|entry| (entry.root().to_path_buf(), stripped(entry, entry.root())))
            .collect::<Vec<_>>();
        paths.sort_unstable();
        paths
    }

    type RootFilterSources = (Vec<Vec<u8>>, Vec<Vec<u8>>);

    fn configured_filter_sources(walker: &Walker) -> Vec<RootFilterSources> {
        walker
            .roots
            .iter()
            .map(|root| {
                (
                    root.includes
                        .iter()
                        .map(|pattern| pattern.source.clone())
                        .collect(),
                    root.excludes
                        .iter()
                        .map(|pattern| pattern.source.clone())
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn include_exclude_and_sort_are_applied_to_relative_paths() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/lib.txt");
        fixture.write("target/generated.rs");

        let result = Walker::new(&fixture.root)
            .include("**/*.rs")
            .expect("valid include")
            .exclude("**/target/**")
            .expect("valid exclude")
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");

        assert_eq!(
            relative_paths(result.entries(), &fixture.root),
            vec![PathBuf::from("src/main.rs")]
        );
        assert!(result.errors().is_empty());
    }

    /// `**` is recursive only as a whole path component (#419): an include
    /// does not select a name that merely ends in its literal, and a covering
    /// exclude neither prunes nor drops a directory whose name only ends in it.
    #[test]
    fn double_star_includes_and_excludes_match_whole_components_only() {
        let fixture = Fixture::new();
        for path in [
            "x",
            "sx",
            "a/x",
            "a/sx",
            "node_modules/a.js",
            "pkg/node_modules/b.js",
            "my_node_modules/c.js",
            "pkg/my_node_modules/d.js",
        ] {
            fixture.write(path);
        }

        for (threads, mode) in [
            (1, WildcardMode::ComponentScoped),
            (4, WildcardMode::ComponentScoped),
            (1, WildcardMode::SeparatorCrossing),
        ] {
            let included = Walker::new(&fixture.root)
                .threads(threads)
                .wildcard_mode(mode)
                .include("**/x")
                .expect("valid include")
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                relative_paths(included.entries(), &fixture.root),
                [PathBuf::from("a/x"), PathBuf::from("x")],
                "threads = {threads}, {mode:?}"
            );

            let excluded = Walker::new(&fixture.root)
                .threads(threads)
                .wildcard_mode(mode)
                .include("**/*.js")
                .expect("valid include")
                .exclude("**/node_modules/**")
                .expect("valid exclude")
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                relative_paths(excluded.entries(), &fixture.root),
                [
                    PathBuf::from("my_node_modules/c.js"),
                    PathBuf::from("pkg/my_node_modules/d.js"),
                ],
                "threads = {threads}, {mode:?}"
            );
        }

        let scoped = WildcardMode::ComponentScoped;
        let exclude = exclude_pattern(b"**/node_modules/**");
        assert!(exclude.covers_subtree(b"node_modules", scoped));
        assert!(exclude.covers_subtree(b"pkg/node_modules", scoped));
        assert!(
            exclude.covers_subtree(b".cache/node_modules", scoped),
            "an exclude's `**` reaches below a hidden directory (#424)"
        );
        assert!(!exclude.covers_subtree(b"my_node_modules", scoped));
        assert!(!exclude.covers_subtree(b"pkg/my_node_modules", scoped));
        assert!(
            !exclude.covers_subtree(b"my_node_modules", WildcardMode::SeparatorCrossing),
            "the crossing reading applies the same component rule to `**`"
        );
        // Behind an escaped separator `**` is no component, so the exclude
        // covers no subtree, whatever its literal prefix spells.
        let escaped = traversal_pattern(br"a\/**");
        assert!(!escaped.covers_subtree(br"a\", scoped));
        assert!(!escaped.covers_subtree(b"a", scoped));
        assert!(traversal_pattern(br"a\\/**").covers_subtree(br"a\", scoped));
    }

    /// A group in front of a trailing `/**` excludes the directory it names,
    /// as the inlined `a/**` does, so the walk prunes exactly what the
    /// exclude matches (#422). The subtree cover used to close `a` while the
    /// matcher kept `a`. Excludes reach hidden names since #424, so `a/.h` is
    /// excluded either way; what the cover must not do is drop `a` itself.
    #[test]
    fn a_group_before_a_trailing_double_star_excludes_the_directory_it_covers() {
        let fixture = Fixture::new();
        for path in ["a/.h/f", "a/x/f", "b/y", "c/z", "ab/f"] {
            fixture.write(path);
        }
        for (threads, mode) in [
            (1, WildcardMode::ComponentScoped),
            (4, WildcardMode::ComponentScoped),
            (1, WildcardMode::SeparatorCrossing),
        ] {
            for exclude in [
                "@(a|b)/**",
                "a/@(**)",
                "?(a|b)/**",
                "+(a|b)/**",
                "a/**/**",
                "@(a/**)/**",
            ] {
                let result = Walker::new(&fixture.root)
                    .threads(threads)
                    .wildcard_mode(mode)
                    .exclude(exclude)
                    .expect("valid exclude")
                    .options(WalkOptions::default().sort(true))
                    .collect()
                    .expect("walk succeeds");
                let mut expected = vec!["ab", "ab/f", "c", "c/z"];
                if exclude == "a/@(**)" {
                    expected = vec!["ab", "ab/f", "b", "b/y", "c", "c/z"];
                }
                if exclude == "+(a|b)/**" {
                    // `ab` is two repetitions of the group.
                    expected = vec!["c", "c/z"];
                }
                if exclude.ends_with("/**/**") || exclude == "@(a/**)/**" {
                    // `a/**/**` refuses `a` itself, so `a` is kept and
                    // opened; everything below it is excluded, hidden
                    // entries included (#424).
                    expected = vec!["a", "ab", "ab/f", "b", "b/y", "c", "c/z"];
                }
                assert_eq!(
                    relative_paths(result.entries(), &fixture.root),
                    expected.iter().map(PathBuf::from).collect::<Vec<_>>(),
                    "{exclude}, threads = {threads}, {mode:?}"
                );
            }
        }

        // Wherever a subtree cover holds, the exclude matches the directory
        // itself, so pruning below it never drops an entry the exclude does
        // not reach.
        let candidates: &[&[u8]] = &[b"a", b"b", b"ab", b"a/x", b"x/a", b".h", b"a/.h"];
        for source in [
            "@(a|b)/**",
            "!(b)/**",
            "*(a)/**",
            "?(a)/**",
            "**/@(a|x)/**",
            "@(**)/a/**",
            "@(a/**)/**",
            "x/@(**|a)/**",
        ] {
            let pattern = exclude_pattern(source.as_bytes());
            for &candidate in candidates {
                for mode in [
                    WildcardMode::ComponentScoped,
                    WildcardMode::SeparatorCrossing,
                ] {
                    if pattern.covers_subtree(candidate, mode) {
                        assert!(
                            pattern.matches(candidate, true, mode),
                            "{source} covers {} without matching it ({mode:?})",
                            String::from_utf8_lossy(candidate)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn borrowed_pattern_lists_keep_the_builder_and_filter_every_frontend() {
        let fixture = Fixture::new();
        let alpha = fixture.root.join("alpha");
        let beta = fixture.root.join("beta");
        for root in ["alpha", "beta"] {
            fixture.write(format!("{root}/src/keep.rs"));
            fixture.write(format!("{root}/src/remove.rs"));
            fixture.write(format!("{root}/src/ignore.txt"));
            fixture.write(format!("{root}/.hidden.rs"));
        }

        let mut walker = Walker::new(&alpha)
            .add_root(&beta)
            .expect("valid second root")
            .match_hidden(true)
            .wildcard_mode(WildcardMode::SeparatorCrossing)
            .options(WalkOptions::default().files_only(true).sort(true));

        walker
            .try_include("*.rs")
            .expect("first supplied include is valid");
        let before_bad_include = walker.clone();
        assert!(walker.try_include("[a").is_err());
        assert_eq!(walker.include_sources, before_bad_include.include_sources);
        assert_eq!(walker.exclude_sources, before_bad_include.exclude_sources);
        assert_eq!(
            configured_filter_sources(&walker),
            configured_filter_sources(&before_bad_include),
            "a rejected include must not update any root"
        );
        walker
            .try_include("**/also.rs")
            .expect("a later supplied include still composes");

        walker
            .try_exclude("**/remove.rs")
            .expect("first supplied exclude is valid");
        let before_bad_exclude = walker.clone();
        assert!(walker.try_exclude("[a").is_err());
        assert_eq!(walker.include_sources, before_bad_exclude.include_sources);
        assert_eq!(walker.exclude_sources, before_bad_exclude.exclude_sources);
        assert_eq!(
            configured_filter_sources(&walker),
            configured_filter_sources(&before_bad_exclude),
            "a rejected exclude must not update any root"
        );
        walker
            .try_exclude("**/generated/**")
            .expect("a later supplied exclude still composes");

        let expected = vec![
            (alpha.clone(), PathBuf::from(".hidden.rs")),
            (alpha.clone(), PathBuf::from("src/keep.rs")),
            (beta.clone(), PathBuf::from(".hidden.rs")),
            (beta.clone(), PathBuf::from("src/keep.rs")),
        ];
        for threads in [1, 4] {
            let collected = walker
                .clone()
                .threads(threads)
                .collect()
                .expect("collect succeeds");
            assert_eq!(rooted_relative_paths(collected.entries()), expected);

            let visited = walker
                .clone()
                .threads(threads)
                .visit(|_| Verdict::Keep)
                .expect("visit succeeds");
            assert_eq!(rooted_relative_paths(visited.entries()), expected);
        }
        let streamed = walker
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream succeeds");
        assert_eq!(rooted_relative_paths(&streamed), expected);
    }

    #[test]
    fn source_walk_glob_patterns_filter_recursive_anchored_and_brace_paths() {
        let fixture = Fixture::new();
        fixture.write("src/a.rs");
        fixture.write("src/b.txt");
        fixture.write("src/deep/e.rs");
        fixture.write("lib/c.rs");
        fixture.write("docs/d.md");
        fixture.write("top.rs");
        let options = WalkOptions::default().sort(true);

        let recursive = Walker::new(&fixture.root)
            .include("**/*.rs")
            .expect("valid recursive include")
            .options(options)
            .collect()
            .expect("recursive walk succeeds");
        assert_eq!(
            relative_paths(recursive.entries(), &fixture.root),
            vec![
                PathBuf::from("lib/c.rs"),
                PathBuf::from("src/a.rs"),
                PathBuf::from("src/deep/e.rs"),
                PathBuf::from("top.rs"),
            ]
        );

        let anchored = Walker::new(&fixture.root)
            .include("src/**")
            .expect("valid anchored include")
            .options(options)
            .collect()
            .expect("anchored walk succeeds");
        assert_eq!(
            relative_paths(anchored.entries(), &fixture.root),
            vec![
                PathBuf::from("src"),
                PathBuf::from("src/a.rs"),
                PathBuf::from("src/b.txt"),
                PathBuf::from("src/deep"),
                PathBuf::from("src/deep/e.rs"),
            ]
        );

        let brace = Walker::new(&fixture.root)
            .include("**/*.{md,txt}")
            .expect("valid brace include")
            .options(options)
            .collect()
            .expect("brace walk succeeds");
        assert_eq!(
            relative_paths(brace.entries(), &fixture.root),
            vec![PathBuf::from("docs/d.md"), PathBuf::from("src/b.txt")]
        );
    }

    #[test]
    fn relative_patterns_that_name_no_candidate_are_rejected_with_guidance() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/a.rs");
        fixture.write("src/].rs");
        // Windows normalizes a path component ending in dots, so these two
        // valid matcher strings cannot be represented as fixture paths there.
        #[cfg(not(windows))]
        {
            fixture.write("prefix../bar");
            fixture.write("foo/..suffix/bar");
        }

        for mode in [
            WildcardMode::ComponentScoped,
            WildcardMode::SeparatorCrossing,
        ] {
            for add in [
                |walker: Walker| walker.include("."),
                |walker: Walker| walker.include("./"),
                |walker: Walker| walker.include("src/."),
                |walker: Walker| walker.include("src/./main.rs"),
                |walker: Walker| walker.include("././src/**"),
                |walker: Walker| walker.include("src/../main.rs"),
                |walker: Walker| walker.include("+(dead/../branch)"),
                |walker: Walker| walker.exclude("."),
                |walker: Walker| walker.exclude("./"),
                |walker: Walker| walker.exclude("src/."),
                |walker: Walker| walker.exclude("src/./main.rs"),
                |walker: Walker| walker.exclude("././src/**"),
                |walker: Walker| walker.exclude("src/../main.rs"),
                |walker: Walker| walker.exclude("+(dead/../branch)"),
            ] {
                let error = add(Walker::new(&fixture.root).wildcard_mode(mode))
                    .expect_err("unwalkable relative pattern is refused");
                assert!(
                    error.message().contains("select")
                        || error.message().contains("not normalized")
                        || error.message().starts_with("`..`"),
                    "the rejection explains why the pattern cannot select: {error}"
                );
            }
        }

        // On a relative walk root `/bar` cannot be rewritten as an absolute
        // pattern; on Windows it remains a root-relative empty-leading
        // spelling. Either path must refuse it at pattern-add time.
        for mode in [
            WildcardMode::ComponentScoped,
            WildcardMode::SeparatorCrossing,
        ] {
            assert!(
                Walker::new(".")
                    .wildcard_mode(mode)
                    .include("/bar")
                    .is_err(),
                "include rejects an unselectable leading empty component under {mode:?}"
            );
            assert!(
                Walker::new(".")
                    .wildcard_mode(mode)
                    .exclude("/bar")
                    .is_err(),
                "exclude rejects an unselectable leading empty component under {mode:?}"
            );
        }

        // Dots that are matcher text, rather than slash-delimited path
        // components, remain valid in every mode. In particular this keeps
        // escaped, class and extglob literals out of the path check.
        for pattern in [
            "./src/**",
            "...",
            ".hidden",
            r"\.\.",
            r"src\..\main.rs",
            "[.]",
            "@(..)",
            "src/[[:alpha:]/../].rs",
            "src/[]/../].rs",
            "@(dead/../branch|src/main.rs)",
            "src/[{],a}/../].rs",
            "@(dead/{),x}/../branch|src/main.rs)",
            "prefix@(../bar)",
            "@(foo/..)suffix/bar",
        ] {
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                Walker::new(&fixture.root)
                    .wildcard_mode(mode)
                    .include(pattern)
                    .unwrap_or_else(|error| panic!("{pattern} must stay matcher text: {error}"));
            }
        }

        // Braces expose literal path components to the viability analysis, so
        // their dot forms are rejected. An extglob remains one opaque matcher
        // component; it cannot name `.` or `..` as a walk path component and
        // therefore stays valid while selecting no entry.
        let brace_dot_components = "{.,..}";
        assert!(
            Walker::new(&fixture.root)
                .include(brace_dot_components)
                .is_err(),
            "brace-expanded {brace_dot_components:?} is an unwalkable path spelling"
        );
        for pattern in ["@(.)", "@(..)/x", "?(.)/x"] {
            Walker::new(&fixture.root)
                .include(pattern)
                .unwrap_or_else(|error| panic!("{pattern} remains opaque matcher text: {error}"));
        }

        // A dead extglob arm remains matcher syntax rather than brace-expanded
        // walker input. Character classes use the glob parser's POSIX and
        // leading-`]` grammar, so slash or `..` text stays matcher syntax too.
        // Extglobs retain their component-scoped matching rule, so only the
        // separator-crossing walk reads its slash-containing arm as one path.
        for (pattern, matching_paths, component_scoped_paths) in [
            (
                "@(dead/../branch|src/main.rs)",
                &["src/main.rs"][..],
                &["src/main.rs"][..],
            ),
            (
                "src/[[:alpha:]/../].rs",
                &["src/a.rs"][..],
                &["src/a.rs"][..],
            ),
            ("src/[]/../].rs", &["src/].rs"][..], &["src/].rs"][..]),
            (
                "src/[{],a}/../].rs",
                &["src/a.rs", "src/].rs"][..],
                &["src/a.rs", "src/].rs"][..],
            ),
            (
                "@(dead/{),x}/../branch|src/main.rs)",
                &["src/main.rs"][..],
                &["src/main.rs"][..],
            ),
            (
                "prefix@(../bar)",
                &["prefix../bar"][..],
                &["prefix../bar"][..],
            ),
            (
                "@(foo/..)suffix/bar",
                &["foo/..suffix/bar"][..],
                &["foo/..suffix/bar"][..],
            ),
        ] {
            let matcher = Pattern::compile(pattern, traversal_pattern_options(false))
                .expect("the reviewer regression is valid matcher syntax");
            for matching_path in matching_paths {
                assert!(matcher.is_match(matching_path));
            }
            let matching_paths_on_disk =
                if cfg!(windows) && matches!(pattern, "prefix@(../bar)" | "@(foo/..)suffix/bar") {
                    &[][..]
                } else {
                    matching_paths
                };
            let component_scoped_paths_on_disk =
                if cfg!(windows) && matches!(pattern, "prefix@(../bar)" | "@(foo/..)suffix/bar") {
                    &[][..]
                } else {
                    component_scoped_paths
                };
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                Walker::new(&fixture.root)
                    .wildcard_mode(mode)
                    .exclude(pattern)
                    .expect("the viable group arm is accepted for excludes");
                for threads in [1, 4] {
                    let result = Walker::new(&fixture.root)
                        .wildcard_mode(mode)
                        .threads(threads)
                        .include(pattern)
                        .expect("the viable group arm is accepted")
                        .options(WalkOptions::default().sort(true).files_only(true))
                        .collect()
                        .expect("walk succeeds");
                    let mut expected = if mode == WildcardMode::ComponentScoped {
                        component_scoped_paths_on_disk
                    } else {
                        matching_paths_on_disk
                    }
                    .iter()
                    .map(PathBuf::from)
                    .collect::<Vec<_>>();
                    expected.sort();
                    assert_eq!(
                        relative_paths(result.entries(), &fixture.root),
                        expected,
                        "{pattern} must keep its viable arm under {mode:?} on {threads} threads"
                    );
                }
                let streamed = Walker::new(&fixture.root)
                    .wildcard_mode(mode)
                    .include(pattern)
                    .expect("the viable group arm is accepted")
                    .options(WalkOptions::default().files_only(true))
                    .stream()
                    .collect::<Result<Vec<_>, _>>()
                    .expect("stream succeeds");
                let mut actual = relative_paths(&streamed, &fixture.root);
                actual.sort();
                let mut expected = if mode == WildcardMode::ComponentScoped {
                    component_scoped_paths_on_disk
                } else {
                    matching_paths_on_disk
                }
                .iter()
                .map(PathBuf::from)
                .collect::<Vec<_>>();
                expected.sort();
                assert_eq!(actual, expected);
            }
        }

        for pattern in [
            "src/../main.rs",
            "src/{live,dead}/../main.rs",
            "{..,src}",
            "src/{a,..}",
            "{dead/../branch,src/main.rs}",
            "{dead/[}]]/../x,src/main.rs}",
            "@(dead/[)]]/../x|src/main.rs)",
            "{dead/../branch}",
            "@(dead/../branch)",
            "@(dead|src)/../main.rs",
            "src/@(./a.rs)",
            "@(./a.rs)",
            "src/?(./a.rs)",
            "src/*(./a.rs)",
            "src/?(./a.rs)/bar",
            "src/*(./a.rs)/bar",
            "src/?()/bar",
            "src/*()/bar",
            "?()/bar",
            "*()/bar",
            "src//bar",
            "src/{}/bar",
            "src/{,./a.rs}/bar",
        ] {
            assert!(
                Walker::new(&fixture.root).include(pattern).is_err(),
                "a parser-top-level `..` component stays invalid: {pattern}"
            );
        }
        for mode in [
            WildcardMode::ComponentScoped,
            WildcardMode::SeparatorCrossing,
        ] {
            for pattern in [
                "{..,src}",
                "src/{a,..}",
                "{dead/../branch,src/main.rs}",
                "{dead/[}]]/../x,src/main.rs}",
                "@(dead/[)]]/../x|src/main.rs)",
                "{dead/../branch}",
                "@(dead/../branch)",
                "@(dead|src)/../main.rs",
                "src/@(./a.rs)",
                "@(./a.rs)",
                "src/?(./a.rs)",
                "src/*(./a.rs)",
                "src/?(./a.rs)/bar",
                "src/*(./a.rs)/bar",
                "src/?()/bar",
                "src/*()/bar",
                "?()/bar",
                "*()/bar",
                "src//bar",
                "src/{}/bar",
                "src/{,./a.rs}/bar",
            ] {
                assert!(
                    Walker::new(&fixture.root)
                        .wildcard_mode(mode)
                        .include(pattern)
                        .is_err(),
                    "include rejects parser-top-level `..` under {mode:?}: {pattern}"
                );
                assert!(
                    Walker::new(&fixture.root)
                        .wildcard_mode(mode)
                        .exclude(pattern)
                        .is_err(),
                    "exclude rejects parser-top-level `..` under {mode:?}: {pattern}"
                );
            }
        }
    }

    #[test]
    fn relative_pattern_errors_keep_determinate_component_offsets() {
        for (pattern, offset) in [
            ("src/../main.rs", 4),
            ("src/./main.rs", 4),
            ("src/.", 4),
            ("é/../main.rs", 3),
            ("src/@(./a.rs)", 6),
            ("{src}/../main.rs", 6),
            ("{a,b}/../main.rs", 6),
            ("{a,..}/main.rs", 3),
            ("src/{x}/.", 8),
            // An empty component is reported at the separator that closes it,
            // the one to remove (#400); a trailing one at the separator that
            // opens it.
            ("src//*.ts", 4),
            ("src//bar", 4),
            ("a///b", 2),
            ("src/{}/bar", 6),
            ("src/?()/bar", 7),
            ("a//", 1),
        ] {
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                for error in [
                    Walker::new(".")
                        .wildcard_mode(mode)
                        .include(pattern)
                        .expect_err("unwalkable include is refused"),
                    Walker::new(".")
                        .wildcard_mode(mode)
                        .exclude(pattern)
                        .expect_err("unwalkable exclude is refused"),
                ] {
                    assert_eq!(
                        error.offset(),
                        offset,
                        "{pattern} keeps its component offset under {mode:?}"
                    );
                }
            }
        }

        for pattern in [r"src/\./main.rs", r"src/\../main.rs", "src/@(..)suffix"] {
            Walker::new(".")
                .include(pattern)
                .unwrap_or_else(|error| panic!("{pattern} remains matcher text: {error}"));
        }
    }

    /// Issue #395: the path matchers ignore one leading `./` on every
    /// brace-expanded alternative, so the walker does too. Before, it stripped
    /// the prefix once per pattern source: an all-`./` brace was refused, and
    /// a mixed one was accepted and silently dropped its `./` arms.
    #[test]
    fn a_leading_dot_slash_is_normalized_per_brace_alternative() {
        let fixture = Fixture::new();
        let files = ["docs/d.md", "lib/n.rs", "src/m.rs"];
        for file in files {
            fixture.write(file);
        }
        let both = &["lib/n.rs", "src/m.rs"][..];
        let cases: [(&str, &[&str]); 13] = [
            ("{src/*.rs,lib/*.rs}", both),
            ("{./src/*.rs,lib/*.rs}", both),
            ("{src/*.rs,./lib/*.rs}", both),
            ("{./src/*.rs,./lib/*.rs}", both),
            ("./{src,lib}/*.rs", both),
            ("{./src,lib}/*.rs", both),
            ("{./src,./lib}/**", both),
            ("{./src,./lib}/**/*.rs", both),
            // Nested groups expand before the prefix is looked at.
            ("{{./src,lib}/*.rs,./nothing/*.md}", both),
            ("{./{src,lib}/*.rs,x}", both),
            // An empty arm can expose a `./` that no arm starts with in the
            // source; the expanded alternative is what counts.
            ("{x,}./src/*.rs", &["src/m.rs"][..]),
            ("{./src/m.rs}", &["src/m.rs"][..]),
            // Exactly one prefix per alternative, as the matcher reads it:
            // `././src/*.rs` keeps a `.` component and selects nothing.
            ("./{./src/*.rs,lib/*.rs}", &["lib/n.rs"][..]),
        ];
        let options = WalkOptions::default().sort(true).files_only(true);
        for (pattern, expected) in cases {
            let expected = expected.iter().map(PathBuf::from).collect::<Vec<_>>();
            let matcher = Pattern::compile(pattern, traversal_pattern_options(false))
                .expect("the case is valid matcher syntax");
            let matched = files
                .iter()
                .filter(|file| matcher.is_match_glob_path(file))
                .map(PathBuf::from)
                .collect::<Vec<_>>();
            assert_eq!(matched, expected, "the matcher reading of {pattern}");
            let remaining = files
                .iter()
                .map(PathBuf::from)
                .filter(|file| !expected.contains(file))
                .collect::<Vec<_>>();
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                for threads in [1, 4] {
                    let walker = || {
                        Walker::new(&fixture.root)
                            .wildcard_mode(mode)
                            .threads(threads)
                    };
                    let included = walker()
                        .include(pattern)
                        .unwrap_or_else(|error| panic!("{pattern} is accepted: {error}"))
                        .options(options)
                        .collect()
                        .expect("walk succeeds");
                    assert_eq!(
                        relative_paths(included.entries(), &fixture.root),
                        expected,
                        "include {pattern} under {mode:?} on {threads} threads"
                    );
                    let excluded = walker()
                        .exclude(pattern)
                        .unwrap_or_else(|error| panic!("{pattern} is accepted: {error}"))
                        .options(options)
                        .collect()
                        .expect("walk succeeds");
                    assert_eq!(
                        relative_paths(excluded.entries(), &fixture.root),
                        remaining,
                        "exclude {pattern} under {mode:?} on {threads} threads"
                    );
                }
            }
        }

        // An absolute pattern reaches the same per-alternative reading after
        // its root is rewritten away.
        let absolute = Walker::new(&fixture.root)
            .include(fixture.absolute("/{./src/*.rs,lib/*.rs}"))
            .expect("valid absolute include")
            .options(options)
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(absolute.entries(), &fixture.root),
            both.iter().map(PathBuf::from).collect::<Vec<_>>()
        );
    }

    /// A `./` that does not start an expanded alternative is an ordinary `.`
    /// component to the matcher, so the walker keeps rejecting it when no
    /// alternative is left to select anything, and reports where it is.
    #[test]
    fn a_dot_slash_after_the_first_component_stays_a_dot_component() {
        let fixture = Fixture::new();
        fixture.write("src/a/x.rs");
        fixture.write("src/b/y.rs");

        for (pattern, offset) in [
            ("src/{./a,./b}/*.rs", 5),
            ("{src,lib}/./*.rs", 10),
            ("{./src/./a,./src/./b}/*.rs", 7),
        ] {
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                for error in [
                    Walker::new(&fixture.root)
                        .wildcard_mode(mode)
                        .include(pattern)
                        .expect_err("an unnormalized `.` component is refused"),
                    Walker::new(&fixture.root)
                        .wildcard_mode(mode)
                        .exclude(pattern)
                        .expect_err("an unnormalized `.` component is refused"),
                ] {
                    assert!(
                        error.message().contains("not normalized"),
                        "{pattern}: {error}"
                    );
                    assert_eq!(error.offset(), offset, "{pattern} under {mode:?}");
                }
            }
        }

        // Beside a viable alternative the `.` arm selects nothing, which is
        // also the matcher's verdict for it, so the walk and the matcher agree.
        let pattern = "src/{./a,b}/*.rs";
        let matcher = Pattern::compile(pattern, traversal_pattern_options(false))
            .expect("valid matcher syntax");
        assert!(!matcher.is_match_glob_path("src/a/x.rs"));
        assert!(matcher.is_match_glob_path("src/b/y.rs"));
        let result = Walker::new(&fixture.root)
            .include(pattern)
            .expect("one alternative is viable")
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(result.entries(), &fixture.root),
            vec![PathBuf::from("src/b/y.rs")]
        );
    }

    /// Renders an error and its source chain the way anyhow, eyre and
    /// `std::error::Report` do.
    fn error_chain(error: &dyn std::error::Error) -> String {
        let mut rendered = error.to_string();
        let mut source = error.source();
        while let Some(cause) = source {
            rendered.push_str(": ");
            rendered.push_str(&cause.to_string());
            source = cause.source();
        }
        rendered
    }

    /// `Display` describes the failed operation and its path; the I/O cause is
    /// the error's `source()`, so a reporter walking the chain prints it once
    /// (#400).
    #[test]
    fn walk_error_display_leaves_the_io_cause_to_its_source() {
        let fixture = Fixture::new();
        let missing = fixture.root.join("missing");
        let result = Walker::new(&missing)
            .collect()
            .expect("Collect keeps the root error");
        let [error] = result.errors() else {
            panic!("one root error, got {:?}", result.errors());
        };
        let cause = std::error::Error::source(error).expect("the I/O error is the source");

        assert_eq!(error.to_string(), format!("read_dir {}", missing.display()));
        assert_eq!(
            error_chain(error),
            format!("read_dir {}: {cause}", missing.display())
        );
    }

    /// An empty root is still reported, and the message makes the empty path
    /// visible instead of leaving `read_dir ` with nothing after it (#400).
    #[test]
    fn walk_error_display_spells_an_empty_path() {
        let result = Walker::new("")
            .collect()
            .expect("Collect keeps the root error");
        let [error] = result.errors() else {
            panic!("one root error, got {:?}", result.errors());
        };

        assert_eq!(error.path(), Path::new(""));
        assert_eq!(error.to_string(), r#"read_dir """#);
    }

    #[test]
    fn absolute_pattern_errors_keep_caller_source_offsets() {
        let options = traversal_pattern_options(false);
        for (pattern, root, syntax, offset, invalid) in [
            (
                "/repo/src/[",
                "/repo",
                super::absolute::Syntax::Posix,
                10,
                b'[',
            ),
            (
                "/repo/src/./x",
                "/repo",
                super::absolute::Syntax::Posix,
                10,
                b'.',
            ),
            (
                "/repo/a{b,[}",
                "/repo",
                super::absolute::Syntax::Posix,
                10,
                b'[',
            ),
            (
                "/repo/src/../x",
                "/repo",
                super::absolute::Syntax::Posix,
                10,
                b'.',
            ),
            (
                "/repo/src/{a,..}",
                "/repo",
                super::absolute::Syntax::Posix,
                13,
                b'.',
            ),
            (
                "//?/C:/repo/src/[",
                "//?/C:/repo",
                super::absolute::Syntax::Windows,
                16,
                b'[',
            ),
            (
                "//?/UNC/server/share/src/[",
                "//?/UNC/server/share",
                super::absolute::Syntax::Windows,
                25,
                b'[',
            ),
        ] {
            let error = super::walker_pattern_for_root(
                pattern.as_bytes(),
                root.as_bytes(),
                syntax,
                options,
            )
            .expect_err("the absolute walker pattern is invalid");
            assert_eq!(error.offset(), offset, "{pattern}: {error}");
            assert_eq!(
                pattern.as_bytes().get(error.offset()),
                Some(&invalid),
                "{pattern} points into the caller's source: {error}"
            );
        }
    }

    #[test]
    fn source_rust_glob_patterns_replay_as_walker_filters() {
        // Ported from the root-relative pattern cases in
        // zlob/test/test_rust_glob.zig. The Walker deliberately returns its
        // own entries instead of zlob's C-shaped glob result buffer.
        let fixture = Fixture::new();
        for path in [
            "xyz/x",
            "xyz/y",
            "xyz/z",
            "aaa/tomato/tomato.txt",
            "aaa/tomato/tomoto.txt",
            "bbb/specials/[",
            "bbb/specials/!",
            "bbb/specials/]",
        ] {
            fixture.write(path);
        }
        for path in ["aaa/apple", "aaa/orange"] {
            fs::create_dir_all(fixture.root.join(path)).expect("create source fixture directory");
        }

        let paths_for = |pattern: &str| {
            let result = Walker::new(&fixture.root)
                .threads(1)
                .include(pattern)
                .expect("valid source pattern")
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("source walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(paths_for("aaa"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("./aaa"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("aaa/"), vec![PathBuf::from("aaa")]);
        assert!(paths_for("aaa/tomato/tomato.txt/").is_empty());
        assert!(paths_for("nope").is_empty());
        assert_eq!(paths_for("a*"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("@(a*)"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("a*a"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("*a*a*a*"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("aaa/apple"), vec![PathBuf::from("aaa/apple")]);
        assert_eq!(paths_for("./*"), paths_for("*"));
        assert_eq!(
            paths_for("???/"),
            vec![
                PathBuf::from("aaa"),
                PathBuf::from("bbb"),
                PathBuf::from("xyz"),
            ]
        );
        assert_eq!(
            paths_for("xyz/?"),
            vec![
                PathBuf::from("xyz/x"),
                PathBuf::from("xyz/y"),
                PathBuf::from("xyz/z"),
            ]
        );
        assert_eq!(
            paths_for("aaa/tomato/tom?to.txt"),
            vec![
                PathBuf::from("aaa/tomato/tomato.txt"),
                PathBuf::from("aaa/tomato/tomoto.txt"),
            ]
        );
        assert_eq!(
            paths_for("aaa/*"),
            vec![
                PathBuf::from("aaa/apple"),
                PathBuf::from("aaa/orange"),
                PathBuf::from("aaa/tomato"),
            ]
        );
        let component_local = paths_for("aaa/*");
        let parallel = Walker::new(&fixture.root)
            .threads(4)
            .include("aaa/*")
            .expect("valid source pattern")
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("parallel source walk succeeds");
        assert_eq!(
            relative_paths(parallel.entries(), &fixture.root),
            component_local
        );
        let mut streamed = Walker::new(&fixture.root)
            .include("aaa/*")
            .expect("valid source pattern")
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream source walk succeeds");
        streamed.sort_by(|left, right| left.path().cmp(right.path()));
        assert_eq!(relative_paths(&streamed, &fixture.root), component_local);
        let trailing_directory = paths_for("aaa/");
        let trailing_parallel = Walker::new(&fixture.root)
            .threads(4)
            .include("aaa/")
            .expect("valid trailing directory pattern")
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("parallel trailing directory walk succeeds");
        assert_eq!(
            relative_paths(trailing_parallel.entries(), &fixture.root),
            trailing_directory
        );
        let mut trailing_streamed = Walker::new(&fixture.root)
            .include("aaa/")
            .expect("valid trailing directory pattern")
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream trailing directory walk succeeds");
        trailing_streamed.sort_by(|left, right| left.path().cmp(right.path()));
        assert_eq!(
            relative_paths(&trailing_streamed, &fixture.root),
            trailing_directory
        );
        assert_eq!(
            paths_for("*/*/*.txt"),
            vec![
                PathBuf::from("aaa/tomato/tomato.txt"),
                PathBuf::from("aaa/tomato/tomoto.txt"),
            ]
        );
        assert_eq!(paths_for("aa[a]"), vec![PathBuf::from("aaa")]);
        assert_eq!(paths_for("aa[!b]"), vec![PathBuf::from("aaa")]);
        assert!(paths_for("aa[b]").is_empty());
        assert_eq!(
            paths_for("*/*/t[aob]m?to[.]t[!y]t"),
            vec![
                PathBuf::from("aaa/tomato/tomato.txt"),
                PathBuf::from("aaa/tomato/tomoto.txt"),
            ]
        );
        assert_eq!(
            paths_for("bbb/specials/[[]"),
            vec![PathBuf::from("bbb/specials/["),]
        );
        assert_eq!(
            paths_for("bbb/specials/[]]"),
            vec![PathBuf::from("bbb/specials/]"),]
        );
    }

    #[test]
    fn source_walk_entry_depths_are_relative_component_counts() {
        let fixture = Fixture::new();
        fixture.write("a.txt");
        fixture.write("src/b.txt");
        fixture.write("src/sub/c.txt");
        let options = WalkOptions::default().sort(true);
        let expected = vec![
            (PathBuf::from("a.txt"), 1),
            (PathBuf::from("src"), 1),
            (PathBuf::from("src/b.txt"), 2),
            (PathBuf::from("src/sub"), 2),
            (PathBuf::from("src/sub/c.txt"), 3),
        ];

        let serial = Walker::new(&fixture.root)
            .threads(1)
            .options(options)
            .collect()
            .expect("serial walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .threads(4)
            .options(options)
            .collect()
            .expect("parallel walk succeeds");
        let mut streamed = Walker::new(&fixture.root)
            .options(options)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream succeeds");
        streamed.sort_by(|left, right| left.path().cmp(right.path()));

        assert_eq!(
            relative_paths_and_depths(serial.entries(), &fixture.root),
            expected
        );
        assert_eq!(
            relative_paths_and_depths(parallel.entries(), &fixture.root),
            expected
        );
        assert_eq!(
            relative_paths_and_depths(&streamed, &fixture.root),
            expected
        );

        let a = serial
            .entries()
            .iter()
            .find(|entry| entry.basename() == Some(std::ffi::OsStr::new("a.txt")))
            .expect("a.txt is present");
        assert!(!a.is_dir());
        assert_eq!(a.kind(), WalkEntryKind::File);
        assert_eq!(a.depth(), 1);

        let src = serial
            .entries()
            .iter()
            .find(|entry| entry.basename() == Some(std::ffi::OsStr::new("src")))
            .expect("src is present");
        assert!(src.is_dir());
        assert_eq!(src.kind(), WalkEntryKind::Directory);
        assert_eq!(src.depth(), 1);

        let c = serial
            .entries()
            .iter()
            .find(|entry| entry.basename() == Some(std::ffi::OsStr::new("c.txt")))
            .expect("c.txt is present");
        assert!(!c.is_dir());
        assert_eq!(c.kind(), WalkEntryKind::File);
        assert_eq!(c.depth(), 3);
    }

    /// Depth is now carried down the tree instead of being recounted from each
    /// entry's path. The two have to agree, so the definition it replaced is
    /// the oracle: the components between the walk root and the entry.
    #[test]
    fn carried_depth_matches_the_component_count_it_replaced() {
        let fixture = Fixture::new();
        fixture.write("a.txt");
        fixture.write("one/b.txt");
        fixture.write("one/two/c.txt");
        fixture.write("one/two/three/d.txt");
        fixture.write("one/two/three/four/e.txt");

        for threads in [1, 4] {
            let walked = Walker::new(&fixture.root)
                .threads(threads)
                .collect()
                .expect("walk succeeds");
            assert!(!walked.entries().is_empty());
            for entry in walked.entries() {
                let counted = entry
                    .path()
                    .strip_prefix(&fixture.root)
                    .expect("entry is rooted in the fixture")
                    .components()
                    .count();
                assert_eq!(
                    entry.depth(),
                    counted,
                    "{} on {threads} thread(s)",
                    entry.path().display()
                );
            }
        }
    }

    /// The root-relative part of a path is taken as a byte suffix at a fixed
    /// offset. Deriving that offset by pushing a name is what makes it survive
    /// a root that already ends in a separator, where adding one would put the
    /// slice one byte out.
    #[test]
    fn a_root_with_a_trailing_separator_walks_like_one_without() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/nested/lib.rs");
        let options = WalkOptions::default().sort(true);

        let plain = Walker::new(&fixture.root)
            .threads(1)
            .include("src/**/*.rs")
            .expect("valid include")
            .options(options)
            .collect()
            .expect("walk succeeds");
        // The platform's own separator, so the walked paths are comparable
        // byte for byte. A hardcoded `/` would leave one forward slash in an
        // otherwise backslash path on Windows, and the test would be measuring
        // that rather than the offset it is about.
        let mut trailing_root = fixture.root.clone().into_os_string();
        trailing_root.push(std::path::MAIN_SEPARATOR_STR);
        let trailing = Walker::new(PathBuf::from(trailing_root))
            .threads(1)
            .include("src/**/*.rs")
            .expect("valid include")
            .options(options)
            .collect()
            .expect("walk succeeds");

        let paths = |result: &super::WalkResult| {
            result
                .entries()
                .iter()
                .map(|entry| entry.path().to_path_buf())
                .collect::<Vec<_>>()
        };
        assert_eq!(paths(&trailing), paths(&plain));
        assert_eq!(plain.entries().len(), 2);
    }

    /// The serial frontend descends by recursion while the parent directory is
    /// still being listed. Entries after a subdirectory must therefore still be
    /// built on the parent's path, not on whatever the descent left behind.
    #[test]
    fn entries_after_a_subdirectory_keep_their_own_paths() {
        let fixture = Fixture::new();
        // Several of each, interleaved by name, so the listing order the
        // filesystem happens to return still puts a file after a directory.
        for index in 0..4 {
            fixture.write(format!("outer/dir-{index}/inner.txt"));
            fixture.write(format!("outer/file-{index}.txt"));
        }
        let options = WalkOptions::default().sort(true).files_only(true);

        for threads in [1, 4] {
            let walked = Walker::new(&fixture.root)
                .threads(threads)
                .options(options)
                .collect()
                .expect("walk succeeds");
            let mut relative = relative_paths(walked.entries(), &fixture.root);
            relative.sort();
            let mut expected = (0..4)
                .flat_map(|index| {
                    [
                        PathBuf::from(format!("outer/dir-{index}/inner.txt")),
                        PathBuf::from(format!("outer/file-{index}.txt")),
                    ]
                })
                .collect::<Vec<_>>();
            expected.sort();
            assert_eq!(relative, expected, "on {threads} thread(s)");
        }
    }

    /// One listing buffer serves every directory a worker reads. A directory
    /// with fewer entries than the one before it must report only its own, and
    /// not the tail the longer listing left in the buffer.
    #[test]
    fn a_short_directory_after_a_long_one_reports_only_its_own_entries() {
        let fixture = Fixture::new();
        for index in 0..40 {
            fixture.write(format!("crowded/file-{index:02}.txt"));
        }
        fixture.write("sparse/only.txt");

        // One thread, so both directories go through the same buffer, and the
        // crowded one is read first.
        let walked = Walker::new(&fixture.root)
            .threads(1)
            .include("sparse/**")
            .expect("valid include")
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");

        assert_eq!(
            relative_paths(walked.entries(), &fixture.root),
            vec![PathBuf::from("sparse/only.txt")]
        );
    }

    #[test]
    fn directories_only_filters_results_without_pruning_descendants() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/nested/lib.rs");
        let options = WalkOptions::default().directories_only(true).sort(true);

        let serial = Walker::new(&fixture.root)
            .threads(1)
            .options(options)
            .collect()
            .expect("serial walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .threads(4)
            .options(options)
            .collect()
            .expect("parallel walk succeeds");
        let streamed = Walker::new(&fixture.root)
            .options(options)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream succeeds");
        let expected = vec![PathBuf::from("src"), PathBuf::from("src/nested")];

        assert_eq!(relative_paths(serial.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(parallel.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(&streamed, &fixture.root), expected);
        assert!(streamed.iter().all(WalkEntry::is_dir));
    }

    #[test]
    fn max_depth_keeps_boundary_entries_without_descending() {
        let fixture = Fixture::new();
        fixture.write("top.txt");
        fixture.write("d1/mid.txt");
        fixture.write("d1/d2/bottom.txt");

        for (max_depth, expected) in [
            (0, vec![]),
            (1, vec![PathBuf::from("d1"), PathBuf::from("top.txt")]),
            (
                2,
                vec![
                    PathBuf::from("d1"),
                    PathBuf::from("d1/d2"),
                    PathBuf::from("d1/mid.txt"),
                    PathBuf::from("top.txt"),
                ],
            ),
        ] {
            let options = WalkOptions::default().max_depth(max_depth).sort(true);
            let serial = Walker::new(&fixture.root)
                .threads(1)
                .options(options)
                .collect()
                .expect("serial walk succeeds");
            let parallel = Walker::new(&fixture.root)
                .threads(4)
                .options(options)
                .collect()
                .expect("parallel walk succeeds");
            let mut streamed = Walker::new(&fixture.root)
                .options(options)
                .stream()
                .collect::<Result<Vec<_>, _>>()
                .expect("stream succeeds");
            streamed.sort_by(|left, right| left.path().cmp(right.path()));

            assert_eq!(relative_paths(serial.entries(), &fixture.root), expected);
            assert_eq!(relative_paths(parallel.entries(), &fixture.root), expected);
            assert_eq!(relative_paths(&streamed, &fixture.root), expected);
        }
    }

    #[test]
    fn parallel_collect_matches_the_serial_result_multiset() {
        let fixture = Fixture::new();
        fixture.write("wide/a.txt");
        fixture.write("wide/b.txt");
        fixture.write("deep/one/two/three/leaf.txt");
        fixture.write("ignored.tmp");
        fs::write(fixture.root.join(".gitignore"), b"*.tmp\n").expect("write gitignore");

        let serial = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("serial walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(4)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("parallel walk succeeds");

        assert_eq!(
            relative_paths(parallel.entries(), &fixture.root),
            relative_paths(serial.entries(), &fixture.root)
        );
        assert!(parallel.errors().is_empty());
        assert!(serial.errors().is_empty());
    }

    #[test]
    fn parallel_collect_stress_covers_empty_shallow_and_imbalanced_trees() {
        let empty = Fixture::new();
        assert!(
            Walker::new(&empty.root)
                .threads(8)
                .collect()
                .expect("empty parallel walk succeeds")
                .entries()
                .is_empty()
        );

        let fixture = Fixture::new();
        fixture.write("shallow.txt");
        for branch in 0..8 {
            fixture.write(format!("wide/{branch}/leaf.txt"));
        }
        for depth in 0..20 {
            fixture.write(format!("deep/{depth}/next/leaf.txt"));
        }

        let serial = Walker::new(&fixture.root)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("serial walk succeeds");
        let expected = relative_paths(serial.entries(), &fixture.root);
        for _ in 0..32 {
            let actual = Walker::new(&fixture.root)
                .threads(8)
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("parallel stress walk succeeds");
            assert_eq!(relative_paths(actual.entries(), &fixture.root), expected);
            assert!(actual.errors().is_empty());
        }
    }

    #[test]
    fn source_walk_metadata_preserves_portable_and_unix_fields() {
        // Ported from zlob/test/test_walk.zig's metadata scenario. Ferralk
        // exposes std::fs::Metadata directly instead of a validity bitset.
        let fixture = Fixture::new();
        fs::write(fixture.root.join("five.bin"), b"12345").expect("write metadata fixture");

        let without_metadata = Walker::new(&fixture.root)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        assert!(
            without_metadata
                .entries()
                .iter()
                .all(|entry| entry.metadata().is_none())
        );

        let with_metadata = Walker::new(&fixture.root)
            .options(WalkOptions::default().sort(true).metadata(true))
            .collect()
            .expect("walk succeeds");
        let metadata = with_metadata
            .entries()
            .iter()
            .find(|entry| entry.path().ends_with("five.bin"))
            .expect("fixture file is returned")
            .metadata()
            .expect("metadata is requested");
        assert_eq!(metadata.len(), 5);
        assert!(metadata.is_file());
        assert!(metadata.modified().is_ok());
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;

            assert_ne!(metadata.ino(), 0);
            assert_ne!(metadata.mode() & 0o400, 0);
        }
    }

    #[test]
    fn walk_entries_are_cloneable_with_their_metadata_snapshot() {
        let fixture = Fixture::new();
        fs::write(fixture.root.join("five.bin"), b"12345").expect("write clone fixture");

        let result = Walker::new(&fixture.root)
            .options(WalkOptions::default().sort(true).metadata(true))
            .collect()
            .expect("walk succeeds");
        let entry = result
            .entries()
            .iter()
            .find(|entry| entry.path().ends_with("five.bin"))
            .expect("fixture file is returned");
        let clone = entry.clone();

        assert_eq!(clone.path(), entry.path());
        assert_eq!(clone.root(), entry.root());
        assert_eq!(clone.kind(), entry.kind());
        assert_eq!(clone.depth(), entry.depth());
        assert_eq!(clone.metadata().map(fs::Metadata::len), Some(5));
    }

    #[test]
    fn root_gitignore_rules_and_negation_apply_to_collect_and_stream() {
        let fixture = Fixture::new();
        fixture.write("generated.tmp");
        fixture.write("keep.tmp");
        fixture.write("src/main.rs");
        fixture.write("src/keep.tmp");
        fixture.write("build/keep.txt");
        fs::write(
            fixture.root.join(".gitignore"),
            b"*.tmp\n!keep.tmp\nbuild/\n",
        )
        .expect("write root gitignore");
        fs::write(fixture.root.join("src/.gitignore"), b"!keep.tmp\n")
            .expect("write nested gitignore");
        fs::write(fixture.root.join("build/.gitignore"), b"!keep.txt\n")
            .expect("write nested re-include");

        let collected = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        let collected_paths = relative_paths(collected.entries(), &fixture.root);
        assert!(!collected_paths.contains(&PathBuf::from("generated.tmp")));
        assert!(collected_paths.contains(&PathBuf::from("keep.tmp")));
        assert!(collected_paths.contains(&PathBuf::from("src/keep.tmp")));
        // `build/` is excluded, so Git never reads the ignore file inside it
        // and its negation never applies. The walker does the same.
        assert!(!collected_paths.contains(&PathBuf::from("build/keep.txt")));
        assert!(!collected_paths.contains(&PathBuf::from("build")));

        let streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream has no I/O errors");
        let streamed_paths = relative_paths(&streamed, &fixture.root);
        assert!(!streamed_paths.contains(&PathBuf::from("generated.tmp")));
        assert!(streamed_paths.contains(&PathBuf::from("keep.tmp")));
        assert!(streamed_paths.contains(&PathBuf::from("src/keep.tmp")));
        assert!(!streamed_paths.contains(&PathBuf::from("build/keep.txt")));
        assert!(!streamed_paths.contains(&PathBuf::from("build")));
    }

    #[test]
    fn subtree_walk_inherits_repository_ignore_rules_excludes_and_config() {
        let fixture = Fixture::new();
        for path in [
            "src/debug.LOG",
            "src/secret.txt",
            "src/ignored-by-info",
            "src/deep/trace.log",
            "src/kept.txt",
        ] {
            fixture.write(path);
        }
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git fixture");
        assert!(initialized.success());
        let configured = git_command()
            .args(["config", "core.ignoreCase", "true"])
            .current_dir(&fixture.root)
            .status()
            .expect("configure Git fixture");
        assert!(configured.success());
        fs::write(fixture.root.join(".gitignore"), b"*.log\n/src/secret.txt\n")
            .expect("write repository ignore rules");
        fs::write(fixture.root.join(".git/info/exclude"), b"ignored-by-info\n")
            .expect("write repository excludes");

        let root = fixture.root.join("src");
        let walked = Walker::new(&root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("subtree walk succeeds");
        let paths = relative_paths(walked.entries(), &root);
        for candidate in [
            "src/debug.LOG",
            "src/secret.txt",
            "src/ignored-by-info",
            "src/deep/trace.log",
        ] {
            let relative = Path::new(candidate)
                .strip_prefix("src")
                .expect("candidate is below subtree root")
                .to_path_buf();
            assert_eq!(
                !paths.contains(&relative),
                git_check_ignore(&fixture.root, candidate),
                "subtree walk must agree with Git for {candidate}",
            );
        }
        assert!(paths.contains(&PathBuf::from("kept.txt")));
    }

    #[test]
    fn an_explicitly_ignored_walk_root_is_still_entered() {
        let fixture = Fixture::new();
        fixture.write("src2/kept.txt");
        fs::create_dir(fixture.root.join(".git")).expect("create repository metadata directory");
        fs::write(fixture.root.join(".gitignore"), b"/src2/\n").expect("write root ignore rule");

        let root = fixture.root.join("src2");
        let walked = Walker::new(&root)
            .respect_git_ignore(true)
            .collect()
            .expect("explicit subtree walk succeeds");
        let paths = relative_paths(walked.entries(), &root);
        assert!(paths.contains(&PathBuf::from("kept.txt")));
    }

    #[test]
    fn a_dot_segment_in_a_subtree_root_preserves_inherited_anchors() {
        let fixture = Fixture::new();
        for path in ["src/anch.txt", "src/rel.txt", "src/kept.txt"] {
            fixture.write(path);
        }
        fs::create_dir(fixture.root.join(".git")).expect("create repository metadata directory");
        fs::write(
            fixture.root.join(".gitignore"),
            b"/src/anch.txt\nsrc/rel.txt\n",
        )
        .expect("write anchored ignore rules");

        let root = fixture.root.join(".").join("src");
        let walked = Walker::new(&root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("dotted subtree walk succeeds");
        assert_eq!(
            relative_paths(walked.entries(), &root),
            vec![PathBuf::from("kept.txt")]
        );
    }

    #[test]
    fn relative_root_spellings_inherit_repository_ignore_rules() {
        if let Some(root) = std::env::var_os(RELATIVE_ROOT_IGNORE_FIXTURE) {
            let root = PathBuf::from(root);
            let spelling = std::env::var_os(RELATIVE_ROOT_SPELLING)
                .expect("child receives its relative root spelling");
            let spelling = PathBuf::from(spelling);
            let walked = Walker::new(&spelling)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("relative-root walk succeeds");
            let expected = if matches!(
                spelling.to_str(),
                Some("sub/" | "sub//" | "./sub/" | "./sub//")
            ) {
                vec![PathBuf::from("keep.rs")]
            } else {
                vec![PathBuf::from("keep.rs"), PathBuf::from("sub/keep.rs")]
            };
            assert_eq!(
                relative_paths(walked.entries(), &spelling),
                expected,
                "root spelling {spelling:?} must inherit repository rules from {root:?}",
            );
            return;
        }

        let fixture = Fixture::new();
        fixture.write("src/debug.log");
        fixture.write("src/secret.txt");
        fixture.write("src/keep.rs");
        fixture.write("src/sub/secret.txt");
        fixture.write("src/sub/keep.rs");
        fs::create_dir(fixture.root.join(".git")).expect("create repository metadata directory");
        fs::write(
            fixture.root.join(".gitignore"),
            b"*.log\n/src/secret.txt\n/src/sub/secret.txt\n",
        )
        .expect("write repository ignore rules");

        for (working_directory, spelling) in [
            (fixture.root.join("src"), "."),
            (fixture.root.join("src"), "./"),
            (fixture.root.join("src"), ".//"),
            (fixture.root.clone(), "src"),
            (fixture.root.clone(), "src/"),
            (fixture.root.clone(), "src//"),
            (fixture.root.clone(), "./src/"),
            (fixture.root.clone(), "./src//"),
            (fixture.root.join("src"), "sub/"),
            (fixture.root.join("src"), "sub//"),
            (fixture.root.join("src"), "./sub/"),
            (fixture.root.join("src"), "./sub//"),
            (fixture.root.join("src"), "../src/"),
            (fixture.root.join("src"), "../src//"),
        ] {
            let status = Command::new(std::env::current_exe().expect("locate test binary"))
                .args([
                    "tests::relative_root_spellings_inherit_repository_ignore_rules",
                    "--exact",
                ])
                .current_dir(working_directory)
                .env(RELATIVE_ROOT_IGNORE_FIXTURE, &fixture.root)
                .env(RELATIVE_ROOT_SPELLING, spelling)
                .status()
                .expect("run isolated relative-root regression test");
            assert!(
                status.success(),
                "relative-root child failed for {spelling:?}: {status}"
            );
        }
    }

    #[test]
    fn repeated_trailing_slashes_on_absolute_roots_keep_ignore_anchors() {
        let fixture = Fixture::new();
        for path in [
            "excluded.txt",
            "anchored.txt",
            "keep.txt",
            "sub/excluded.txt",
            "sub/root_anchored.txt",
            "sub/local_anchored.txt",
            "sub/keep.txt",
        ] {
            fixture.write(path);
        }
        let info = fixture.root.join(".git").join("info");
        fs::create_dir_all(&info).expect("create .git/info");
        fs::write(info.join("exclude"), b"/excluded.txt\nsub/excluded.txt\n")
            .expect("write repository excludes");
        fs::write(
            fixture.root.join(".gitignore"),
            b"/anchored.txt\nsub/root_anchored.txt\n",
        )
        .expect("write root gitignore");
        fs::write(
            fixture.root.join("sub/.gitignore"),
            b"/local_anchored.txt\n",
        )
        .expect("write nested gitignore");

        let canonical = fs::canonicalize(&fixture.root).expect("canonicalize fixture root");
        // On Windows, `fs::canonicalize` returns a verbatim `\\?\...` path
        // where forward slashes and repeated separators bypass Win32
        // normalization; exercise both `/` and `\` suffixes on the non-verbatim
        // root there, and both non-canonical and canonical roots on Unix.
        let mut cases: Vec<(&Path, &str)> = vec![(&fixture.root, "//"), (&fixture.root, "///")];
        if cfg!(windows) {
            cases.push((&fixture.root, "\\\\"));
            cases.push((&fixture.root, "\\\\\\"));
        } else {
            cases.push((&canonical, "//"));
            cases.push((&canonical, "///"));
        }
        for (base, suffix) in cases {
            let mut repo_root = base.as_os_str().to_os_string();
            repo_root.push(suffix);
            let repo_root = PathBuf::from(repo_root);
            let walked = Walker::new(&repo_root)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk repository with trailing slashes");
            assert_eq!(
                relative_paths(walked.entries(), &repo_root),
                vec![
                    PathBuf::from(".gitignore"),
                    PathBuf::from("keep.txt"),
                    PathBuf::from("sub/.gitignore"),
                    PathBuf::from("sub/keep.txt"),
                ],
                "root spelling {repo_root:?}",
            );

            let mut sub_root = base.join("sub").into_os_string();
            sub_root.push(suffix);
            let sub_root = PathBuf::from(sub_root);
            let walked = Walker::new(&sub_root)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk subtree with trailing slashes");
            assert_eq!(
                relative_paths(walked.entries(), &sub_root),
                vec![PathBuf::from(".gitignore"), PathBuf::from("keep.txt")],
                "subtree spelling {sub_root:?}",
            );
        }
    }

    #[test]
    fn parent_components_in_relative_roots_keep_ignore_anchors() {
        if let Some(root) = std::env::var_os(PARENT_ROOT_IGNORE_FIXTURE) {
            let root = PathBuf::from(root);
            let spelling = std::env::var_os(RELATIVE_ROOT_SPELLING)
                .expect("child receives its relative root spelling");
            let spelling = PathBuf::from(spelling);
            let walked = Walker::new(&spelling)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("parent-relative-root walk succeeds");
            let paths = relative_paths(walked.entries(), &spelling);
            let (visible, hidden): (&[&str], &[&str]) = match spelling.to_str() {
                Some("..") => (
                    &["keep.rs", "local.txt", "sub/keep.rs"],
                    &["secret.txt", "sub/deep.txt", "sub/local.txt"],
                ),
                Some("../src/sub") => (&["keep.rs"], &["deep.txt", "local.txt"]),
                Some("../..") => (
                    &["src/keep.rs", "src/local.txt", "src/sub/keep.rs"],
                    &["src/secret.txt", "src/sub/deep.txt", "src/sub/local.txt"],
                ),
                other => panic!("unexpected parent-relative root {other:?}"),
            };
            for path in visible {
                assert!(
                    paths.contains(&PathBuf::from(path)),
                    "root spelling {spelling:?} must keep {path} under {root:?}: {paths:?}"
                );
            }
            for path in hidden {
                assert!(
                    !paths.contains(&PathBuf::from(path)),
                    "root spelling {spelling:?} must ignore {path} under {root:?}: {paths:?}"
                );
            }
            return;
        }

        let fixture = Fixture::new();
        for path in [
            "src/secret.txt",
            "src/local.txt",
            "src/keep.rs",
            "src/sub/deep.txt",
            "src/sub/local.txt",
            "src/sub/keep.rs",
        ] {
            fixture.write(path);
        }
        fs::create_dir(fixture.root.join(".git")).expect("create repository metadata directory");
        fs::write(
            fixture.root.join(".gitignore"),
            b"/src/secret.txt\n/src/sub/deep.txt\n",
        )
        .expect("write repository ignore rules");
        fs::write(fixture.root.join("src/sub/.gitignore"), b"local.txt\n")
            .expect("write subtree ignore rule");

        for (working_directory, spelling) in [
            (fixture.root.join("src/sub"), ".."),
            (fixture.root.join("src"), "../src/sub"),
            (fixture.root.join("src/sub"), "../.."),
        ] {
            let status = Command::new(std::env::current_exe().expect("locate test binary"))
                .args([
                    "tests::parent_components_in_relative_roots_keep_ignore_anchors",
                    "--exact",
                ])
                .current_dir(working_directory)
                .env(PARENT_ROOT_IGNORE_FIXTURE, &fixture.root)
                .env(RELATIVE_ROOT_SPELLING, spelling)
                .status()
                .expect("run isolated parent-relative-root regression test");
            assert!(
                status.success(),
                "parent-relative-root child failed for {spelling:?}: {status}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn parent_components_after_symlinks_use_the_physical_repository() {
        if std::env::var_os(SYMLINK_PARENT_ROOT_FIXTURE).is_some() {
            let root = Path::new("portal/..");
            let walked = Walker::new(root)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("symlink-parent-root walk succeeds");
            assert_eq!(
                relative_paths(walked.entries(), root),
                vec![PathBuf::from("keep.txt")],
                "ignore discovery must resolve `..` after following `portal`"
            );
            return;
        }

        let fixture = Fixture::new();
        fixture.write("physical/repository/sub/secret.txt");
        fixture.write("physical/repository/sub/keep.txt");
        fs::create_dir_all(fixture.root.join("physical/repository/sub/nested"))
            .expect("create symlink target directory");
        fs::create_dir(fixture.root.join("physical/repository/.git"))
            .expect("create physical repository metadata directory");
        fs::write(
            fixture.root.join("physical/repository/.gitignore"),
            b"/sub/secret.txt\n",
        )
        .expect("write physical repository ignore rule");

        fs::create_dir_all(fixture.root.join("lexical/work"))
            .expect("create lexical working directory");
        fs::create_dir(fixture.root.join("lexical/.git"))
            .expect("create lexical repository metadata directory");
        fs::write(fixture.root.join("lexical/.gitignore"), b"/work/keep.txt\n")
            .expect("write lexical repository ignore rule");
        std::os::unix::fs::symlink(
            fixture.root.join("physical/repository/sub/nested"),
            fixture.root.join("lexical/work/portal"),
        )
        .expect("create directory symlink");

        let status = Command::new(std::env::current_exe().expect("locate test binary"))
            .args([
                "tests::parent_components_after_symlinks_use_the_physical_repository",
                "--exact",
            ])
            .current_dir(fixture.root.join("lexical/work"))
            .env(SYMLINK_PARENT_ROOT_FIXTURE, "1")
            .status()
            .expect("run isolated symlink-parent-root regression test");
        assert!(
            status.success(),
            "symlink-parent-root child failed: {status}"
        );
    }

    /// A `..` in the root used to canonicalize every directory the walk
    /// entered, which followed a symlinked directory to its target and
    /// anchored the target's own ignore file where no candidate below the
    /// link is ever spelled. The root is resolved once; directories below it
    /// derive their discovery spelling lexically.
    #[cfg(unix)]
    #[test]
    fn anchored_rules_inside_a_followed_symlink_survive_a_parent_component_in_the_root() {
        let fixture = Fixture::new();
        fixture.write("src/realdir/secret.txt");
        fixture.write("src/realdir/keep.txt");
        fs::write(
            fixture.root.join("src/realdir/.gitignore"),
            b"/secret.txt\n",
        )
        .expect("write anchored ignore rule inside the link target");
        fs::create_dir(fixture.root.join(".git")).expect("create repository metadata directory");
        std::os::unix::fs::symlink("realdir", fixture.root.join("src/lnk"))
            .expect("create directory symlink");

        for root in [
            fixture.root.join("src"),
            fixture.root.join("src/../src"),
            fixture.root.join("src/./realdir/.."),
        ] {
            for threads in [1, 4] {
                let walked = Walker::new(&root)
                    .threads(threads)
                    .respect_git_ignore(true)
                    .options(
                        WalkOptions::default()
                            .sort(true)
                            .files_only(true)
                            .follow_symlinks(true),
                    )
                    .collect()
                    .expect("walk through the followed link succeeds");
                let paths = relative_paths(walked.entries(), &root);
                assert!(
                    paths.contains(&PathBuf::from("lnk/keep.txt")),
                    "root {root:?} with {threads} threads: {paths:?}"
                );
                assert!(
                    !paths.contains(&PathBuf::from("lnk/secret.txt")),
                    "root {root:?} with {threads} threads must apply the link target's \
                     anchored rule below the link: {paths:?}"
                );
            }
        }
    }

    /// One policy for a symlinked root, whatever its spelling: the root is
    /// attributed to the repository that physically contains it, as Git does
    /// for a working directory reached through a link. Before, `link` chose
    /// the lexical repository and `work/../link` the physical one.
    #[cfg(unix)]
    #[test]
    fn a_symlinked_root_uses_the_physical_repository_under_every_spelling() {
        let fixture = Fixture::new();
        fixture.write("physical/repository/sub/secret.txt");
        fixture.write("physical/repository/sub/keep.txt");
        fs::create_dir(fixture.root.join("physical/repository/.git"))
            .expect("create physical repository metadata directory");
        fs::write(
            fixture.root.join("physical/repository/.gitignore"),
            b"/sub/secret.txt\n",
        )
        .expect("write physical repository ignore rule");
        fs::create_dir_all(fixture.root.join("lexical/work"))
            .expect("create lexical working directory");
        fs::create_dir(fixture.root.join("lexical/.git"))
            .expect("create lexical repository metadata directory");
        fs::write(
            fixture.root.join("lexical/.gitignore"),
            b"/work/link/keep.txt\n",
        )
        .expect("write lexical repository ignore rule");
        std::os::unix::fs::symlink(
            fixture.root.join("physical/repository/sub"),
            fixture.root.join("lexical/work/link"),
        )
        .expect("create directory symlink");

        for root in [
            fixture.root.join("lexical/work/link"),
            fixture.root.join("lexical/work/./link"),
            fixture.root.join("lexical/work/link/."),
            fixture.root.join("lexical/work/../work/link"),
            fixture.root.join("lexical/./work/link"),
        ] {
            let walked = Walker::new(&root)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("symlinked-root walk succeeds");
            assert_eq!(
                relative_paths(walked.entries(), &root),
                vec![PathBuf::from("keep.txt")],
                "root {root:?} must use the physical repository's rules"
            );
            assert!(
                walked
                    .entries()
                    .iter()
                    .all(|entry| entry.path().starts_with(&root)),
                "entry paths keep the caller's spelling under {root:?}"
            );
        }
    }

    /// Starts a Git oracle process that is independent of the developer's
    /// global and system configuration, just like the corpus harness.
    fn git_command() -> Command {
        let mut command = Command::new("git");
        command
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn git_check_ignore(root: &Path, candidate: &str) -> bool {
        let status = git_command()
            .args(["check-ignore", "--no-index", "--quiet", "--", candidate])
            .current_dir(root)
            .status()
            .expect("run Git ignore oracle");
        match status.code() {
            Some(0) => true,
            Some(1) => false,
            other => panic!("git check-ignore failed with {other:?}"),
        }
    }

    fn git_config_bool(root: &Path, key: &str) -> bool {
        let output = git_command()
            .args(["config", "--type=bool", "--get", key])
            .current_dir(root)
            .output()
            .expect("run Git config boolean oracle");
        assert!(
            output.status.success(),
            "Git config boolean oracle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        match String::from_utf8(output.stdout)
            .expect("Git config boolean output is UTF-8")
            .trim()
        {
            "true" => true,
            "false" => false,
            value => panic!("unexpected Git config boolean output: {value:?}"),
        }
    }

    fn git_config_file_bool(config: &Path, key: &str) -> bool {
        let output = git_command()
            .args(["config", "--file"])
            .arg(config)
            .args(["--type=bool", "--get", key])
            .output()
            .expect("run Git config file boolean oracle");
        assert!(
            output.status.success(),
            "Git config file boolean oracle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        match String::from_utf8(output.stdout)
            .expect("Git config boolean output is UTF-8")
            .trim()
        {
            "true" => true,
            "false" => false,
            value => panic!("unexpected Git config boolean output: {value:?}"),
        }
    }

    #[test]
    fn git_oracle_ignores_an_inherited_global_excludes_file() {
        if let Some(root) = std::env::var_os(HOSTILE_GIT_CONFIG_FIXTURE) {
            let root = PathBuf::from(root);
            assert!(
                !git_check_ignore(&root, "unignored.log"),
                "the oracle must not read the hostile inherited excludes file"
            );
            return;
        }

        let fixture = Fixture::new();
        fixture.write("unignored.log");
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize hostile-config Git fixture");
        assert!(initialized.success());
        let excludes = fixture.root.join("hostile-excludes");
        fs::write(&excludes, b"*.log\n").expect("write hostile global excludes file");
        let config = fixture.root.join("hostile-gitconfig");
        let excludes = excludes.display().to_string();
        let excludes = excludes.replace('\\', "\\\\").replace('"', "\\\"");
        fs::write(
            &config,
            format!("[core]\n\texcludesFile = \"{excludes}\"\n"),
        )
        .expect("write hostile global Git config");

        // Environment mutation is process-global, so run a second copy of
        // this one test instead. It inherits the hostile config just as a
        // developer's test process would, while Git itself is still spawned
        // exclusively through `git_command`.
        let status = Command::new(std::env::current_exe().expect("locate test binary"))
            .args([
                "tests::git_oracle_ignores_an_inherited_global_excludes_file",
                "--exact",
            ])
            .env(HOSTILE_GIT_CONFIG_FIXTURE, &fixture.root)
            .env("GIT_CONFIG_GLOBAL", &config)
            .status()
            .expect("run isolated Git oracle regression test");
        assert!(
            status.success(),
            "hostile-config child test failed: {status}"
        );
    }

    #[test]
    fn repository_ignorecase_matches_git_for_rules_negation_and_anchors() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.root.join(".git")).expect("create Git metadata");
        fs::write(
            fixture.root.join(".git/config"),
            b"[CoRe]\nignoreCase = YeS\n",
        )
        .expect("write local config");
        fs::write(
            fixture.root.join(".gitignore"),
            b"Build.LOG\nDist/\n!Kept.LOG\n/src/Anchored.LOG\n",
        )
        .expect("write ignore rules");
        for path in [
            "BUILD.log",
            "DIST/deep.txt",
            "kept.log",
            "SRC/ANCHORED.log",
            "other/ANCHORED.log",
        ] {
            fixture.write(path);
        }

        // The Git oracle is configured exactly as the repository is. This
        // catches the rule compilation, not merely a hand-written expectation.
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git oracle");
        assert!(initialized.success());
        let configured = git_command()
            .args(["config", "core.ignoreCase", "true"])
            .current_dir(&fixture.root)
            .status()
            .expect("configure Git oracle");
        assert!(configured.success());

        let serial = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("serial walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(4)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("parallel walk succeeds");
        let streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream succeeds");
        for paths in [
            relative_paths(serial.entries(), &fixture.root),
            relative_paths(parallel.entries(), &fixture.root),
            relative_paths(&streamed, &fixture.root),
        ] {
            for candidate in [
                "BUILD.log",
                "DIST/deep.txt",
                "kept.log",
                "SRC/ANCHORED.log",
                "other/ANCHORED.log",
            ] {
                assert_eq!(
                    !paths.contains(&PathBuf::from(candidate)),
                    git_check_ignore(&fixture.root, candidate),
                    "Ferralk must agree with Git for {candidate}",
                );
            }
        }
    }

    #[test]
    fn non_utf8_unrelated_config_value_does_not_hide_repository_ignorecase() {
        let fixture = Fixture::new();
        fixture.write("BUILD.log");
        fs::write(fixture.root.join(".gitignore"), b"build.log\n").expect("write rule");
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git oracle");
        assert!(initialized.success());
        fs::write(
            fixture.root.join(".git/config"),
            b"[user]\nname = Jos\xe9\n[core]\nignorecase = true\n",
        )
        .expect("write Latin-1 local config");

        assert!(git_config_bool(&fixture.root, "core.ignoreCase"));
        assert!(git_check_ignore(&fixture.root, "BUILD.log"));
        let walked = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk with non-UTF-8 config");
        assert!(
            !relative_paths(walked.entries(), &fixture.root).contains(&PathBuf::from("BUILD.log")),
            "Ferralk must retain core.ignoreCase and agree with Git"
        );
    }

    #[test]
    fn explicit_ignorecase_false_and_walker_override_take_precedence() {
        let fixture = Fixture::new();
        fixture.write("BUILD.log");
        fs::create_dir_all(fixture.root.join(".git")).expect("create Git metadata");
        fs::write(
            fixture.root.join(".git/config"),
            b"[core]\nignorecase = true\nIGNORECASE = off\n",
        )
        .expect("write last-value local config");
        fs::write(fixture.root.join(".gitignore"), b"build.log\n").expect("write rule");

        let local_false = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk local false");
        assert!(
            relative_paths(local_false.entries(), &fixture.root)
                .contains(&PathBuf::from("BUILD.log"))
        );

        let override_true = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .git_ignore_case(true)
            .collect()
            .expect("walk override true");
        assert!(
            !relative_paths(override_true.entries(), &fixture.root)
                .contains(&PathBuf::from("BUILD.log"))
        );

        let cleared = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .git_ignore_case(true)
            .clear_git_ignore_case()
            .collect()
            .expect("cleared override resumes local config");
        assert!(
            relative_paths(cleared.entries(), &fixture.root).contains(&PathBuf::from("BUILD.log")),
            "clearing an override restores the repository-local false value"
        );
    }

    #[test]
    fn numeric_and_empty_ignorecase_values_match_the_git_oracle() {
        let fixture = Fixture::new();
        fixture.write("BUILD.log");
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git oracle");
        assert!(initialized.success());
        fs::write(fixture.root.join(".gitignore"), b"build.log\n").expect("write rule");
        let config = fixture.root.join(".git/config");

        for (value, expected) in [
            ("", false),
            ("\"\"", false),
            ("+0", false),
            ("-0", false),
            ("+2", true),
            ("-7", true),
            ("  +2  # whitespace and comment", true),
        ] {
            fs::write(
                &config,
                format!("[core]\nignoreCase = {}\nIGNORECASE = {value}\n", !expected),
            )
            .expect("write duplicate config");
            assert_eq!(
                git_config_bool(&fixture.root, "core.ignoreCase"),
                expected,
                "Git must accept {value:?}",
            );
            let walked = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .collect()
                .expect("walk with Git boolean value");
            assert_eq!(
                !relative_paths(walked.entries(), &fixture.root)
                    .contains(&PathBuf::from("BUILD.log")),
                expected,
                "the later {value:?} value must override the earlier opposite value",
            );
        }

        fs::write(&config, b"[core]\nignoreCase = false\nIGNORECASE\n")
            .expect("write bare boolean config");
        assert!(git_config_bool(&fixture.root, "core.ignoreCase"));
        let bare_true = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk with bare true");
        assert!(
            !relative_paths(bare_true.entries(), &fixture.root)
                .contains(&PathBuf::from("BUILD.log")),
            "a bare key must retain Git's true behavior"
        );

        fs::write(
            &config,
            b"[core]\nignoreCase = false\nIGNORECASE = t\\\nr\\\nue\n\
              [core \"unrelated\"]\nignoreCase = false\n",
        )
        .expect("write continued and subsection config");
        assert!(git_config_bool(&fixture.root, "core.ignoreCase"));
        let continued_true = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk with continued boolean config");
        assert!(
            !relative_paths(continued_true.entries(), &fixture.root)
                .contains(&PathBuf::from("BUILD.log")),
            "a later subsection must not override the top-level continued true value"
        );
    }

    #[test]
    fn config_bom_chained_headers_double_signs_and_unicode_whitespace_match_git() {
        let fixture = Fixture::new();
        fixture.write("BUILD.log");
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git oracle");
        assert!(initialized.success());
        fs::write(fixture.root.join(".gitignore"), b"build.log\n").expect("write rule");
        let config = fixture.root.join(".git/config");

        for (label, contents, expected) in [
            (
                "UTF-8 BOM at file start",
                b"\xEF\xBB\xBF[core]\nignorecase = true\n".as_slice(),
                true,
            ),
            (
                "chained other then core",
                b"[other] [core]\nignorecase = true\n",
                true,
            ),
            (
                "chained core then other",
                b"[core] ignorecase = false\n[core] [other]\nignorecase = true\n",
                false,
            ),
            (
                "quoted ] in subsection before core",
                b"[remote \"a]\"] [core] ignorecase = true\n",
                true,
            ),
            (
                "quoted escaped quote and ] in subsection before core",
                b"[remote \"a\\\"]\"] [core] ignorecase = true\n",
                true,
            ),
            (
                "quoted hash and semicolon in subsection with continuation",
                b"[remote \"a#;]\"] [core] ignorecase = tru\\\ne\n",
                true,
            ),
            (
                "carriage return before quoted subsection",
                b"[remote\r\"x\"] [core] ignorecase = true\n",
                true,
            ),
            (
                "empty section name with quoted subsection and continuation swallows [core]",
                b"[core]\nignorecase = false\n[ \"sub\"] dummy = foo\\\n[core]\nignorecase = true\n",
                false,
            ),
            (
                "empty section name with quoted subsection followed by chained [core]",
                b"[ \"sub\"] [core] ignorecase = true\n",
                true,
            ),
            (
                "leading vertical tab before integer via strtoimax",
                b"[core]\nignorecase = \x0b1\n",
                true,
            ),
            (
                "comment after section header",
                b"[core] # [other]\nignorecase = true\n",
                true,
            ),
        ] {
            fs::write(&config, contents).expect("write local config");
            assert_eq!(
                git_config_bool(&fixture.root, "core.ignoreCase"),
                expected,
                "Git oracle verdict for {label}",
            );
            let walked = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .collect()
                .expect("walk with local config");
            assert_eq!(
                !relative_paths(walked.entries(), &fixture.root)
                    .contains(&PathBuf::from("BUILD.log")),
                expected,
                "Ferralk must agree with Git for {label}",
            );
        }

        // Invalid numeric signs and non-ASCII whitespace must be rejected by
        // Git and must not flip an earlier valid setting in Ferralk.
        for bad_value in [
            "+-1",
            "--1",
            "0x-1",
            "0-0",
            "\x0btrue",
            "1\x0b",
            "\u{00A0}true",
            "true\u{2003}",
        ] {
            fs::write(
                &config,
                format!("[core]\nignoreCase = false\nignoreCase = {bad_value}\n"),
            )
            .expect("write invalid boolean config");
            let git_status = git_command()
                .args(["config", "--get", "--type=bool", "core.ignoreCase"])
                .current_dir(&fixture.root)
                .output()
                .expect("run git config on invalid value");
            assert!(
                !git_status.status.success(),
                "Git must reject invalid boolean value {bad_value:?}"
            );
            let walked = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .collect()
                .expect("walk keeps prior valid config");
            assert!(
                relative_paths(walked.entries(), &fixture.root)
                    .contains(&PathBuf::from("BUILD.log")),
                "invalid value {bad_value:?} must not override core.ignoreCase = false"
            );
        }
    }

    #[test]
    fn case_variant_ignore_file_follows_the_filesystem_canonical_open() {
        let fixture = Fixture::new();
        fixture.write("build.log");
        fs::write(fixture.root.join(".GITIGNORE"), b"build.log\n")
            .expect("write case variant ignore file");
        let canonical_open_resolves = fs::read(fixture.root.join(".gitignore")).is_ok();

        let walked = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        let paths = relative_paths(walked.entries(), &fixture.root);
        assert!(paths.contains(&PathBuf::from(".GITIGNORE")));
        assert_eq!(
            !paths.contains(&PathBuf::from("build.log")),
            canonical_open_resolves,
            "a case variant is a rule file only if Git's canonical open resolves it"
        );
    }

    #[test]
    fn multi_root_walks_keep_each_repository_ignorecase_setting() {
        let fixture = Fixture::new();
        let nested = fixture.root.join("nested");
        fixture.write("nested/BUILD.log");
        fs::create_dir_all(fixture.root.join(".git")).expect("create outer Git metadata");
        fs::create_dir_all(nested.join(".git")).expect("create nested Git metadata");
        fs::write(
            fixture.root.join(".git/config"),
            b"[core]\nignorecase = true\n",
        )
        .expect("write outer config");
        fs::write(nested.join(".git/config"), b"[core]\nignorecase = false\n")
            .expect("write nested config");
        fs::write(fixture.root.join(".gitignore"), b"build.log\n").expect("write outer rule");
        fs::write(nested.join(".gitignore"), b"build.log\n").expect("write nested rule");

        let walked = Walker::new(&fixture.root)
            .add_root(&nested)
            .expect("add nested root")
            .add_root(&nested)
            .expect("add duplicate nested root")
            .respect_git_ignore(true)
            .collect()
            .expect("multi-root walk succeeds");
        let emitted = walked
            .entries()
            .iter()
            .filter(|entry| entry.path() == nested.join("BUILD.log"))
            .count();
        // The outer root folds and suppresses this entry. Each independent
        // nested root uses its explicit false setting and emits one copy.
        assert_eq!(emitted, 2);
    }

    #[test]
    fn try_add_root_keeps_the_builder_after_a_rejected_root() {
        let fixture = Fixture::new();
        let first_extra = fixture.root.clone();
        let last_extra = fixture.root.clone();
        let mut walker = Walker::new(&fixture.root)
            .include(fixture.absolute("/**"))
            .expect("absolute pattern applies to the first absolute root");

        walker
            .try_add_root(&first_extra)
            .expect("the absolute pattern applies to an equal root");
        let error = walker
            .try_add_root("relative-root")
            .expect_err("an absolute pattern needs an absolute added root");
        assert_eq!(
            error.message(),
            "an absolute pattern needs an absolute walk root"
        );
        assert_eq!(
            walker.roots().collect::<Vec<_>>(),
            vec![fixture.root.as_path(), first_extra.as_path()],
            "a rejected borrowed addition cannot partially append a root"
        );
        walker
            .try_add_root(&last_extra)
            .expect("the retained builder can consider later roots");
        assert_eq!(
            walker.roots().collect::<Vec<_>>(),
            vec![
                fixture.root.as_path(),
                first_extra.as_path(),
                last_extra.as_path(),
            ]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn repository_precomposeunicode_matches_the_macos_git_oracle() {
        let fixture = Fixture::new();
        let decomposed = "cafe\u{301}.txt";
        fs::write(fixture.root.join(".gitignore"), "caf\u{e9}.txt\n").expect("write NFC rule");
        fixture.write(decomposed);
        let initialized = git_command()
            .args(["init", "--quiet"])
            .current_dir(&fixture.root)
            .status()
            .expect("initialize Git oracle");
        assert!(initialized.success());
        let config = fixture.root.join(".git/config");
        fs::write(
            &config,
            b"[core]\nprecomposeUnicode = false\nPRECOMPOSEUNICODE = t\\\nr\\\nue\n\
              [core \"unrelated\"]\nprecomposeUnicode = false\n",
        )
        .expect("write continued precompose Unicode config");
        assert!(git_config_bool(&fixture.root, "core.precomposeUnicode"));

        assert!(git_check_ignore(&fixture.root, decomposed));
        let enabled = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk with NFC adaptation");
        assert!(
            !relative_paths(enabled.entries(), &fixture.root).contains(&PathBuf::from(decomposed))
        );

        let forced_false = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .git_precompose_unicode(false)
            .collect()
            .expect("walk with explicit false override");
        assert!(
            relative_paths(forced_false.entries(), &fixture.root)
                .contains(&PathBuf::from(decomposed))
        );

        fs::write(
            &config,
            b"[core]\nprecomposeUnicode = \"\"\n\
              [core \"unrelated\"]\nprecomposeUnicode = true\n",
        )
        .expect("write empty precompose Unicode config");
        assert!(!git_config_bool(&fixture.root, "core.precomposeUnicode"));
        assert!(!git_check_ignore(&fixture.root, decomposed));
        let disabled = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk without NFC adaptation");
        assert!(
            relative_paths(disabled.entries(), &fixture.root).contains(&PathBuf::from(decomposed))
        );

        let forced_true = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .git_precompose_unicode(true)
            .collect()
            .expect("walk with explicit true override");
        assert!(
            !relative_paths(forced_true.entries(), &fixture.root)
                .contains(&PathBuf::from(decomposed))
        );

        let cleared = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .git_precompose_unicode(true)
            .clear_git_precompose_unicode()
            .collect()
            .expect("cleared override resumes local config");
        assert!(
            relative_paths(cleared.entries(), &fixture.root).contains(&PathBuf::from(decomposed)),
            "clearing an override restores the repository-local false value"
        );
    }

    #[test]
    fn clearing_git_adaptation_overrides_restores_the_unset_state() {
        let walker = Walker::new("workspace")
            .git_ignore_case(true)
            .clear_git_ignore_case()
            .git_precompose_unicode(true)
            .clear_git_precompose_unicode();
        assert_eq!(walker.git_ignore_case, None);
        assert_eq!(walker.git_precompose_unicode, None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn source_walk_gitignore_matches_non_utf8_file_names_on_linux() {
        use std::os::unix::ffi::OsStringExt;

        let fixture = Fixture::new();
        let name = std::ffi::OsString::from_vec(b"\xE9latin1.txt".to_vec());
        fs::write(fixture.root.join(".gitignore"), b"\xE9latin1.txt\n")
            .expect("write byte-pattern gitignore");
        fixture.write(Path::new(&name));

        let ignored = fixture.root.join(&name);
        let result = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk succeeds");
        assert!(
            !result
                .entries()
                .iter()
                .any(|entry| entry.path() == ignored.as_path()),
            "the byte-pattern rule has to hide its byte-named file"
        );
    }

    #[test]
    fn source_walk_nested_gitignore_overrides_and_skips_dot_git() {
        // Ported from zlob/test/test_walk.zig's nested Gitignore scenario.
        // Ferralk makes Gitignore application explicit at the Walker boundary.
        let fixture = Fixture::new();
        for path in [
            "build/artifact.o",
            "root.log",
            "keep.txt",
            "sub/important.log",
            "sub/other.log",
            "sub/temp/scratch.txt",
            ".git/config",
        ] {
            fixture.write(path);
        }
        fs::write(fixture.root.join(".gitignore"), b"*.log\nbuild/\n")
            .expect("write root gitignore");
        fs::write(
            fixture.root.join("sub/.gitignore"),
            b"!important.log\ntemp/\n",
        )
        .expect("write nested gitignore");

        let result = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("Gitignore walk succeeds");
        let paths = relative_paths(result.entries(), &fixture.root);
        for ignored in [
            "build",
            "build/artifact.o",
            "root.log",
            "sub/other.log",
            "sub/temp",
            "sub/temp/scratch.txt",
            ".git",
            ".git/config",
        ] {
            assert!(
                !paths.contains(&PathBuf::from(ignored)),
                "ignored source path {ignored} was returned"
            );
        }
        for kept in ["keep.txt", "sub", "sub/.gitignore", "sub/important.log"] {
            assert!(
                paths.contains(&PathBuf::from(kept)),
                "kept source path {kept} was omitted"
            );
        }

        let parallel = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(4)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("parallel Gitignore walk succeeds");
        assert_eq!(relative_paths(parallel.entries(), &fixture.root), paths);
        let mut streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream Gitignore walk succeeds");
        streamed.sort_by(|left, right| left.path().cmp(right.path()));
        assert_eq!(relative_paths(&streamed, &fixture.root), paths);

        let without_ignore = Walker::new(&fixture.root)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("unfiltered source walk succeeds");
        let unfiltered_paths = relative_paths(without_ignore.entries(), &fixture.root);
        assert!(unfiltered_paths.contains(&PathBuf::from(".git/config")));
        assert!(unfiltered_paths.len() > paths.len());
    }

    #[test]
    fn source_walk_ignore_file_overrides_gitignore_rules() {
        // Ported from zlob/test/test_walk.zig's reusable IgnoreRules scenario.
        let fixture = Fixture::new();
        for path in [
            "app.log",
            "keep.log",
            "scratch.tmp",
            "important.tmp",
            "old.bak",
            "src/main.rs",
            "src/old.bak",
            "build/artifact.txt",
        ] {
            fixture.write(path);
        }
        fs::write(
            fixture.root.join(".gitignore"),
            b"*.log\nbuild/\n!keep.log\n*.tmp\n",
        )
        .expect("write root gitignore");
        fs::write(fixture.root.join(".ignore"), b"!important.tmp\n")
            .expect("write root ignore supplement");
        fs::write(fixture.root.join("src/.gitignore"), b"*.bak\n").expect("write nested gitignore");

        let expected = vec![
            PathBuf::from(".gitignore"),
            PathBuf::from(".ignore"),
            PathBuf::from("important.tmp"),
            PathBuf::from("keep.log"),
            PathBuf::from("old.bak"),
            PathBuf::from("src"),
            PathBuf::from("src/.gitignore"),
            PathBuf::from("src/main.rs"),
        ];
        let options = WalkOptions::default().sort(true);
        let serial = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .options(options)
            .collect()
            .expect("serial ignore walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(4)
            .options(options)
            .collect()
            .expect("parallel ignore walk succeeds");
        let mut streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(options)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream ignore walk succeeds");
        streamed.sort_by(|left, right| left.path().cmp(right.path()));

        assert_eq!(relative_paths(serial.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(parallel.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(&streamed, &fixture.root), expected);
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_in_tree_ignore_files_do_not_apply_but_repository_excludes_can_follow_links() {
        use std::os::unix::fs::symlink;

        for ignore_file in [".gitignore", ".ignore"] {
            let fixture = Fixture::new();
            fixture.write("linked.tmp");
            fs::write(fixture.root.join("rules-source"), b"linked.tmp\n")
                .expect("write linked ignore source");
            symlink("rules-source", fixture.root.join(ignore_file))
                .expect("create linked in-tree ignore file");

            let result = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("walk succeeds when a linked ignore file is refused");
            assert!(
                relative_paths(result.entries(), &fixture.root)
                    .contains(&PathBuf::from("linked.tmp")),
                "{ignore_file} must not redirect in-tree rules through its target"
            );
        }

        let fixture = Fixture::new();
        fixture.write("repository-only.tmp");
        fs::write(fixture.root.join("rules-source"), b"repository-only.tmp\n")
            .expect("write repository exclude source");
        fs::create_dir_all(fixture.root.join(".git/info")).expect("create git info directory");
        symlink("../../rules-source", fixture.root.join(".git/info/exclude"))
            .expect("link repository exclude");

        let result = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .collect()
            .expect("walk succeeds when repository exclude is linked");
        assert!(
            !relative_paths(result.entries(), &fixture.root)
                .contains(&PathBuf::from("repository-only.tmp")),
            ".git/info/exclude remains allowed to follow links"
        );
    }

    fn init_git_common_dir(dir: &Path) {
        fs::create_dir_all(dir.join("objects")).expect("create git objects directory");
        fs::create_dir_all(dir.join("refs")).expect("create git refs directory");
        fs::write(dir.join("HEAD"), b"ref: refs/heads/main\n").expect("write git HEAD");
    }

    fn init_git_worktree_dir(dir: &Path) {
        fs::create_dir_all(dir).expect("create git worktree directory");
        fs::write(dir.join("HEAD"), b"ref: refs/heads/worktree\n")
            .expect("write git worktree HEAD");
    }

    #[test]
    fn linked_worktree_and_submodule_gitdir_pointers_read_the_right_info_exclude() {
        let fixture = Fixture::new();

        // This is the shape `git worktree add` writes: the checkout's `.git`
        // points at a private worktree directory, whose `commondir` points
        // back at the main repository's `.git` directory.
        let worktree = fixture.root.join("linked-worktree");
        let common_git = fixture.root.join("main/.git");
        let private_git = common_git.join("worktrees/linked-worktree");
        init_git_common_dir(&common_git);
        init_git_worktree_dir(&private_git);
        fs::create_dir_all(private_git.join("refs")).expect("create private git directory");
        fs::create_dir_all(common_git.join("info")).expect("create common git info");
        fs::write(common_git.join("info/exclude"), b"worktree-secret.txt\n")
            .expect("write common exclude");
        fs::write(private_git.join("commondir"), b"../..\n").expect("write commondir");
        fs::create_dir_all(&worktree).expect("create linked worktree");
        fs::write(
            worktree.join(".git"),
            b"gitdir: ../main/.git/worktrees/linked-worktree\n",
        )
        .expect("write linked-worktree pointer");
        fs::write(worktree.join("worktree-secret.txt"), b"fixture")
            .expect("write linked-worktree secret");

        let worktree_result = Walker::new(&worktree)
            .respect_git_ignore(true)
            .collect()
            .expect("walk linked worktree");
        assert!(
            !relative_paths(worktree_result.entries(), &worktree)
                .contains(&PathBuf::from("worktree-secret.txt")),
            "the linked worktree must use its common info/exclude"
        );

        // A submodule has the same pointer-file form but normally points
        // directly at `.git/modules/<name>` with no `commondir` file.
        let submodule = fixture.root.join("super/dependency");
        let submodule_git = fixture.root.join("super/.git/modules/dependency");
        init_git_common_dir(&submodule_git);
        fs::create_dir_all(submodule_git.join("info")).expect("create submodule git info");
        fs::write(
            submodule_git.join("info/exclude"),
            b"submodule-secret.txt\n",
        )
        .expect("write submodule exclude");
        fs::create_dir_all(&submodule).expect("create submodule checkout");
        fs::write(
            submodule.join(".git"),
            b"gitdir: ../.git/modules/dependency\n",
        )
        .expect("write submodule pointer");
        fs::write(submodule.join("submodule-secret.txt"), b"fixture")
            .expect("write submodule secret");

        let submodule_result = Walker::new(&submodule)
            .respect_git_ignore(true)
            .collect()
            .expect("walk submodule checkout");
        assert!(
            !relative_paths(submodule_result.entries(), &submodule)
                .contains(&PathBuf::from("submodule-secret.txt")),
            "the submodule pointer must use its own info/exclude"
        );
    }

    #[test]
    fn linked_worktree_config_overrides_the_common_repository_setting() {
        let fixture = Fixture::new();
        let checkout = fixture.root.join("linked-worktree");
        let common_git = fixture.root.join("main/.git");
        let private_git = common_git.join("worktrees/linked-worktree");
        fs::create_dir_all(&checkout).expect("create linked checkout");
        init_git_common_dir(&common_git);
        init_git_worktree_dir(&private_git);
        fs::write(private_git.join("commondir"), b"../..\n").expect("write commondir");
        fs::write(
            common_git.join("config"),
            b"[extensions]\nworktreeConfig = f\\\nalse\nWORKTREECONFIG = t\\\nr\\\nue\n\
              [extensions \"unrelated\"]\nworktreeConfig = false\n\
              [core]\nignorecase = false\n",
        )
        .expect("write continued common config");
        fs::write(
            private_git.join("config.worktree"),
            b"[CORE]\nignoreCASE = t\\\nr\\\nue\n\
              [core \"unrelated\"]\nignoreCASE = false\n",
        )
        .expect("write continued private worktree config");
        fs::write(
            checkout.join(".git"),
            b"gitdir: ../main/.git/worktrees/linked-worktree\n",
        )
        .expect("write worktree pointer");
        fs::write(checkout.join(".gitignore"), b"build.log\n").expect("write ignore rule");
        fs::write(checkout.join("BUILD.log"), b"fixture").expect("write mixed-case candidate");

        assert!(git_config_file_bool(
            &common_git.join("config"),
            "extensions.worktreeConfig"
        ));

        let walked = Walker::new(&checkout)
            .respect_git_ignore(true)
            .collect()
            .expect("walk linked worktree");
        assert!(
            !relative_paths(walked.entries(), &checkout).contains(&PathBuf::from("BUILD.log")),
            "private config.worktree must win after the common config"
        );
    }

    #[test]
    fn absolute_and_malformed_gitdir_pointers_are_handled_without_rules() {
        let fixture = Fixture::new();
        let checkout = fixture.root.join("absolute-worktree");
        let git_directory = fixture.root.join("separate-git-directory");
        init_git_common_dir(&git_directory);
        fs::create_dir_all(git_directory.join("info")).expect("create separate git info");
        fs::write(git_directory.join("info/exclude"), b"absolute-secret.txt\n")
            .expect("write absolute exclude");
        fs::create_dir_all(&checkout).expect("create absolute checkout");
        fs::write(
            checkout.join(".git"),
            format!("gitdir: {}\n", git_directory.display()),
        )
        .expect("write absolute pointer");
        fs::write(checkout.join("absolute-secret.txt"), b"fixture").expect("write absolute secret");

        let absolute_result = Walker::new(&checkout)
            .respect_git_ignore(true)
            .collect()
            .expect("walk absolute pointer checkout");
        assert!(
            !relative_paths(absolute_result.entries(), &checkout)
                .contains(&PathBuf::from("absolute-secret.txt"))
        );

        let malformed = fixture.root.join("malformed-pointer");
        fs::create_dir_all(&malformed).expect("create malformed checkout");
        fs::write(malformed.join(".git"), b"gitdir: \nextra data\n")
            .expect("write malformed pointer");
        fs::write(malformed.join("not-excluded.txt"), b"fixture")
            .expect("write malformed candidate");
        let malformed_result = Walker::new(&malformed)
            .respect_git_ignore(true)
            .collect()
            .expect("malformed metadata is skipped");
        assert!(
            relative_paths(malformed_result.entries(), &malformed)
                .contains(&PathBuf::from("not-excluded.txt")),
            "a malformed pointer must add no repository rules"
        );
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_gitdir_pointer_is_skipped_like_unreadable_repository_metadata() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        let checkout = fixture.root.join("unreadable-pointer");
        fs::create_dir_all(&checkout).expect("create checkout");
        let pointer = checkout.join(".git");
        fs::write(&pointer, b"gitdir: ../missing-git-directory\n").expect("write pointer file");
        fs::write(checkout.join("not-excluded.txt"), b"fixture").expect("write candidate");

        let original_permissions = fs::metadata(&pointer)
            .expect("read pointer metadata")
            .permissions();
        fs::set_permissions(&pointer, fs::Permissions::from_mode(0o000))
            .expect("make pointer unreadable");
        if fs::read(&pointer).is_ok() {
            // A privileged test process can bypass mode bits. There is no
            // portable way to arrange an unreadable regular file for it.
            fs::set_permissions(&pointer, original_permissions)
                .expect("restore pointer permissions");
            return;
        }

        let result = Walker::new(&checkout)
            .respect_git_ignore(true)
            .collect()
            .expect("unreadable metadata is skipped rather than reported");
        fs::set_permissions(&pointer, original_permissions).expect("restore pointer permissions");

        assert!(
            result.errors().is_empty(),
            "unreadable repository metadata follows the existing silent policy"
        );
        assert!(
            relative_paths(result.entries(), &checkout)
                .contains(&PathBuf::from("not-excluded.txt")),
            "an unreadable pointer must add no repository rules"
        );
    }

    #[test]
    fn directory_named_like_ignore_file_is_skipped_without_aborting() {
        for ignore_name in [".gitignore", ".ignore"] {
            let fixture = Fixture::new();
            fixture.write("visible.txt");
            fixture.write(format!("{ignore_name}/nested.txt"));

            for threads in [1, 4] {
                let result = Walker::new(&fixture.root)
                    .respect_git_ignore(true)
                    .threads(threads)
                    .error_policy(ErrorPolicy::Abort)
                    .collect()
                    .expect("a directory named like an ignore file must not abort the walk");
                assert!(result.errors().is_empty());
                let paths = relative_paths(result.entries(), &fixture.root);
                assert!(paths.contains(&PathBuf::from("visible.txt")));
                assert!(paths.contains(&PathBuf::from(format!("{ignore_name}/nested.txt"))));
            }
        }

        let fixture = Fixture::new();
        fixture.write("visible.txt");
        fs::create_dir_all(fixture.root.join(".git/info/exclude"))
            .expect("create directory where repository exclude lives");
        let result = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("a directory at .git/info/exclude must not abort the walk");
        assert!(result.errors().is_empty());
        assert!(
            relative_paths(result.entries(), &fixture.root).contains(&PathBuf::from("visible.txt"))
        );
    }

    #[test]
    fn gitdir_and_commondir_pointers_targeting_non_directories_are_ignored() {
        let fixture = Fixture::new();

        // `.git` pointer targeting a regular file.
        let file_target_checkout = fixture.root.join("file-target");
        fs::create_dir_all(&file_target_checkout).expect("create checkout");
        fs::write(fixture.root.join("not-a-dir"), b"plain file").expect("write target file");
        fs::write(file_target_checkout.join(".git"), b"gitdir: ../not-a-dir\n")
            .expect("write gitdir pointer to file");
        fs::write(file_target_checkout.join("visible.txt"), b"fixture").expect("write entry");
        let result = Walker::new(&file_target_checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("gitdir pointing at a file is ignored without error");
        assert!(result.errors().is_empty());
        assert!(
            relative_paths(result.entries(), &file_target_checkout)
                .contains(&PathBuf::from("visible.txt"))
        );

        // `.git` pointer targeting a missing path.
        let missing_target_checkout = fixture.root.join("missing-target");
        fs::create_dir_all(&missing_target_checkout).expect("create checkout");
        fs::write(
            missing_target_checkout.join(".git"),
            b"gitdir: ../does-not-exist\n",
        )
        .expect("write gitdir pointer to missing path");
        fs::write(missing_target_checkout.join("visible.txt"), b"fixture").expect("write entry");
        let result = Walker::new(&missing_target_checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("gitdir pointing at a missing path is ignored without error");
        assert!(result.errors().is_empty());
        assert!(
            relative_paths(result.entries(), &missing_target_checkout)
                .contains(&PathBuf::from("visible.txt"))
        );

        // `.git` pointer targeting a directory whose `commondir` points at a regular file.
        let bad_commondir_checkout = fixture.root.join("bad-commondir");
        let private_git = fixture.root.join("private-git");
        fs::create_dir_all(&bad_commondir_checkout).expect("create checkout");
        init_git_worktree_dir(&private_git);
        fs::write(private_git.join("commondir"), b"../not-a-dir\n").expect("write commondir");
        fs::write(
            bad_commondir_checkout.join(".git"),
            b"gitdir: ../private-git\n",
        )
        .expect("write gitdir pointer");
        fs::write(bad_commondir_checkout.join("visible.txt"), b"fixture").expect("write entry");
        let result = Walker::new(&bad_commondir_checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("commondir pointing at a non-directory is ignored without error");
        assert!(result.errors().is_empty());
        assert!(
            relative_paths(result.entries(), &bad_commondir_checkout)
                .contains(&PathBuf::from("visible.txt"))
        );
    }

    #[test]
    fn gitdir_pointer_to_non_git_directory_ignores_its_exclude_and_config() {
        let fixture = Fixture::new();

        // An existing directory that has `info/exclude` and `config`, but lacks
        // Git directory markers (`HEAD`, `objects/`, `refs/`).
        let unrelated_dir = fixture.root.join("unrelated");
        fs::create_dir_all(unrelated_dir.join("info")).expect("create unrelated info dir");
        fs::write(unrelated_dir.join("info/exclude"), b"secret.txt\n")
            .expect("write unrelated exclude");
        fs::write(unrelated_dir.join("config"), b"[core]\nignorecase = true\n")
            .expect("write unrelated config");

        let checkout = fixture.root.join("checkout");
        fs::create_dir_all(&checkout).expect("create checkout");
        fs::write(checkout.join(".git"), b"gitdir: ../unrelated\n")
            .expect("write pointer to unrelated dir");
        fs::write(checkout.join(".gitignore"), b"build.log\n").expect("write gitignore");
        fs::write(checkout.join("secret.txt"), b"fixture").expect("write secret");
        fs::write(checkout.join("BUILD.log"), b"fixture").expect("write mixed-case log");

        let result = Walker::new(&checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("non-Git pointer target is skipped without error");
        assert!(result.errors().is_empty());
        let paths = relative_paths(result.entries(), &checkout);
        assert!(
            paths.contains(&PathBuf::from("secret.txt")),
            "info/exclude from a non-Git directory must not be loaded"
        );
        assert!(
            paths.contains(&PathBuf::from("BUILD.log")),
            "core.ignorecase from a non-Git directory's config must not be loaded"
        );

        // Same check through `commondir`: valid private dir with `HEAD`, but
        // `commondir` points at an unrelated non-Git directory.
        let commondir_checkout = fixture.root.join("commondir-checkout");
        let private_git = fixture.root.join("worktree-private");
        fs::create_dir_all(&commondir_checkout).expect("create checkout");
        init_git_worktree_dir(&private_git);
        fs::write(private_git.join("commondir"), b"../unrelated\n")
            .expect("write commondir to unrelated dir");
        fs::write(
            commondir_checkout.join(".git"),
            b"gitdir: ../worktree-private\n",
        )
        .expect("write gitdir pointer");
        fs::write(commondir_checkout.join(".gitignore"), b"build.log\n").expect("write gitignore");
        fs::write(commondir_checkout.join("secret.txt"), b"fixture").expect("write secret");
        fs::write(commondir_checkout.join("BUILD.log"), b"fixture").expect("write mixed-case log");

        let result = Walker::new(&commondir_checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("non-Git commondir target is skipped without error");
        assert!(result.errors().is_empty());
        let paths = relative_paths(result.entries(), &commondir_checkout);
        assert!(paths.contains(&PathBuf::from("secret.txt")));
        assert!(paths.contains(&PathBuf::from("BUILD.log")));
    }

    #[test]
    fn linked_worktree_does_not_require_head_in_common_directory() {
        let fixture = Fixture::new();
        let checkout = fixture.root.join("linked-worktree");
        let common_git = fixture.root.join("main/.git");
        let private_git = common_git.join("worktrees/linked-worktree");

        // Common directory has `objects/`, `refs/`, and `info/exclude`, but no `HEAD`.
        fs::create_dir_all(common_git.join("objects")).expect("create common objects dir");
        fs::create_dir_all(common_git.join("refs")).expect("create common refs dir");
        fs::create_dir_all(common_git.join("info")).expect("create common info dir");
        fs::write(common_git.join("info/exclude"), b"worktree-secret.txt\n")
            .expect("write common exclude");

        init_git_worktree_dir(&private_git);
        fs::write(private_git.join("commondir"), b"../..\n").expect("write commondir");

        fs::create_dir_all(&checkout).expect("create linked worktree checkout");
        fs::write(
            checkout.join(".git"),
            b"gitdir: ../main/.git/worktrees/linked-worktree\n",
        )
        .expect("write worktree pointer");
        fs::write(checkout.join("worktree-secret.txt"), b"fixture").expect("write secret");
        fs::write(checkout.join("visible.txt"), b"fixture").expect("write visible");

        let result = Walker::new(&checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("linked worktree without common HEAD walks cleanly");
        assert!(result.errors().is_empty());
        let paths = relative_paths(result.entries(), &checkout);
        assert!(
            !paths.contains(&PathBuf::from("worktree-secret.txt")),
            "shared info/exclude must apply even when common HEAD is absent"
        );
        assert!(paths.contains(&PathBuf::from("visible.txt")));
    }

    fn isolated_git_check_ignore(root: &Path, candidate: &str) -> bool {
        let mut command = git_command();
        command.env("LC_ALL", "C");
        for var in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_INDEX_FILE",
            "GIT_CEILING_DIRECTORIES",
        ] {
            command.env_remove(var);
        }
        let output = command
            .args(["check-ignore", "--no-index", "--quiet", "--", candidate])
            .current_dir(root)
            .output()
            .expect("run Git check-ignore oracle");
        let stderr = String::from_utf8_lossy(&output.stderr);
        match output.status.code() {
            Some(0) => true,
            Some(1) => false,
            Some(128)
                if stderr.contains("not a git repository")
                    || stderr.contains("gitfile does not point to a valid repository") =>
            {
                false
            }
            _ => panic!(
                "unexpected git check-ignore failure: status={:?}, stderr={stderr}",
                output.status
            ),
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlink_head_on_unborn_branch_is_accepted_for_gitdir_pointers() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        let checkout = fixture.root.join("unborn-checkout");
        let git_dir = fixture.root.join("separate-git");
        fs::create_dir_all(git_dir.join("objects")).expect("create objects dir");
        fs::create_dir_all(git_dir.join("refs")).expect("create refs dir");
        fs::create_dir_all(git_dir.join("info")).expect("create info dir");
        fs::write(git_dir.join("info/exclude"), b"unborn-secret.txt\n").expect("write exclude");
        // Dangling symlink matching `core.preferSymlinkRefs=true` on an unborn branch.
        symlink("refs/heads/main", git_dir.join("HEAD")).expect("create symlink HEAD");

        fs::create_dir_all(&checkout).expect("create checkout");
        fs::write(checkout.join(".git"), b"gitdir: ../separate-git\n").expect("write pointer");
        fs::write(checkout.join("unborn-secret.txt"), b"fixture").expect("write secret");
        fs::write(checkout.join("visible.txt"), b"fixture").expect("write visible");

        let result = Walker::new(&checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("gitdir with dangling refs/ HEAD symlink walks cleanly");
        assert!(result.errors().is_empty());
        let paths = relative_paths(result.entries(), &checkout);
        assert!(
            !paths.contains(&PathBuf::from("unborn-secret.txt")),
            "info/exclude must be honored when HEAD is a dangling refs/ symlink"
        );
        assert!(paths.contains(&PathBuf::from("visible.txt")));

        // A `HEAD` symlink whose target does NOT start with `refs/` is rejected
        // by Git without following it, even when the target contains a valid
        // `ref: refs/heads/main` line.
        fs::remove_file(git_dir.join("HEAD")).expect("remove refs/ HEAD symlink");
        fs::write(git_dir.join("target"), b"ref: refs/heads/main\n")
            .expect("write non-refs target file");
        symlink("target", git_dir.join("HEAD")).expect("create non-refs HEAD symlink");

        let rejected = Walker::new(&checkout)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect("non-refs HEAD symlink is rejected cleanly");
        assert!(rejected.errors().is_empty());
        let walker_ignored = !relative_paths(rejected.entries(), &checkout)
            .contains(&PathBuf::from("unborn-secret.txt"));
        let git_ignored = isolated_git_check_ignore(&checkout, "unborn-secret.txt");
        assert!(
            !walker_ignored,
            "HEAD symlink not targeting refs/ must be rejected"
        );
        assert_eq!(walker_ignored, git_ignored);
    }

    #[test]
    fn gitdir_pointer_rejects_empty_or_invalid_head_and_accepts_detached_head() {
        let fixture = Fixture::new();
        let checkout = fixture.root.join("checkout");
        let git_dir = fixture.root.join("candidate-git");
        fs::create_dir_all(git_dir.join("objects")).expect("create objects dir");
        fs::create_dir_all(git_dir.join("refs")).expect("create refs dir");
        fs::create_dir_all(git_dir.join("info")).expect("create info dir");
        fs::write(git_dir.join("info/exclude"), b"secret.txt\n").expect("write exclude");
        fs::write(git_dir.join("config"), b"[core]\nignorecase = true\n").expect("write config");

        fs::create_dir_all(&checkout).expect("create checkout");
        fs::write(checkout.join(".git"), b"gitdir: ../candidate-git\n").expect("write pointer");
        fs::write(checkout.join(".gitignore"), b"build.log\n").expect("write gitignore");
        fs::write(checkout.join("secret.txt"), b"fixture").expect("write secret");
        fs::write(checkout.join("BUILD.log"), b"fixture").expect("write mixed-case log");

        // Symbolic refs (with Git's whitespace and 255-byte prefix limit),
        // detached SHA-1/SHA-256 HEADs (including trailing text), and
        // empty/invalid HEADs must match `git check-ignore`.
        let mut spaces_246 = b"ref:".to_vec();
        spaces_246.extend(std::iter::repeat_n(b' ', 246));
        spaces_246.extend_from_slice(b"refs/heads/main\n");

        let mut spaces_247 = b"ref:".to_vec();
        spaces_247.extend(std::iter::repeat_n(b' ', 247));
        spaces_247.extend_from_slice(b"refs/heads/main\n");

        let mut long_branch_300 = b"ref: refs/heads/".to_vec();
        long_branch_300.extend(std::iter::repeat_n(b'a', 300));
        long_branch_300.push(b'\n');

        for (head_contents, expected_ignored) in [
            (b"ref:\nrefs/heads/main\n".as_slice(), true),
            (b"ref:\r\nrefs/heads/main\n".as_slice(), true),
            (spaces_246.as_slice(), true),
            (spaces_247.as_slice(), false),
            (long_branch_300.as_slice(), true),
            (
                b"0123456789abcdef0123456789abcdef01234567\n".as_slice(),
                true,
            ),
            (
                b"0123456789abcdef0123456789abcdef01234567 trailing\n".as_slice(),
                true,
            ),
            (
                b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\n".as_slice(),
                true,
            ),
            (b"".as_slice(), false),
            (b"ref:\x0brefs/heads/main\n".as_slice(), false),
            (b"ref: ../escape\n".as_slice(), false),
            (b"not-a-valid-head\n".as_slice(), false),
        ] {
            fs::write(git_dir.join("HEAD"), head_contents).expect("write HEAD case");
            let result = Walker::new(&checkout)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .expect("walk with candidate HEAD completes cleanly");
            assert!(result.errors().is_empty());
            let paths = relative_paths(result.entries(), &checkout);
            let walker_ignored_exclude = !paths.contains(&PathBuf::from("secret.txt"));
            let walker_applied_config = !paths.contains(&PathBuf::from("BUILD.log"));
            assert_eq!(
                walker_ignored_exclude,
                expected_ignored,
                "exclude verdict for HEAD len={}",
                head_contents.len()
            );
            assert_eq!(
                walker_applied_config,
                expected_ignored,
                "config verdict for HEAD len={}",
                head_contents.len()
            );

            let git_ignored = isolated_git_check_ignore(&checkout, "secret.txt");
            assert_eq!(
                walker_ignored_exclude,
                git_ignored,
                "ferralk and git check-ignore must agree on HEAD len={}",
                head_contents.len()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn gitdir_pointer_requires_searchable_objects_and_refs_directories() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        let checkout = fixture.root.join("checkout");
        let git_dir = fixture.root.join("candidate-git");
        init_git_common_dir(&git_dir);
        fs::create_dir_all(git_dir.join("info")).expect("create info dir");
        fs::write(git_dir.join("info/exclude"), b"secret.txt\n").expect("write exclude");
        fs::create_dir_all(&checkout).expect("create checkout");
        fs::write(checkout.join(".git"), b"gitdir: ../candidate-git\n").expect("write pointer");
        fs::write(checkout.join("secret.txt"), b"fixture").expect("write secret");
        fs::write(checkout.join("visible.txt"), b"fixture").expect("write visible");

        for marker in ["objects", "refs"] {
            let marker_dir = git_dir.join(marker);

            // `0o600` (non-searchable): both Git and ferralk reject the gitdir.
            fs::set_permissions(&marker_dir, fs::Permissions::from_mode(0o600))
                .expect("chmod marker 0600");
            if fs::metadata(marker_dir.join(".")).is_ok() {
                // Privileged test process bypasses directory search bits.
                fs::set_permissions(&marker_dir, fs::Permissions::from_mode(0o755))
                    .expect("restore marker permissions");
                return;
            }
            let walk_0600 = Walker::new(&checkout)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Abort)
                .collect();
            let git_ignored_0600 = isolated_git_check_ignore(&checkout, "secret.txt");

            // `0o111` (execute-only searchable): both Git and ferralk accept the gitdir.
            fs::set_permissions(&marker_dir, fs::Permissions::from_mode(0o111))
                .expect("chmod marker 0111");
            let walk_0111 = Walker::new(&checkout)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Abort)
                .collect();
            let git_ignored_0111 = isolated_git_check_ignore(&checkout, "secret.txt");

            fs::set_permissions(&marker_dir, fs::Permissions::from_mode(0o755))
                .expect("restore marker permissions");

            let result_0600 = walk_0600.expect("non-searchable marker skips gitdir cleanly");
            assert!(result_0600.errors().is_empty());
            let walker_ignored_0600 = !relative_paths(result_0600.entries(), &checkout)
                .contains(&PathBuf::from("secret.txt"));
            assert!(
                !walker_ignored_0600,
                "0o600 {marker}/ must reject gitdir pointer"
            );
            assert_eq!(walker_ignored_0600, git_ignored_0600);

            let result_0111 = walk_0111.expect("0o111 searchable marker walks cleanly");
            assert!(result_0111.errors().is_empty());
            let walker_ignored_0111 = !relative_paths(result_0111.entries(), &checkout)
                .contains(&PathBuf::from("secret.txt"));
            assert!(
                walker_ignored_0111,
                "0o111 searchable {marker}/ must accept gitdir pointer"
            );
            assert_eq!(walker_ignored_0111, git_ignored_0111);
        }
    }

    #[cfg(unix)]
    #[test]
    fn classify_open_error_uses_file_type_for_arbitrary_errnos() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        let regular = fixture.root.join("regular.txt");
        let dir = fixture.root.join("dir");
        let fifo = fixture.root.join("pipe.fifo");
        let link_to_regular = fixture.root.join("link-to-regular");
        let missing = fixture.root.join("missing");

        fs::write(&regular, b"rules\n").expect("write regular file");
        fs::create_dir(&dir).expect("create directory");
        create_fifo(&fifo);
        symlink(&regular, &link_to_regular).expect("create symlink to regular file");

        let busy = || std::io::Error::from_raw_os_error(libc::EBUSY);

        assert!(matches!(
            super::classify_open_error(&fifo, false, busy()),
            Ok(super::BoundedFileRead::NotRegular)
        ));
        assert!(matches!(
            super::classify_open_error(&fifo, true, busy()),
            Ok(super::BoundedFileRead::NotRegular)
        ));
        assert!(matches!(
            super::classify_open_error(&dir, false, busy()),
            Ok(super::BoundedFileRead::NotRegular)
        ));
        assert!(matches!(
            super::classify_open_error(&link_to_regular, false, busy()),
            Ok(super::BoundedFileRead::NotRegular)
        ));
        assert!(matches!(
            super::classify_open_error(&missing, false, busy()),
            Ok(super::BoundedFileRead::Missing)
        ));

        let regular_err = super::classify_open_error(&regular, false, busy())
            .expect_err("EBUSY on a regular file must be propagated");
        assert_eq!(regular_err.raw_os_error(), Some(libc::EBUSY));

        let followed_regular_err = super::classify_open_error(&link_to_regular, true, busy())
            .expect_err("EBUSY on a followed link to a regular file must be propagated");
        assert_eq!(followed_regular_err.raw_os_error(), Some(libc::EBUSY));
    }

    #[test]
    fn regular_file_read_errors_are_not_masked_as_skipped_ignore_files() {
        struct FailingIgnoreReadBackend {
            make_error: fn() -> std::io::Error,
            fail_repository: bool,
        }

        impl super::DirectoryBackend for FailingIgnoreReadBackend {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                super::StdBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                if !self.fail_repository
                    && path.file_name() == Some(std::ffi::OsStr::new(".gitignore"))
                {
                    return Err((self.make_error)());
                }
                super::read_in_tree_ignore_file(path)
            }

            fn read_repository_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                if self.fail_repository {
                    return Err((self.make_error)());
                }
                super::read_bounded_file(path)
            }
        }

        let fixture = Fixture::new();
        fixture.write("visible.txt");
        fixture.write(".gitignore");
        fixture.write(".git/info/exclude");

        let error_factories: Vec<fn() -> std::io::Error> = vec![
            || std::io::Error::from(std::io::ErrorKind::InvalidInput),
            #[cfg(unix)]
            || std::io::Error::from_raw_os_error(libc::EOPNOTSUPP),
            #[cfg(unix)]
            || std::io::Error::from_raw_os_error(libc::ENXIO),
        ];

        for make_error in error_factories {
            for fail_repository in [false, true] {
                let backend = FailingIgnoreReadBackend {
                    make_error,
                    fail_repository,
                };
                let collected = Walker::new(&fixture.root)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Collect)
                    .collect_with(&backend)
                    .expect("collect policy keeps walking");
                assert_eq!(
                    collected.errors().len(),
                    1,
                    "regular-file read error must be reported (fail_repository={fail_repository})"
                );
                assert_eq!(collected.errors()[0].operation().as_str(), "read_ignore");

                let aborted = Walker::new(&fixture.root)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Abort)
                    .collect_with(&backend)
                    .expect_err("abort policy must fail on regular-file read error");
                assert_eq!(aborted.operation().as_str(), "read_ignore");
            }
        }
    }

    #[test]
    fn ignore_and_deferred_io_errors_preserve_raw_os_error() {
        use super::WalkOperation;

        fn raw_os_code(error: &super::WalkError) -> Option<super::RawOsError> {
            use std::error::Error as _;
            error
                .source()
                .and_then(|source| source.downcast_ref::<std::io::Error>())
                .and_then(std::io::Error::raw_os_error)
        }

        #[cfg(unix)]
        let expected_code: super::RawOsError = libc::EACCES;
        #[cfg(not(unix))]
        let expected_code: super::RawOsError = 5;

        let os_roundtrip =
            super::DeferredIoError::from(std::io::Error::from_raw_os_error(expected_code))
                .into_io_error();
        assert_eq!(os_roundtrip.raw_os_error(), Some(expected_code));

        let custom_roundtrip = super::DeferredIoError::from(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "synthetic budget failure",
        ))
        .into_io_error();
        assert_eq!(custom_roundtrip.raw_os_error(), None);
        assert_eq!(custom_roundtrip.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(custom_roundtrip.to_string(), "synthetic budget failure");

        struct RawOsIgnoreBackend {
            code: super::RawOsError,
            fail_repository: bool,
        }

        impl super::DirectoryBackend for RawOsIgnoreBackend {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                super::StdBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                if !self.fail_repository
                    && path.file_name() == Some(std::ffi::OsStr::new(".gitignore"))
                {
                    return Err(std::io::Error::from_raw_os_error(self.code));
                }
                super::read_in_tree_ignore_file(path)
            }

            fn read_repository_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                if self.fail_repository {
                    return Err(std::io::Error::from_raw_os_error(self.code));
                }
                super::read_bounded_file(path)
            }
        }

        let fixture = Fixture::new();
        fixture.write("visible.txt");
        fixture.write(".gitignore");
        fixture.write(".git/info/exclude");

        for fail_repository in [false, true] {
            let backend = RawOsIgnoreBackend {
                code: expected_code,
                fail_repository,
            };

            for threads in [1, 4] {
                let collected = Walker::new(&fixture.root)
                    .threads(threads)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Collect)
                    .collect_with(&backend)
                    .expect("collect keeps walking");
                assert_eq!(collected.errors().len(), 1);
                assert_eq!(collected.errors()[0].operation(), WalkOperation::ReadIgnore);
                assert_eq!(raw_os_code(&collected.errors()[0]), Some(expected_code));

                let visited = Walker::new(&fixture.root)
                    .threads(threads)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Collect)
                    .walk(&backend, &|_| Verdict::Keep)
                    .expect("visit keeps walking");
                assert_eq!(visited.errors().len(), 1);
                assert_eq!(visited.errors()[0].operation(), WalkOperation::ReadIgnore);
                assert_eq!(raw_os_code(&visited.errors()[0]), Some(expected_code));

                let aborted = Walker::new(&fixture.root)
                    .threads(threads)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Abort)
                    .collect_with(&backend)
                    .expect_err("abort returns the ignore read error");
                assert_eq!(aborted.operation(), WalkOperation::ReadIgnore);
                assert_eq!(raw_os_code(&aborted), Some(expected_code));
            }

            for policy in [ErrorPolicy::Collect, ErrorPolicy::Abort] {
                let mut stream = Walker::new(&fixture.root)
                    .respect_git_ignore(true)
                    .error_policy(policy)
                    .stream();
                let mut errors = Vec::new();
                while let Some(item) = stream.next_with(&backend) {
                    if let Err(error) = item {
                        errors.push(error);
                    }
                }
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].operation(), WalkOperation::ReadIgnore);
                assert_eq!(raw_os_code(&errors[0]), Some(expected_code));
            }
        }

        // Deferred per-entry listing errors flowing through `WalkStream` must
        // preserve `raw_os_error()` too.
        struct DeferredErrorBackend {
            root: PathBuf,
            code: super::RawOsError,
            deferred_path: PathBuf,
        }

        impl super::DirectoryBackend for DeferredErrorBackend {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                super::StdBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )?;
                if path == self.root {
                    listing.defer_error(
                        self.deferred_path.clone(),
                        std::io::Error::from_raw_os_error(self.code),
                    );
                }
                Ok(())
            }
        }

        let deferred_backend = DeferredErrorBackend {
            root: fixture.root.clone(),
            code: expected_code,
            deferred_path: fixture.root.join("broken-entry"),
        };
        let mut stream = Walker::new(&fixture.root)
            .error_policy(ErrorPolicy::Collect)
            .stream();
        let mut deferred_errors = Vec::new();
        while let Some(item) = stream.next_with(&deferred_backend) {
            if let Err(error) = item {
                deferred_errors.push(error);
            }
        }
        assert_eq!(deferred_errors.len(), 1);
        assert_eq!(deferred_errors[0].operation(), WalkOperation::ReadDir);
        assert_eq!(raw_os_code(&deferred_errors[0]), Some(expected_code));
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_ignore_file_preserves_raw_os_error_across_all_frontends() {
        use super::WalkOperation;
        use std::error::Error as _;
        use std::os::unix::fs::PermissionsExt;

        struct RestorePermissions(PathBuf);
        impl Drop for RestorePermissions {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
            }
        }

        let fixture = Fixture::new();
        fixture.write("visible.txt");
        let gitignore = fixture.root.join(".gitignore");
        fs::write(&gitignore, b"*.tmp\n").expect("write .gitignore");
        let _restore = RestorePermissions(gitignore.clone());
        fs::set_permissions(&gitignore, fs::Permissions::from_mode(0o000))
            .expect("revoke .gitignore read permission");

        // Root users bypass mode 000 permission checks; skip cleanly if the
        // host still permits reading the file.
        let Err(probe) = fs::read(&gitignore) else {
            return;
        };
        assert_eq!(probe.raw_os_error(), Some(libc::EACCES));

        let raw_os_code = |error: &super::WalkError| {
            error
                .source()
                .and_then(|source| source.downcast_ref::<std::io::Error>())
                .and_then(std::io::Error::raw_os_error)
        };

        for threads in [1, 4] {
            let collected = Walker::new(&fixture.root)
                .threads(threads)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("collect keeps walking");
            assert_eq!(collected.errors().len(), 1);
            assert_eq!(collected.errors()[0].operation(), WalkOperation::ReadIgnore);
            assert_eq!(raw_os_code(&collected.errors()[0]), Some(libc::EACCES));

            let visited = Walker::new(&fixture.root)
                .threads(threads)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Collect)
                .visit(|_| Verdict::Keep)
                .expect("visit keeps walking");
            assert_eq!(visited.errors().len(), 1);
            assert_eq!(visited.errors()[0].operation(), WalkOperation::ReadIgnore);
            assert_eq!(raw_os_code(&visited.errors()[0]), Some(libc::EACCES));
        }

        let stream_errors: Vec<_> = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream()
            .filter_map(Result::err)
            .collect();
        assert_eq!(stream_errors.len(), 1);
        assert_eq!(stream_errors[0].operation(), WalkOperation::ReadIgnore);
        assert_eq!(raw_os_code(&stream_errors[0]), Some(libc::EACCES));

        let parallel_stream_errors: Vec<_> = Walker::new(&fixture.root)
            .threads(4)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream_parallel()
            .filter_map(Result::err)
            .collect();
        assert_eq!(parallel_stream_errors.len(), 1);
        assert_eq!(
            parallel_stream_errors[0].operation(),
            WalkOperation::ReadIgnore
        );
        assert_eq!(raw_os_code(&parallel_stream_errors[0]), Some(libc::EACCES));
    }

    #[cfg(unix)]
    fn create_fifo(path: &Path) {
        let status = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .expect("run mkfifo");
        assert!(
            status.success(),
            "mkfifo {} failed: {status}",
            path.display()
        );
    }

    #[cfg(unix)]
    fn run_with_fifo_deadline<F>(description: &str, fifos: &[PathBuf], action: F)
    where
        F: FnOnce() + Send + 'static,
    {
        use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt, sync::mpsc, time::Duration};

        let (done_tx, done_rx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(action));
            let _ = done_tx.send(outcome);
        });

        match done_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {
                let _ = handle.join();
            }
            Ok(Err(payload)) => {
                let _ = handle.join();
                std::panic::resume_unwind(payload);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Best-effort unblock of any worker stuck in a blocking
                // open(O_RDONLY) on a test FIFO before failing fast.
                for fifo in fifos {
                    let _ = OpenOptions::new()
                        .write(true)
                        .custom_flags(libc::O_NONBLOCK)
                        .open(fifo);
                }
                panic!("{description} timed out after 10s (likely blocked on a FIFO)");
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = handle.join();
                panic!("{description} worker thread exited unexpectedly");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn fifo_in_tree_ignore_files_do_not_hang_or_abort() {
        for ignore_name in [".gitignore", ".ignore"] {
            let fixture = Fixture::new();
            fixture.write("visible.txt");
            fixture.write("sub/nested.txt");
            let root_fifo = fixture.root.join(ignore_name);
            let nested_fifo = fixture.root.join("sub").join(ignore_name);
            create_fifo(&root_fifo);
            create_fifo(&nested_fifo);

            for threads in [1, 4] {
                let root = fixture.root.clone();
                run_with_fifo_deadline(
                    "in-tree FIFO ignore walk",
                    &[root_fifo.clone(), nested_fifo.clone()],
                    move || {
                        let result = Walker::new(&root)
                            .respect_git_ignore(true)
                            .threads(threads)
                            .error_policy(ErrorPolicy::Abort)
                            .collect()
                            .expect("a FIFO named like an ignore file must not hang or abort");
                        assert!(result.errors().is_empty());
                        let paths = relative_paths(result.entries(), &root);
                        assert!(paths.contains(&PathBuf::from("visible.txt")));
                        assert!(paths.contains(&PathBuf::from("sub/nested.txt")));
                    },
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn fifo_git_metadata_and_gitdir_pointers_do_not_hang_or_abort() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();

        // 1. `.git` itself is a FIFO.
        let dot_git_fifo = fixture.root.join("dot-git-fifo");
        fs::create_dir_all(&dot_git_fifo).expect("create checkout");
        let fifo_dot_git = dot_git_fifo.join(".git");
        create_fifo(&fifo_dot_git);
        fs::write(dot_git_fifo.join("visible.txt"), b"fixture").expect("write entry");

        // 2. `.git` pointer targeting a FIFO.
        let pointer_to_fifo = fixture.root.join("pointer-to-fifo");
        let external_fifo = fixture.root.join("external.fifo");
        fs::create_dir_all(&pointer_to_fifo).expect("create checkout");
        create_fifo(&external_fifo);
        fs::write(pointer_to_fifo.join(".git"), b"gitdir: ../external.fifo\n")
            .expect("write pointer to FIFO");
        fs::write(pointer_to_fifo.join("visible.txt"), b"fixture").expect("write entry");

        // 3. `commondir` itself is a FIFO inside a valid private git dir.
        let fifo_commondir_checkout = fixture.root.join("fifo-commondir");
        let private_git_1 = fixture.root.join("private-git-fifo-commondir");
        fs::create_dir_all(&fifo_commondir_checkout).expect("create checkout");
        init_git_worktree_dir(&private_git_1);
        let fifo_commondir = private_git_1.join("commondir");
        create_fifo(&fifo_commondir);
        fs::write(
            fifo_commondir_checkout.join(".git"),
            b"gitdir: ../private-git-fifo-commondir\n",
        )
        .expect("write pointer");
        fs::write(fifo_commondir_checkout.join("visible.txt"), b"fixture").expect("write entry");

        // 4. `commondir` points at a FIFO.
        let commondir_to_fifo_checkout = fixture.root.join("commondir-to-fifo");
        let private_git_2 = fixture.root.join("private-git-commondir-to-fifo");
        fs::create_dir_all(&commondir_to_fifo_checkout).expect("create checkout");
        init_git_worktree_dir(&private_git_2);
        fs::write(private_git_2.join("commondir"), b"../external.fifo\n")
            .expect("write commondir pointing at FIFO");
        fs::write(
            commondir_to_fifo_checkout.join(".git"),
            b"gitdir: ../private-git-commondir-to-fifo\n",
        )
        .expect("write pointer");
        fs::write(commondir_to_fifo_checkout.join("visible.txt"), b"fixture").expect("write entry");

        // 5. `.git/config` and `.git/info/exclude` are FIFOs.
        let repo_fifo_files = fixture.root.join("repo-fifo-files");
        fs::create_dir_all(repo_fifo_files.join(".git/info")).expect("create .git/info");
        let fifo_config = repo_fifo_files.join(".git/config");
        let fifo_exclude = repo_fifo_files.join(".git/info/exclude");
        create_fifo(&fifo_config);
        create_fifo(&fifo_exclude);
        fs::write(repo_fifo_files.join("visible.txt"), b"fixture").expect("write entry");

        // 6. `.git/info/exclude` is a symlink to a FIFO.
        let symlink_to_fifo = fixture.root.join("symlink-to-fifo");
        fs::create_dir_all(symlink_to_fifo.join(".git/info")).expect("create .git/info");
        symlink(&external_fifo, symlink_to_fifo.join(".git/info/exclude"))
            .expect("symlink info/exclude to FIFO");
        fs::write(symlink_to_fifo.join("visible.txt"), b"fixture").expect("write entry");

        let fifos = vec![
            fifo_dot_git,
            external_fifo,
            fifo_commondir,
            fifo_config,
            fifo_exclude,
        ];
        let checkouts = [
            ("FIFO .git", dot_git_fifo),
            (".git pointer to FIFO", pointer_to_fifo),
            ("FIFO commondir", fifo_commondir_checkout),
            ("commondir pointer to FIFO", commondir_to_fifo_checkout),
            ("FIFO config and info/exclude", repo_fifo_files),
            ("symlinked FIFO info/exclude", symlink_to_fifo),
        ];
        for (label, checkout) in checkouts {
            run_with_fifo_deadline(label, &fifos, move || {
                let result = Walker::new(&checkout)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Abort)
                    .collect()
                    .unwrap_or_else(|error| panic!("{label} must not hang or abort: {error}"));
                assert!(result.errors().is_empty(), "{label} reported errors");
                assert!(
                    relative_paths(result.entries(), &checkout)
                        .contains(&PathBuf::from("visible.txt")),
                    "{label} lost visible.txt"
                );
            });
        }
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_fifo_ignore_and_exclude_files_are_skipped_without_masking_regular_file_errors() {
        use std::os::unix::fs::PermissionsExt;

        // Unreadable (`0o000`) FIFOs named `.gitignore`, `.ignore`, and
        // `.git/info/exclude` must be skipped rather than aborting the walk.
        for ignore_name in [".gitignore", ".ignore"] {
            let fixture = Fixture::new();
            fixture.write("visible.txt");
            let fifo_path = fixture.root.join(ignore_name);
            create_fifo(&fifo_path);
            let original_permissions = fs::symlink_metadata(&fifo_path)
                .expect("read fifo metadata")
                .permissions();
            fs::set_permissions(&fifo_path, fs::Permissions::from_mode(0o000))
                .expect("make fifo unreadable");

            let root = fixture.root.clone();
            let fifo_clone = fifo_path.clone();
            let outcome = std::panic::catch_unwind(move || {
                run_with_fifo_deadline("unreadable FIFO ignore file", &[fifo_clone], move || {
                    let result = Walker::new(&root)
                        .respect_git_ignore(true)
                        .error_policy(ErrorPolicy::Abort)
                        .collect()
                        .expect("unreadable FIFO ignore file must not abort the walk");
                    assert!(result.errors().is_empty());
                    assert!(
                        relative_paths(result.entries(), &root)
                            .contains(&PathBuf::from("visible.txt"))
                    );
                });
            });
            let _ = fs::set_permissions(&fifo_path, original_permissions);
            if let Err(payload) = outcome {
                std::panic::resume_unwind(payload);
            }
        }

        let exclude_fixture = Fixture::new();
        exclude_fixture.write("visible.txt");
        fs::create_dir_all(exclude_fixture.root.join(".git/info")).expect("create .git/info");
        let exclude_fifo = exclude_fixture.root.join(".git/info/exclude");
        create_fifo(&exclude_fifo);
        let original_permissions = fs::symlink_metadata(&exclude_fifo)
            .expect("read exclude fifo metadata")
            .permissions();
        fs::set_permissions(&exclude_fifo, fs::Permissions::from_mode(0o000))
            .expect("make exclude fifo unreadable");
        let root = exclude_fixture.root.clone();
        let fifo_clone = exclude_fifo.clone();
        let outcome = std::panic::catch_unwind(move || {
            run_with_fifo_deadline("unreadable FIFO info/exclude", &[fifo_clone], move || {
                let result = Walker::new(&root)
                    .respect_git_ignore(true)
                    .error_policy(ErrorPolicy::Abort)
                    .collect()
                    .expect("unreadable FIFO info/exclude must not abort the walk");
                assert!(result.errors().is_empty());
                assert!(
                    relative_paths(result.entries(), &root).contains(&PathBuf::from("visible.txt"))
                );
            });
        });
        let _ = fs::set_permissions(&exclude_fifo, original_permissions);
        if let Err(payload) = outcome {
            std::panic::resume_unwind(payload);
        }

        // Unreadable (`0o000`) regular `.gitignore` and `.git/info/exclude`
        // must still report `read_ignore` errors (and abort under Abort).
        for relative_path in [".gitignore", ".git/info/exclude"] {
            let fixture = Fixture::new();
            fixture.write("visible.txt");
            let file_path = fixture.root.join(relative_path);
            if let Some(parent) = file_path.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(&file_path, b"visible.txt\n").expect("write regular rule file");

            let original_permissions = fs::metadata(&file_path)
                .expect("read rule file metadata")
                .permissions();
            fs::set_permissions(&file_path, fs::Permissions::from_mode(0o000))
                .expect("make rule file unreadable");
            if fs::read(&file_path).is_ok() {
                fs::set_permissions(&file_path, original_permissions)
                    .expect("restore rule file permissions");
                continue;
            }

            let collected = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("collect policy keeps walking");
            let aborted = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .expect_err("abort policy fails on unreadable regular rule file");
            fs::set_permissions(&file_path, original_permissions)
                .expect("restore rule file permissions");

            let expected_canonical =
                fs::canonicalize(&file_path).expect("canonicalize rule file path");
            assert_eq!(collected.errors().len(), 1);
            assert_eq!(collected.errors()[0].operation().as_str(), "read_ignore");
            assert_eq!(
                fs::canonicalize(collected.errors()[0].path()).expect("canonicalize error path"),
                expected_canonical
            );
            assert_eq!(aborted.operation().as_str(), "read_ignore");
            assert_eq!(
                fs::canonicalize(aborted.path()).expect("canonicalize aborted path"),
                expected_canonical
            );
            assert!(
                relative_paths(collected.entries(), &fixture.root)
                    .contains(&PathBuf::from("visible.txt"))
            );
        }
    }

    #[test]
    fn nested_repositories_remain_traversed_with_the_outer_ignore_chain() {
        let fixture = Fixture::new();
        fixture.write("nested/.git/config");
        fixture.write("nested/outer.tmp");
        fixture.write("nested/keep.tmp");
        fixture.write("nested/inner-only.tmp");
        fs::write(fixture.root.join(".gitignore"), b"*.tmp\n").expect("write outer ignore rules");
        fs::write(
            fixture.root.join("nested/.gitignore"),
            b"!keep.tmp\ninner-only.tmp\n",
        )
        .expect("write nested repository rules");

        let result = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk nested repository");
        let paths = relative_paths(result.entries(), &fixture.root);
        assert!(paths.contains(&PathBuf::from("nested/keep.tmp")));
        assert!(!paths.contains(&PathBuf::from("nested/outer.tmp")));
        assert!(!paths.contains(&PathBuf::from("nested/inner-only.tmp")));
        assert!(
            !paths.contains(&PathBuf::from("nested/.git/config")),
            "the nested repository's control directory remains skipped"
        );
    }

    #[test]
    fn source_walk_allowlist_gitignore_descends_into_reincluded_directories() {
        // Ported from zlob/test/test_walk.zig's allowlist Gitignore regression.
        let fixture = Fixture::new();
        for path in [
            "main.rs",
            "Makefile",
            ".keep",
            "src/lib.rs",
            "src/noext",
            "src/deep/a.txt",
            "dir.d/x.md",
            "dir.d/noext",
            "plain/y.txt",
            ".git/config",
        ] {
            fixture.write(path);
        }
        fs::write(
            fixture.root.join(".gitignore"),
            b"# Ignore all\n*\n\n# Unignore all with extensions\n!*.*\n\n# Unignore all dirs\n!/**/\n",
        )
        .expect("write root gitignore");

        let expected = vec![
            PathBuf::from(".gitignore"),
            PathBuf::from(".keep"),
            PathBuf::from("dir.d"),
            PathBuf::from("dir.d/x.md"),
            PathBuf::from("main.rs"),
            PathBuf::from("plain"),
            PathBuf::from("plain/y.txt"),
            PathBuf::from("src"),
            PathBuf::from("src/deep"),
            PathBuf::from("src/deep/a.txt"),
            PathBuf::from("src/lib.rs"),
        ];
        let options = WalkOptions::default().sort(true);
        let serial = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .options(options)
            .collect()
            .expect("serial Gitignore walk succeeds");
        let parallel = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(4)
            .options(options)
            .collect()
            .expect("parallel Gitignore walk succeeds");
        let mut streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(options)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect("stream Gitignore walk succeeds");
        streamed.sort_by(|left, right| left.path().cmp(right.path()));

        assert_eq!(relative_paths(serial.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(parallel.entries(), &fixture.root), expected);
        assert_eq!(relative_paths(&streamed, &fixture.root), expected);
    }

    /// The ignore chain travels with the directory tasks, so no directory is
    /// read twice however many workers share the walk.
    #[test]
    fn every_ignore_file_is_read_once_per_walk() {
        let fixture = Fixture::new();
        fixture.write(".gitignore");
        fixture.write("src/.gitignore");
        fixture.write("src/nested/.gitignore");
        for branch in 0..6 {
            fixture.write(format!("src/nested/branch-{branch}/leaf.txt"));
            fixture.write(format!("docs/branch-{branch}/leaf.md"));
        }

        for threads in [1, 4] {
            let backend = CountingBackend::default();
            let _ = Walker::new(&fixture.root)
                .threads(threads)
                .respect_git_ignore(true)
                .collect_with(&backend)
                .expect("walk succeeds");

            let repeated = backend
                .ignore_reads()
                .into_iter()
                .filter(|(_, reads)| *reads > 1)
                .collect::<Vec<_>>();
            assert!(
                repeated.is_empty(),
                "with {threads} threads these ignore files were read more than once: {repeated:?}"
            );
            assert!(
                backend
                    .ignore_reads()
                    .iter()
                    .any(|(path, _)| path.ends_with("src/.gitignore")),
                "the walk has to read the nested ignore files through the backend"
            );
        }
    }

    #[test]
    fn oversized_ignore_files_follow_the_configured_error_policy() {
        let fixture = Fixture::new();
        fixture.write("visible.txt");
        let ignore_path = fixture.root.join(".gitignore");
        let ignore_file = fs::File::create(&ignore_path).expect("create oversized ignore file");
        ignore_file
            .set_len(super::MAX_IGNORE_FILE_BYTES + 1)
            .expect("size oversized ignore file");

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .threads(threads)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("collect policy keeps walking");
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].operation().as_str(), "read_ignore");
            assert_eq!(result.errors()[0].path(), ignore_path);
            assert!(
                relative_paths(result.entries(), &fixture.root)
                    .contains(&PathBuf::from("visible.txt")),
                "an unreadable rule file cannot silently hide unrelated entries"
            );
        }

        let skipped = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .error_policy(ErrorPolicy::Skip)
            .collect()
            .expect("skip policy keeps walking");
        assert!(skipped.errors().is_empty());

        let aborted = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect_err("abort policy reports the ignore failure immediately");
        assert_eq!(aborted.operation().as_str(), "read_ignore");
        assert_eq!(aborted.path(), ignore_path);

        let streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream()
            .collect::<Vec<_>>();
        assert_eq!(
            streamed.iter().filter(|item| item.is_err()).count(),
            1,
            "the stream yields the ignore failure exactly once"
        );
        assert!(streamed.iter().any(|item| {
            item.as_ref()
                .is_ok_and(|entry| entry.path().ends_with("visible.txt"))
        }));
    }

    #[test]
    fn component_exploding_ignore_file_follows_the_configured_error_policy() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.root.join(".git")).expect("create git dir");
        fixture.write("visible.txt");
        fixture.write("kept.log");
        let ignore_path = fixture.root.join(".gitignore");
        let mut contents = Vec::from(&b"*.log\n"[..]);
        for _ in 0..500_000 {
            contents.extend_from_slice(b"a/");
        }
        contents.push(b'\n');
        fs::write(&ignore_path, contents).expect("write component-exploding ignore file");

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .threads(threads)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("collect policy keeps walking");
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].operation().as_str(), "read_ignore");
            assert_eq!(result.errors()[0].path(), ignore_path);
            assert_eq!(
                result.errors()[0].io_kind(),
                std::io::ErrorKind::InvalidData
            );
            let paths = relative_paths(result.entries(), &fixture.root);
            assert!(paths.contains(&PathBuf::from("visible.txt")));
            assert!(
                paths.contains(&PathBuf::from("kept.log")),
                "an offending ignore file must be rolled back atomically, never partially applied"
            );
        }

        let skipped = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .error_policy(ErrorPolicy::Skip)
            .collect()
            .expect("skip policy keeps walking");
        assert!(skipped.errors().is_empty());
        assert!(
            relative_paths(skipped.entries(), &fixture.root).contains(&PathBuf::from("kept.log"))
        );

        let aborted = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .threads(1)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect_err("abort policy reports the ignore failure immediately");
        assert_eq!(aborted.operation().as_str(), "read_ignore");
        assert_eq!(aborted.path(), ignore_path);
        assert_eq!(aborted.io_kind(), std::io::ErrorKind::InvalidData);

        let streamed = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .error_policy(ErrorPolicy::Collect)
            .stream()
            .collect::<Vec<_>>();
        assert_eq!(
            streamed.iter().filter(|item| item.is_err()).count(),
            1,
            "the stream yields the ignore failure exactly once"
        );
        assert!(streamed.iter().any(|item| {
            item.as_ref()
                .is_ok_and(|entry| entry.path().ends_with("kept.log"))
        }));
    }

    #[test]
    fn cumulative_ignore_chain_budget_reports_read_ignore_and_keeps_ancestor_rules() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.root.join(".git")).expect("create git dir");
        fixture.write("a/b/c/d/ignored.log");
        fixture.write("a/b/c/d/keep.txt");
        fixture.write("a/b/c/d/e/sub_ignored.log");
        fixture.write("a/b/c/d/e/sub_keep.txt");

        // Each ancestor `.gitignore` uses 240,000 `**\/` (`AnyDirsNonEmpty`)
        // components, staying under the 250,000-unit and 256 MiB per-file
        // ceilings so four ancestors occupy ~960,000 units of the 1,000,000-unit
        // active-chain budget on every architecture.
        let ancestor_parts = 240_000;
        let overflow_parts = 50_000;

        let mut heavy = Vec::with_capacity(6 + ancestor_parts * 4 + 2);
        heavy.extend_from_slice(b"*.log\n");
        for _ in 0..ancestor_parts {
            heavy.extend_from_slice(b"**\\/");
        }
        heavy.extend_from_slice(b"x\n");

        for dir in ["", "a", "a/b", "a/b/c"] {
            let path = if dir.is_empty() {
                fixture.root.join(".gitignore")
            } else {
                fixture.root.join(dir).join(".gitignore")
            };
            fs::write(path, &heavy).expect("write ancestor ignore file");
        }

        // The fifth directory in the chain breaches the 1,000,000-unit
        // cumulative chain ceiling on its third line; its earlier lines
        // (`keep.txt`, `sub_keep.txt`) must be rolled back while ancestor
        // `*.log` rules stay active.
        let overflow_path = fixture.root.join("a/b/c/d/.gitignore");
        let mut overflow = Vec::from(&b"keep.txt\nsub_keep.txt\n"[..]);
        for _ in 0..overflow_parts {
            overflow.extend_from_slice(b"**\\/");
        }
        overflow.extend_from_slice(b"y\n");
        fs::write(&overflow_path, overflow).expect("write chain-overflow ignore file");

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .respect_git_ignore(true)
                .threads(threads)
                .error_policy(ErrorPolicy::Collect)
                .collect()
                .expect("collect policy keeps walking");
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].operation().as_str(), "read_ignore");
            assert_eq!(result.errors()[0].path(), overflow_path);
            assert_eq!(
                result.errors()[0].io_kind(),
                std::io::ErrorKind::InvalidData
            );
            let paths = relative_paths(result.entries(), &fixture.root);
            assert!(!paths.contains(&PathBuf::from("a/b/c/d/ignored.log")));
            assert!(paths.contains(&PathBuf::from("a/b/c/d/keep.txt")));
            assert!(!paths.contains(&PathBuf::from("a/b/c/d/e/sub_ignored.log")));
            assert!(paths.contains(&PathBuf::from("a/b/c/d/e/sub_keep.txt")));
        }

        // Walking a subtree rooted below the overflow exercises
        // `IgnoreScope::for_root`'s ancestor-loading loop as well.
        let subtree_root = fixture.root.join("a/b/c/d/e");
        let subtree = Walker::new(&subtree_root)
            .respect_git_ignore(true)
            .threads(1)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("subtree collect keeps walking");
        assert_eq!(subtree.errors().len(), 1);
        assert_eq!(subtree.errors()[0].operation().as_str(), "read_ignore");
        assert_eq!(
            subtree.errors()[0].io_kind(),
            std::io::ErrorKind::InvalidData
        );
        let subtree_paths = relative_paths(subtree.entries(), &subtree_root);
        assert!(!subtree_paths.contains(&PathBuf::from("sub_ignored.log")));
        assert!(subtree_paths.contains(&PathBuf::from("sub_keep.txt")));
    }

    /// The chain is rebuilt per directory now, so a rule at the root still has
    /// to reach an entry several levels down, and a rule closer to the entry
    /// still has to win.
    #[test]
    fn root_rules_reach_deep_entries_and_deeper_rules_win() {
        let fixture = Fixture::new();
        fixture.write("a/b/c/deep.log");
        fixture.write("a/b/other.log");
        fixture.write("a/b/c/keep.txt");
        fs::write(fixture.root.join(".gitignore"), b"*.log\n").expect("write root gitignore");
        fs::write(fixture.root.join("a/b/c/.gitignore"), b"!deep.log\n")
            .expect("write nested gitignore");

        let walked = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        let paths = relative_paths(walked.entries(), &fixture.root);

        assert!(
            !paths.contains(&PathBuf::from("a/b/other.log")),
            "a root rule has to reach entries below it"
        );
        assert!(
            paths.contains(&PathBuf::from("a/b/c/deep.log")),
            "the ignore file closest to the entry decides"
        );
        assert!(paths.contains(&PathBuf::from("a/b/c/keep.txt")));
    }

    /// Directory-only rules and rules that span levels have to behave the same
    /// however the entry is reached.
    #[test]
    fn directory_rules_and_spanning_rules_apply_per_directory() {
        let fixture = Fixture::new();
        fixture.write("logs");
        fixture.write("build/main.o");
        fixture.write("a/b/temp/c/note.txt");
        fixture.write("a/b/kept.txt");
        fs::write(
            fixture.root.join(".gitignore"),
            b"logs/\nbuild/\n**/temp/**\n",
        )
        .expect("write root gitignore");

        let walked = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        let paths = relative_paths(walked.entries(), &fixture.root);

        assert!(
            paths.contains(&PathBuf::from("logs")),
            "a directory-only rule must not match a file of the same name"
        );
        assert!(!paths.contains(&PathBuf::from("build")));
        assert!(!paths.contains(&PathBuf::from("build/main.o")));
        assert!(!paths.contains(&PathBuf::from("a/b/temp/c/note.txt")));
        assert!(paths.contains(&PathBuf::from("a/b/kept.txt")));
    }

    /// Each frontend now builds the ignore chain along its own descent, so the
    /// three have to agree on a tree that exercises it.
    #[test]
    fn the_three_frontends_agree_on_nested_ignore_files() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/debug.log");
        fixture.write("src/keep.log");
        fixture.write("src/nested/deep.log");
        fixture.write("docs/guide.md");
        fixture.write("build/main.o");
        fixture.write("build/keep.txt");
        fs::write(fixture.root.join(".gitignore"), b"*.log\nbuild/\n")
            .expect("write root gitignore");
        fs::write(fixture.root.join("src/.gitignore"), b"!keep.log\n")
            .expect("write nested gitignore");
        fs::write(fixture.root.join("build/.gitignore"), b"!keep.txt\n").expect("write re-include");
        fs::create_dir_all(fixture.root.join(".git/info")).expect("create git directory");
        fs::write(fixture.root.join(".git/info/exclude"), b"*.md\n")
            .expect("write repository excludes");

        assert_frontends_agree("nested ignore files", &fixture.root, || {
            Walker::new(&fixture.root).respect_git_ignore(true)
        });

        let walked = Walker::new(&fixture.root)
            .respect_git_ignore(true)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        let paths = relative_paths(walked.entries(), &fixture.root);
        assert!(
            !paths.contains(&PathBuf::from("docs/guide.md")),
            "the repository excludes have to apply"
        );
        assert!(paths.contains(&PathBuf::from("src/keep.log")));
        assert!(!paths.contains(&PathBuf::from("src/nested/deep.log")));
    }

    /// Both prefilters are derived from the expanded alternatives, and both go
    /// quiet as soon as one alternative cannot contribute a value.
    #[test]
    fn brace_alternatives_carry_the_planner_prefilters() {
        let sources = traversal_pattern(b"**/*.{ts,tsx}");
        assert!(sources.matches_extension(b"src/app.ts"));
        assert!(sources.matches_extension(b"src/app.tsx"));
        assert!(!sources.matches_extension(b"src/app.js"));
        assert!(!sources.matches_extension(b"src/app"));

        let scoped = traversal_pattern(b"{src,lib}/**/*.ts");
        assert!(scoped.could_match_descendant(b"src"));
        assert!(scoped.could_match_descendant(b"lib"));
        assert!(scoped.could_match_descendant(b"src/nested"));
        assert!(!scoped.could_match_descendant(b"docs"));
        assert!(!scoped.could_match_descendant(b"node_modules"));

        let nested = traversal_pattern(b"{src/{a,b},lib}/**");
        assert!(nested.could_match_descendant(b"src"));
        assert!(nested.could_match_descendant(b"src/a"));
        assert!(!nested.could_match_descendant(b"src/c"));

        // One alternative without a literal root, or without a literal
        // extension, switches the whole prefilter off rather than pruning what
        // that alternative could still match.
        let partial_root = traversal_pattern(b"{src,*}/**/*.ts");
        assert!(partial_root.could_match_descendant(b"docs"));
        let partial_extension = traversal_pattern(b"**/*.{ts,*}");
        assert!(partial_extension.matches_extension(b"src/app.js"));
    }

    /// The planner prefilters are literal prefixes and literal extensions, so
    /// `match_hidden` changes what the matcher accepts without changing what
    /// the planner is allowed to prune.
    #[test]
    fn match_hidden_widens_the_matcher_without_moving_the_planner_prefilters() {
        let hidden = traversal_pattern_options(true);
        let scoped = TraversalPattern::compile(b"site/**/*.ts", hidden).expect("valid include");
        assert!(scoped.could_match_descendant(b"site/.react-router"));
        assert!(scoped.matches(
            b"site/.react-router/routes.ts",
            false,
            WildcardMode::ComponentScoped
        ));
        assert!(scoped.matches_extension(b"site/.react-router/routes.ts"));
        assert!(!scoped.could_match_descendant(b".react-router"));

        // Same pattern, same prefilters, and only the matcher verdict differs.
        let default = traversal_pattern(b"site/**/*.ts");
        assert!(default.could_match_descendant(b"site/.react-router"));
        assert!(!default.matches(
            b"site/.react-router/routes.ts",
            false,
            WildcardMode::ComponentScoped
        ));
        assert_eq!(default.literal_roots, scoped.literal_roots);
        assert_eq!(default.extensions, scoped.extensions);

        // A hidden literal root is its own prefilter under either setting: a
        // literal period is not a wildcard.
        let literal = TraversalPattern::compile(b".claude/**/*.ts", hidden).expect("valid include");
        assert!(literal.could_match_descendant(b".claude"));
        assert!(traversal_pattern(b".claude/**/*.ts").matches(
            b".claude/agents/run.ts",
            false,
            WildcardMode::ComponentScoped
        ));
    }

    /// The option and the patterns are set in either order, so a builder that
    /// enables it last still compiles every pattern under it.
    #[test]
    fn match_hidden_applies_to_patterns_added_before_and_after_it() {
        let fixture = Fixture::new();
        fixture.write(".react-router/types.ts");
        fixture.write("src/app.ts");

        let walk = |walker: Walker| {
            relative_paths(
                walker
                    .options(WalkOptions::default().sort(true))
                    .collect()
                    .expect("walk succeeds")
                    .entries(),
                &fixture.root,
            )
        };
        let before = walk(
            Walker::new(&fixture.root)
                .match_hidden(true)
                .include("**/*.ts")
                .expect("valid include"),
        );
        let after = walk(
            Walker::new(&fixture.root)
                .include("**/*.ts")
                .expect("valid include")
                .match_hidden(true),
        );
        assert_eq!(
            before,
            vec![
                PathBuf::from(".react-router/types.ts"),
                PathBuf::from("src/app.ts"),
            ]
        );
        assert_eq!(after, before);

        // And switching it back off returns the default verdict.
        assert_eq!(
            walk(
                Walker::new(&fixture.root)
                    .match_hidden(true)
                    .include("**/*.ts")
                    .expect("valid include")
                    .match_hidden(false),
            ),
            vec![PathBuf::from("src/app.ts")]
        );
    }

    /// The planner expands before it compiles, so a pattern the expansion
    /// itself rejects has to reach the caller as that rejection.
    #[test]
    fn an_unexpandable_include_is_reported_as_a_pattern_error() {
        let beyond = "{a,b}".repeat(13);
        let error = Walker::new(".")
            .include(&beyond)
            .expect_err("the expansion budget rejects this pattern");
        assert_eq!(error.message(), "too many brace alternatives");
        assert_eq!(
            error.offset(),
            ferralk_glob::Pattern::compile(&beyond, traversal_pattern_options(false))
                .expect_err("the matcher rejects it the same way")
                .offset()
        );
    }

    /// A braced include may return exactly what its alternatives return
    /// together: the prefilters must not narrow that, and must not widen it.
    #[test]
    fn a_brace_include_returns_the_union_of_its_alternatives() {
        let fixture = Fixture::new();
        fixture.write("src/app.ts");
        fixture.write("src/app.tsx");
        fixture.write("src/app.js");
        fixture.write("src/nested/deep.ts");
        fixture.write("lib/util.ts");
        fixture.write("lib/util.rs");
        fixture.write("docs/guide.md");
        fixture.write("docs/nested/notes.md");
        fixture.write("node_modules/pkg/index.ts");

        let walk = |pattern: &str| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        for pattern in [
            "**/*.{ts,tsx}",
            "{src,lib}/**/*.ts",
            "{src,docs}/**",
            "src/{app,nested}*",
            "{src,lib}/**/*.{ts,rs}",
        ] {
            let alternatives =
                ferralk_glob::expand_braces(pattern, traversal_pattern_options(false))
                    .expect("expandable pattern");
            let mut union = alternatives
                .iter()
                .flat_map(|alternative| {
                    walk(std::str::from_utf8(alternative).expect("ASCII fixture pattern"))
                })
                .collect::<Vec<_>>();
            union.sort_unstable();
            union.dedup();
            assert_eq!(walk(pattern), union, "{pattern}");
        }
    }

    /// The two readings, through the walker rather than the matcher.
    ///
    /// This is the whole point of the option: a pattern carried over from
    /// `globset` selects what it selected there.
    #[test]
    fn the_wildcard_mode_decides_how_far_a_wildcard_reaches() {
        let fixture = Fixture::new();
        fixture.write("main.ts");
        fixture.write("src/app.ts");
        fixture.write("src/deep/nested.ts");
        fixture.write("other/stray.ts");

        let walk = |mode: WildcardMode, pattern: &str| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(mode)
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(
            walk(WildcardMode::ComponentScoped, "*.ts"),
            vec![PathBuf::from("main.ts")],
            "the default keeps a wildcard inside its component"
        );
        assert_eq!(
            walk(WildcardMode::SeparatorCrossing, "*.ts"),
            vec![
                PathBuf::from("main.ts"),
                PathBuf::from("other/stray.ts"),
                PathBuf::from("src/app.ts"),
                PathBuf::from("src/deep/nested.ts"),
            ],
            "crossing reads the pattern the way globset does"
        );

        // A literal prefix still holds under crossing, which is what keeps the
        // planner allowed to prune on it.
        assert_eq!(
            walk(WildcardMode::SeparatorCrossing, "src/*.ts"),
            vec![
                PathBuf::from("src/app.ts"),
                PathBuf::from("src/deep/nested.ts")
            ],
            "crossing reaches below the prefix, never outside it"
        );
        assert_eq!(
            walk(WildcardMode::ComponentScoped, "src/*.ts"),
            vec![PathBuf::from("src/app.ts")]
        );
    }

    /// Excludes are read the same way as includes, so one mode governs the
    /// whole walk rather than half of it.
    #[test]
    fn the_wildcard_mode_governs_excludes_too() {
        let fixture = Fixture::new();
        fixture.write("keep.rs");
        fixture.write("drop.tmp");
        fixture.write("src/drop.tmp");

        let walk = |mode: WildcardMode| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(mode)
                .exclude("*.tmp")
                .expect("valid exclude")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(
            walk(WildcardMode::ComponentScoped),
            vec![PathBuf::from("keep.rs"), PathBuf::from("src/drop.tmp")],
            "a component-scoped exclude only reaches the root component"
        );
        assert_eq!(
            walk(WildcardMode::SeparatorCrossing),
            vec![PathBuf::from("keep.rs")],
            "a crossing exclude reaches every level"
        );
    }

    /// How far a wildcard reaches and whether it may reach a dot-leading name
    /// are separate questions, and the mode answers only the first.
    #[test]
    fn the_wildcard_mode_leaves_the_hidden_policy_alone() {
        let fixture = Fixture::new();
        fixture.write("visible.ts");
        fixture.write(".hidden.ts");
        fixture.write("src/visible.ts");
        fixture.write("src/.hidden.ts");
        fixture.write(".config/inside.ts");

        let walk = |match_hidden: bool| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(WildcardMode::SeparatorCrossing)
                .match_hidden(match_hidden)
                .include("*.ts")
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(
            walk(false),
            vec![PathBuf::from("src/visible.ts"), PathBuf::from("visible.ts")],
            "crossing reaches deeper, not into hidden names"
        );
        assert_eq!(
            walk(true),
            vec![
                PathBuf::from(".config/inside.ts"),
                PathBuf::from(".hidden.ts"),
                PathBuf::from("src/.hidden.ts"),
                PathBuf::from("src/visible.ts"),
                PathBuf::from("visible.ts"),
            ],
            "match_hidden opens hidden names at every level a crossing wildcard reaches"
        );

        // Traversal still decides what the matcher ever sees.
        let skipped = Walker::new(&fixture.root)
            .wildcard_mode(WildcardMode::SeparatorCrossing)
            .match_hidden(true)
            .include("*.ts")
            .expect("valid include")
            .options(
                WalkOptions::default()
                    .sort(true)
                    .files_only(true)
                    .skip_hidden(true),
            )
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(skipped.entries(), &fixture.root),
            vec![PathBuf::from("src/visible.ts"), PathBuf::from("visible.ts")],
            "skip_hidden keeps hidden entries away from the matcher under either mode"
        );
    }

    /// Excludes apply in every directory the walk enters, hidden ones
    /// included, the way a `.gitignore` line does (#424): a wildcard in an
    /// exclude covers a leading period whatever `match_hidden` says.
    #[test]
    fn excludes_apply_inside_hidden_directories() {
        let fixture = Fixture::new();
        for path in [
            ".cache/node_modules/a.ts",
            ".git/HEAD",
            ".x.log",
            "a.log",
            "node_modules/b.ts",
            "src/.y.log",
            "src/main.ts",
        ] {
            fixture.write(path);
        }
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let every_file = paths(&[
            ".cache/node_modules/a.ts",
            ".git/HEAD",
            ".x.log",
            "a.log",
            "node_modules/b.ts",
            "src/.y.log",
            "src/main.ts",
        ]);
        let without = |removed: &[&str]| -> Vec<PathBuf> {
            every_file
                .iter()
                .filter(|path| !removed.iter().any(|removed| path == &Path::new(removed)))
                .cloned()
                .collect()
        };

        for match_hidden in [false, true] {
            for mode in [
                WildcardMode::ComponentScoped,
                WildcardMode::SeparatorCrossing,
            ] {
                let walk = |exclude: &str, options: WalkOptions| -> Vec<PathBuf> {
                    let build = || {
                        Walker::new(&fixture.root)
                            .match_hidden(match_hidden)
                            .wildcard_mode(mode)
                            .exclude(exclude)
                            .expect("valid exclude")
                            .options(options.sort(true).files_only(true))
                    };
                    assert_frontends_agree(exclude, &fixture.root, build);
                    relative_paths(
                        build()
                            .threads(1)
                            .collect()
                            .expect("walk succeeds")
                            .entries(),
                        &fixture.root,
                    )
                };
                let label = format!("match_hidden {match_hidden}, {mode:?}");
                let default = WalkOptions::default();

                let node_modules = without(&[".cache/node_modules/a.ts", "node_modules/b.ts"]);
                assert_eq!(
                    walk("**/node_modules/**", default),
                    node_modules,
                    "{label}: `**` reaches below a hidden directory"
                );
                assert_eq!(
                    walk("**/node_modules/", default),
                    node_modules,
                    "{label}: a directory-only exclude matches below a hidden directory"
                );
                assert_eq!(
                    walk(&fixture.absolute("/**/node_modules/**"), default),
                    node_modules,
                    "{label}: an absolute exclude is rewritten into the same rule"
                );

                // `*` covers a leading period, as it does in `.gitignore`. How
                // far it reaches is still the wildcard mode's question.
                let top_level_logs = without(&[".x.log", "a.log"]);
                let every_log = without(&[".x.log", "a.log", "src/.y.log"]);
                assert_eq!(
                    walk("*.log", default),
                    match mode {
                        WildcardMode::ComponentScoped => top_level_logs,
                        _ => every_log.clone(),
                    },
                    "{label}: `*.log` covers `.x.log`"
                );
                assert_eq!(walk("**/*.log", default), every_log, "{label}");

                // Naming a hidden component was always enough.
                assert_eq!(walk(".git/**", default), without(&[".git/HEAD"]), "{label}");

                // `skip_hidden` still removes hidden entries before any
                // pattern is consulted.
                assert_eq!(
                    walk("**/*.log", default.skip_hidden(true)),
                    paths(&["node_modules/b.ts", "src/main.ts"]),
                    "{label}"
                );
            }
        }
    }

    /// Only what an exclude removes grows under #424: what an include selects
    /// still follows `match_hidden`, and a hidden entry an include names
    /// literally is now removed by a wildcard exclude that covers it.
    #[test]
    fn hidden_aware_excludes_leave_include_selection_alone() {
        let fixture = Fixture::new();
        for path in [
            ".cache/a.ts",
            ".cache/node_modules/b.ts",
            ".github/README.md",
            ".github/workflows/ci.yml",
            "src/.d.ts",
            "src/c.ts",
        ] {
            fixture.write(path);
        }
        let walk = |match_hidden: bool, include: &str, exclude: Option<&str>| -> Vec<PathBuf> {
            let build = || {
                let mut walker = Walker::new(&fixture.root)
                    .match_hidden(match_hidden)
                    .include(include)
                    .expect("valid include")
                    .options(WalkOptions::default().sort(true).files_only(true));
                if let Some(exclude) = exclude {
                    walker = walker.exclude(exclude).expect("valid exclude");
                }
                walker
            };
            assert_frontends_agree(include, &fixture.root, build);
            relative_paths(
                build()
                    .threads(1)
                    .collect()
                    .expect("walk succeeds")
                    .entries(),
                &fixture.root,
            )
        };
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();

        assert_eq!(walk(false, "**/*.ts", None), paths(&["src/c.ts"]));
        assert_eq!(
            walk(false, "**/*.ts", Some("**/node_modules/**")),
            paths(&["src/c.ts"]),
            "the exclude does not make the include reach hidden entries"
        );
        assert_eq!(
            walk(true, "**/*.ts", None),
            paths(&[
                ".cache/a.ts",
                ".cache/node_modules/b.ts",
                "src/.d.ts",
                "src/c.ts"
            ])
        );
        assert_eq!(
            walk(true, "**/*.ts", Some("**/node_modules/**")),
            paths(&[".cache/a.ts", "src/.d.ts", "src/c.ts"])
        );
        assert_eq!(
            walk(false, "src/.d.ts", Some("**/*.js")),
            paths(&["src/.d.ts"]),
            "an exclude that does not match leaves a literal hidden include alone"
        );

        for match_hidden in [false, true] {
            assert_eq!(
                walk(match_hidden, ".github/**", None),
                paths(&[".github/README.md", ".github/workflows/ci.yml"])
            );
            assert_eq!(
                walk(match_hidden, ".github/**", Some("**/*.yml")),
                paths(&[".github/README.md"]),
                "a wildcard exclude removes a hidden entry the include names literally"
            );
        }
    }

    /// An absolute pattern selects what the same pattern written relative to
    /// the root selects, which is the whole point of rewriting it.
    #[test]
    fn an_absolute_pattern_means_what_its_relative_spelling_means() {
        let fixture = Fixture::new();
        fixture.write("src/a.ts");
        fixture.write("src/deep/b.ts");
        fixture.write("other/c.ts");

        let walk = |pattern: &str| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        for (absolute, relative) in [
            ("/src/*.ts", "src/*.ts"),
            ("/**/*.ts", "**/*.ts"),
            ("/src/**", "src/**"),
            // A brace root from #20 survives the rewrite.
            ("/{src,other}/*.ts", "{src,other}/*.ts"),
            // The separator that joins the root to the rest is not doubled
            // into the pattern, which is what a root ending in one produces.
            ("//src/*.ts", "src/*.ts"),
            ("/./src/*.ts", "src/*.ts"),
        ] {
            assert_eq!(
                walk(&fixture.absolute(absolute)),
                walk(relative),
                "absolute {absolute} must select what {relative} selects"
            );
        }
        // Not vacuously equal.
        assert_eq!(
            walk(&fixture.absolute("/src/*.ts")),
            vec![PathBuf::from("src/a.ts")]
        );
    }

    /// A caller holding an absolute pattern for a root whose name contains
    /// pattern syntax escapes that syntax, and the walk selects what the
    /// relative spelling selects. Every name here is legal on Windows too.
    #[test]
    fn an_absolute_pattern_may_spell_its_root_with_escapes() {
        let fixture = Fixture::new();
        let name = "brace{a,b} [1] @(x)!+";
        fixture.write(format!("{name}/src/a.ts"));
        fixture.write(format!("{name}/src/deep/b.ts"));
        let root = fixture.root.join(name);
        let escaped = ferralk_glob::escape_str(name);

        let walk = |pattern: &str| -> Vec<PathBuf> {
            let result = Walker::new(&root)
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &root)
        };

        assert_eq!(
            walk(&fixture.absolute(&format!("/{escaped}/src/*.ts"))),
            vec![PathBuf::from("src/a.ts")]
        );
        assert_eq!(
            walk(&fixture.absolute(&format!("/{escaped}/**/*.ts"))),
            walk("**/*.ts")
        );
        // Unescaped, the same bytes are syntax at the root, and refused.
        assert!(
            Walker::new(&root)
                .include(fixture.absolute(&format!("/{name}/src/*.ts")))
                .is_err()
        );
    }

    /// `ferralk_glob::escape` turns a name into a walker pattern that selects
    /// that entry and nothing else, as an include and as an exclude, for names
    /// whose unescaped spelling would select their siblings instead.
    #[test]
    fn an_escaped_name_selects_exactly_that_entry() {
        let fixture = Fixture::new();
        let syntax = [
            "a[b]",
            "{x,y}",
            "@(q)",
            "!neg",
            "+(p)",
            "c,d",
            "e f",
            ".hidden[1]",
        ];
        // What the unescaped spellings above would select instead.
        let siblings = ["a", "b", "x", "y", "q", "neg", "p", "ab"];
        let mut names = [&syntax[..], &siblings[..]].concat();
        if cfg!(unix) {
            // Bytes a Windows name cannot contain.
            names.extend(["*", "?", r"back\slash", "p|q", "backslash"]);
        }
        for name in &names {
            fixture.write(format!("dir/{name}"));
        }
        let root = fixture.root.join("dir");
        let files = || WalkOptions::default().sort(true).files_only(true);

        for name in &names {
            let escaped = ferralk_glob::escape(name);
            let included = Walker::new(&root)
                .include(&escaped)
                .expect("an escaped name is a valid include")
                .options(files())
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                relative_paths(included.entries(), &root),
                vec![PathBuf::from(name)],
                "include {name}"
            );

            let excluded = Walker::new(&root)
                .exclude(&escaped)
                .expect("an escaped name is a valid exclude")
                .options(files())
                .collect()
                .expect("walk succeeds");
            let mut rest: Vec<PathBuf> = names
                .iter()
                .filter(|other| *other != name)
                .map(PathBuf::from)
                .collect();
            rest.sort();
            assert_eq!(
                relative_paths(excluded.entries(), &root),
                rest,
                "exclude {name}"
            );
        }
    }

    /// Every escaped relative path is a pattern the walker accepts, unless the
    /// path itself has a shape no walk candidate has: an empty, `.` or `..`
    /// component, a trailing `/`, or on Windows a byte no name can contain.
    #[test]
    fn the_walker_accepts_every_escaped_candidate_path() {
        const ALPHABET: &[u8] = b"\\*?[]{}(),|!@+-^./aZ: \xc3\xa9";
        let mut seed = 0x0E5C_A9ED_7A1C_0001_u64;
        let mut next = move |bound: usize| {
            seed = seed.wrapping_mul(0x2545_F491_4F6C_DD1D).wrapping_add(1);
            (usize::try_from(seed >> 33).expect("31 bits fit a usize")) % bound
        };
        let mut accepted = 0;
        for _ in 0..5_000 {
            let text: Vec<u8> = (0..1 + next(10))
                .map(|_| ALPHABET[next(ALPHABET.len())])
                .collect();
            let path_shaped = text
                .split(|&byte| byte == b'/')
                .any(|component| matches!(component, b"" | b"." | b".."));
            let windows_forbidden =
                cfg!(windows) && text.iter().any(|byte| b"\\:*?\"<>|".contains(byte));
            if path_shaped || windows_forbidden {
                continue;
            }
            let escaped = ferralk_glob::escape(&text);
            let mut walker = Walker::new(".");
            for result in [
                walker.try_include(&escaped).map(|_| ()),
                walker.try_exclude(&escaped).map(|_| ()),
            ] {
                if let Err(error) = result {
                    panic!("{:?} was rejected: {error}", String::from_utf8_lossy(&text));
                }
            }
            accepted += 1;
        }
        assert!(accepted > 1_000, "only {accepted} paths were generated");
    }

    /// The mode from #83 is about how far a wildcard reaches, and rewriting is
    /// about where the pattern starts, so the two compose without either
    /// knowing about the other.
    #[test]
    fn an_absolute_pattern_is_read_under_the_walk_s_wildcard_mode() {
        let fixture = Fixture::new();
        fixture.write("src/a.ts");
        fixture.write("src/deep/b.ts");

        let walk = |mode: WildcardMode| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(mode)
                .include(fixture.absolute("/src/*.ts"))
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(
            walk(WildcardMode::ComponentScoped),
            vec![PathBuf::from("src/a.ts")]
        );
        assert_eq!(
            walk(WildcardMode::SeparatorCrossing),
            vec![PathBuf::from("src/a.ts"), PathBuf::from("src/deep/b.ts")]
        );
    }

    /// The root never changes a relative pattern, so the roots of one walker
    /// hold one copy of it, whether the root came before or after the pattern
    /// and across a later `match_hidden` recompile. An absolute pattern is
    /// rewritten per root and keeps one copy each.
    #[test]
    fn roots_share_every_relative_pattern() {
        let fixture = Fixture::new();
        fixture.write("one/src/a.ts");
        fixture.write("one/src/.hidden.ts");
        fixture.write("two/src/b.ts");
        let one = fixture.root.join("one");
        let two = fixture.root.join("two");
        let absolute = fixture.absolute("/one/src/*.ts");

        let walker = Walker::new(&one)
            .include("src/*.ts")
            .expect("valid include")
            .exclude("**/skip/**")
            .expect("valid exclude")
            .add_root(&two)
            .expect("the patterns compile for the new root")
            .include(&absolute)
            .expect("valid absolute include")
            .include("lib/**")
            .expect("valid include")
            .match_hidden(true)
            .options(WalkOptions::default().sort(true).files_only(true));
        let [first, second] = walker.roots.as_slice() else {
            panic!("two roots");
        };
        assert!(std::sync::Arc::ptr_eq(
            &first.includes[0],
            &second.includes[0]
        ));
        assert!(std::sync::Arc::ptr_eq(
            &first.excludes[0],
            &second.excludes[0]
        ));
        assert!(!std::sync::Arc::ptr_eq(
            &first.includes[1],
            &second.includes[1]
        ));
        assert!(second.includes[1].never_matches);
        assert!(std::sync::Arc::ptr_eq(
            &first.includes[2],
            &second.includes[2]
        ));

        // Recompiling every root for case folding keeps the sharing.
        let folded = walker
            .clone()
            .case_insensitive(true)
            .expect("folding compiles every pattern again");
        let [first, second] = folded.roots.as_slice() else {
            panic!("two roots");
        };
        for (one, two) in [
            (&first.includes[0], &second.includes[0]),
            (&first.includes[2], &second.includes[2]),
            (&first.excludes[0], &second.excludes[0]),
        ] {
            assert!(std::sync::Arc::ptr_eq(one, two));
        }
        assert!(!std::sync::Arc::ptr_eq(
            &first.includes[1],
            &second.includes[1]
        ));

        let result = walker.collect().expect("walk succeeds");
        let mut paths = result
            .entries()
            .iter()
            .map(|entry| entry.path().to_path_buf())
            .collect::<Vec<_>>();
        paths.sort();
        assert_eq!(
            paths,
            [
                one.join("src/.hidden.ts"),
                one.join("src/a.ts"),
                two.join("src/b.ts"),
            ]
        );
    }

    /// A pattern about a different tree selects nothing, and - the part worth
    /// pinning - prunes nothing either. An exclude that cannot reach this walk
    /// must not close a directory in it.
    #[test]
    fn an_absolute_pattern_outside_the_root_selects_and_prunes_nothing() {
        let fixture = Fixture::new();
        fixture.write("src/a.ts");
        fixture.write("keep/b.ts");

        let elsewhere = format!("{}-elsewhere/**", fixture.absolute(""));

        let included = Walker::new(&fixture.root)
            .include(&elsewhere)
            .expect("an unrelated tree is not an error")
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");
        assert!(
            relative_paths(included.entries(), &fixture.root).is_empty(),
            "an include about another tree selects nothing here"
        );

        let excluded = Walker::new(&fixture.root)
            .exclude(&elsewhere)
            .expect("an unrelated tree is not an error")
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(excluded.entries(), &fixture.root),
            vec![PathBuf::from("keep/b.ts"), PathBuf::from("src/a.ts")],
            "an exclude about another tree removes nothing here"
        );
    }

    /// The rewrite happens before compilation, so the traversal prefilters see
    /// an ordinary relative pattern and keep working. Without this an absolute
    /// include would open every directory in the tree.
    #[test]
    fn the_planner_prefilters_still_apply_to_a_rewritten_pattern() {
        let fixture = Fixture::new();
        let walker = Walker::new(&fixture.root)
            .include(fixture.absolute("/src/**/*.ts"))
            .expect("valid include");
        let pattern = &walker.roots[0].includes[0];

        assert_eq!(
            pattern.literal_roots,
            Some(vec![b"src".to_vec()]),
            "the root prefilter survives the rewrite"
        );
        assert_eq!(
            pattern.extensions,
            Some(vec![b"ts".to_vec()]),
            "the extension prefilter survives the rewrite"
        );
        assert!(pattern.could_match_descendant(b"src"));
        assert!(!pattern.could_match_descendant(b"node_modules"));
        assert!(pattern.matches_extension(b"src/app.ts"));
        assert!(!pattern.matches_extension(b"src/app.js"));

        // A pattern about another tree proves the strongest prefilter of all:
        // nothing under this root is worth opening for it.
        let outside = Walker::new(&fixture.root)
            .include(format!("{}-elsewhere/**/*.ts", fixture.absolute("")))
            .expect("an unrelated tree is not an error");
        assert!(!outside.roots[0].includes[0].could_match_descendant(b"src"));
        assert!(
            !outside.roots[0].includes[0].covers_subtree(b"src", WildcardMode::ComponentScoped)
        );
    }

    /// A repeated separator below the root is an empty component, not a
    /// spelling of the root, and the rejection has to say so whether the
    /// pattern is relative or absolute (#331). At the junction of root and
    /// pattern the doubled separator is still ignored.
    #[test]
    fn a_repeated_separator_below_the_root_is_reported_as_an_empty_component() {
        let fixture = Fixture::new();
        fixture.write("src/a.ts");

        for pattern in ["src//*.ts", &fixture.absolute("/src//*.ts")] {
            for add in [Walker::include, Walker::exclude] {
                let error = add(Walker::new(&fixture.root), pattern)
                    .expect_err("an empty component below the root is rejected");
                assert!(
                    error
                        .message()
                        .starts_with("a walker-relative pattern with an empty path component"),
                    "{pattern}: {error}"
                );
            }
        }

        let joined = Walker::new(&fixture.root)
            .include(fixture.absolute("//src/*.ts"))
            .expect("a doubled separator at the root junction is ignored")
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(joined.entries(), &fixture.root),
            vec![PathBuf::from("src/a.ts")]
        );
    }

    /// The shapes the rewrite refuses to guess at, reported instead of quietly
    /// selecting the wrong entries.
    #[test]
    fn an_unprovable_absolute_pattern_is_rejected() {
        let fixture = Fixture::new();
        let parent = fixture
            .root
            .parent()
            .expect("the fixture root has a parent")
            .to_path_buf();
        let parent = String::from_utf8(glob_path_bytes(&parent).into_owned())
            .expect("the temporary directory is UTF-8 on a test host");

        // A wildcard standing where the root's own components are.
        let above = Walker::new(&fixture.root)
            .include(format!("{parent}/*/x.ts"))
            .expect_err("a wildcard above the root is rejected");
        assert!(
            above
                .message()
                .starts_with("a wildcard at or above the walk root"),
        );

        // `..`, which is not resolved here.
        let dot_dot = Walker::new(&fixture.root)
            .include(fixture.absolute("/../x.ts"))
            .expect_err("`..` is rejected");
        assert!(dot_dot.message().starts_with("`..`"));

        // The root itself, which the walk never emits.
        let root_itself = Walker::new(&fixture.root)
            .exclude(fixture.absolute(""))
            .expect_err("naming the root is rejected");
        assert!(
            root_itself
                .message()
                .starts_with("an absolute pattern that names the walk root itself")
        );

        // An absolute pattern cannot be placed against a relative root without
        // reading the process's working directory.
        let relative_root = Walker::new("relative/dir")
            .include(fixture.absolute("/x.ts"))
            .expect_err("a relative root is rejected");
        assert_eq!(
            relative_root.message(),
            "an absolute pattern needs an absolute walk root"
        );
    }

    /// Subtree pruning must decide what the per-entry exclude would have
    /// decided, under either mode.
    ///
    /// What a multi-root walk observed, in the form the acceptance criterion
    /// compares: every entry with the root it was found under and its depth
    /// below that root, plus the recoverable errors. Sorted, so it is a
    /// multiset and a duplicate stays a duplicate.
    #[derive(Debug, PartialEq, Eq)]
    struct RootedOutcome {
        entries: Vec<(PathBuf, PathBuf, usize)>,
        errors: Vec<(&'static str, PathBuf)>,
    }

    impl RootedOutcome {
        fn of(result: &super::WalkResult) -> Self {
            let mut entries = result
                .entries()
                .iter()
                .map(|entry| {
                    (
                        entry.root().to_path_buf(),
                        entry.path().to_path_buf(),
                        entry.depth(),
                    )
                })
                .collect::<Vec<_>>();
            let mut errors = result
                .errors()
                .iter()
                .map(|error| (error.operation().as_str(), error.path().to_path_buf()))
                .collect::<Vec<_>>();
            entries.sort_unstable();
            errors.sort_unstable();
            Self { entries, errors }
        }

        /// The concatenation two single-root walks would have produced.
        fn concatenated(parts: impl IntoIterator<Item = Self>) -> Self {
            let mut joined = Self {
                entries: Vec::new(),
                errors: Vec::new(),
            };
            for part in parts {
                joined.entries.extend(part.entries);
                joined.errors.extend(part.errors);
            }
            joined.entries.sort_unstable();
            joined.errors.sort_unstable();
            joined
        }
    }

    /// The frontends a multi-root walk has to agree across.
    #[derive(Debug, Clone, Copy)]
    enum Frontend {
        Collect,
        Visit,
        Stream,
    }

    /// Runs one frontend over `roots` and reports what it saw.
    fn multi_root_outcome(
        roots: &[PathBuf],
        include: Option<&str>,
        threads: usize,
        frontend: Frontend,
    ) -> RootedOutcome {
        multi_root_outcome_with_following(roots, include, threads, frontend, false)
    }

    /// The same acceptance harness under either symlink policy. Keeping the
    /// policy explicit lets the multi-root contract pin the cycle guard too:
    /// following links must change what one root sees, never whether another
    /// root gets to see its own traversal.
    fn multi_root_outcome_with_following(
        roots: &[PathBuf],
        include: Option<&str>,
        threads: usize,
        frontend: Frontend,
        follow_symlinks: bool,
    ) -> RootedOutcome {
        let (first, rest) = roots.split_first().expect("at least one root");
        let mut walker = Walker::new(first).threads(threads).options(
            WalkOptions::default()
                .files_only(true)
                .follow_symlinks(follow_symlinks),
        );
        for root in rest {
            walker = walker.add_root(root).expect("the root takes the patterns");
        }
        if let Some(pattern) = include {
            walker = walker.include(pattern).expect("valid include");
        }
        match frontend {
            Frontend::Collect => {
                RootedOutcome::of(&walker.collect().expect("collect walks under Collect"))
            }
            Frontend::Visit => RootedOutcome::of(
                &walker
                    .visit(|_| Verdict::Keep)
                    .expect("visit walks under Collect"),
            ),
            Frontend::Stream => {
                // The stream reports errors as items rather than in a result,
                // so it is reassembled into the same shape.
                let mut entries = Vec::new();
                let mut errors = Vec::new();
                for item in walker.stream() {
                    match item {
                        Ok(entry) => entries.push(entry),
                        Err(error) => errors.push(error),
                    }
                }
                RootedOutcome::of(&super::WalkResult {
                    entries,
                    errors,
                    cancelled: false,
                })
            }
        }
    }

    /// The acceptance criterion for multi-root walks: walking several roots at
    /// once observes exactly what walking each of them separately observes,
    /// counted as a multiset, on every frontend and at every thread count.
    ///
    /// Entries carry the root they were found under and their depth below it,
    /// so this pins more than the path set: an entry from a multi-root walk has
    /// to say the same things about itself as its single-root counterpart.
    #[test]
    fn a_multi_root_walk_is_the_concatenation_of_the_single_root_walks() {
        let fixture = Fixture::new();
        fixture.write("alpha/src/one.rs");
        fixture.write("alpha/src/deep/two.rs");
        fixture.write("alpha/notes.txt");
        fixture.write("beta/src/three.rs");
        fixture.write("beta/four.txt");
        fixture.write("gamma/src/five.rs");

        let roots = [
            fixture.root.join("alpha"),
            fixture.root.join("beta"),
            fixture.root.join("gamma"),
            // A root that does not exist, so the invariant covers errors too.
            fixture.root.join("missing"),
        ];

        for include in [None, Some("src/**/*.rs"), Some("**/*.rs")] {
            for threads in [1, 4] {
                for frontend in [Frontend::Collect, Frontend::Visit, Frontend::Stream] {
                    let together = multi_root_outcome(&roots, include, threads, frontend);
                    let separately = RootedOutcome::concatenated(roots.iter().map(|root| {
                        multi_root_outcome(std::slice::from_ref(root), include, threads, frontend)
                    }));
                    assert_eq!(
                        together, separately,
                        "{frontend:?} on {threads} threads with include {include:?}"
                    );
                }
            }
        }

        // Not vacuous: the walk really did see all three trees and the failure.
        let all = multi_root_outcome(&roots, None, 4, Frontend::Collect);
        assert_eq!(all.entries.len(), 6);
        assert_eq!(all.errors.len(), 1);
        assert_eq!(all.errors[0].0, "read_dir");
    }

    /// Roots that contain one another deliver their overlap once per root.
    ///
    /// This is the concatenation rule taken seriously rather than an oversight:
    /// suppressing the second copy would need every directory's identity - a
    /// `stat` per directory that only the symlink-following mode pays today -
    /// and would make adding a root able to remove entries.
    #[test]
    fn overlapping_roots_deliver_their_overlap_once_per_root() {
        let fixture = Fixture::new();
        fixture.write("outer/inner/shared.rs");
        fixture.write("outer/own.rs");

        let outer = fixture.root.join("outer");
        let inner = outer.join("inner");
        let result = Walker::new(&outer)
            .add_root(&inner)
            .expect("nested roots are allowed")
            .threads(1)
            .options(WalkOptions::default().sort(true).files_only(true))
            .collect()
            .expect("walk succeeds");

        let shared = inner.join("shared.rs");
        let copies = result
            .entries()
            .iter()
            .filter(|entry| entry.path() == shared)
            .collect::<Vec<_>>();
        assert_eq!(copies.len(), 2, "the overlap is delivered once per root");
        // The two copies differ in exactly what the root makes different.
        let mut seen = copies
            .iter()
            .map(|entry| (entry.root().to_path_buf(), entry.depth()))
            .collect::<Vec<_>>();
        seen.sort_unstable();
        assert_eq!(
            seen,
            vec![(outer.clone(), 2), (inner.clone(), 1)],
            "each copy is one level below the root it came from"
        );
    }

    #[cfg(unix)]
    #[test]
    fn following_links_keeps_overlapping_and_duplicate_roots_independent() {
        use std::os::unix::fs::symlink;

        // `back` makes a genuine cycle for every root traversal. The nested
        // and duplicate roots must nevertheless reproduce their corresponding
        // single-root walks exactly, including the root and depth carried by
        // every overlapping path.
        let fixture = Fixture::new();
        fixture.write("outer/own.txt");
        fixture.write("outer/inner/shared.txt");
        fixture.write("outer/inner/deep/leaf.txt");
        symlink("..", fixture.root.join("outer/inner/back")).expect("create cycle");

        let outer = fixture.root.join("outer");
        let inner = outer.join("inner");
        let alias = fixture.root.join("outer-alias");
        symlink("outer", &alias).expect("create root alias");
        let overlapping = [outer.clone(), inner.clone()];
        let duplicate = [outer.clone(), outer.clone()];
        let aliases = [outer.clone(), alias];
        for roots in [&overlapping[..], &duplicate[..], &aliases[..]] {
            for (frontend, threads) in [
                (Frontend::Collect, 1),
                (Frontend::Collect, 4),
                (Frontend::Visit, 1),
                (Frontend::Visit, 4),
                (Frontend::Stream, 1),
            ] {
                let together =
                    multi_root_outcome_with_following(roots, None, threads, frontend, true);
                let separately = RootedOutcome::concatenated(roots.iter().map(|root| {
                    multi_root_outcome_with_following(
                        std::slice::from_ref(root),
                        None,
                        threads,
                        frontend,
                        true,
                    )
                }));
                assert_eq!(
                    together, separately,
                    "{frontend:?} with {threads} thread(s) and roots {roots:?}"
                );
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn parallel_following_links_keeps_root_attribution_stable_under_stress() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        let outer = fixture.root.join("outer");
        let inner = outer.join("inner");
        for branch in 0..32 {
            for leaf in 0..8 {
                fixture.write(format!("outer/inner/branch-{branch}/leaf-{leaf}.txt"));
            }
        }
        symlink("..", inner.join("back")).expect("create cycle");
        let roots = [outer, inner];
        let expected = RootedOutcome::concatenated(roots.iter().map(|root| {
            multi_root_outcome_with_following(
                std::slice::from_ref(root),
                None,
                1,
                Frontend::Collect,
                true,
            )
        }));

        // The workers can race over the two roots' overlapping subtrees on
        // every run. A shared guard used to make which root won observable in
        // both `root()` and `depth()`; repeat far beyond one schedule.
        for run in 0..24 {
            assert_eq!(
                multi_root_outcome_with_following(&roots, None, 4, Frontend::Collect, true),
                expected,
                "parallel run {run} changed overlap attribution"
            );
        }
    }

    /// Patterns are root-relative and apply under every root; an absolute one
    /// is rewritten per root, so it selects only under the root it names.
    #[test]
    fn patterns_are_read_once_per_root() {
        let fixture = Fixture::new();
        fixture.write("alpha/src/one.rs");
        fixture.write("alpha/other/two.rs");
        fixture.write("beta/src/three.rs");
        fixture.write("beta/other/four.rs");
        let alpha = fixture.root.join("alpha");
        let beta = fixture.root.join("beta");

        let walk = |pattern: String| -> Vec<PathBuf> {
            let result = Walker::new(&alpha)
                .add_root(&beta)
                .expect("the root takes the patterns")
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            result
                .entries()
                .iter()
                .map(|entry| entry.path().to_path_buf())
                .collect()
        };

        // A relative pattern selects that subtree of every root.
        assert_eq!(
            walk("src/*.rs".to_owned()),
            vec![alpha.join("src/one.rs"), beta.join("src/three.rs")],
        );

        // An absolute pattern names one tree, and #85's out-of-root reading is
        // what makes it select nothing under the other.
        let alpha_glob = String::from_utf8(glob_path_bytes(&alpha).into_owned())
            .expect("the temporary directory is UTF-8 on a test host");
        assert_eq!(
            walk(format!("{alpha_glob}/src/*.rs")),
            vec![alpha.join("src/one.rs")],
        );
    }

    /// Builder order does not matter, including for the rejection an absolute
    /// pattern can produce: the pattern meets every root either way.
    #[test]
    fn a_root_and_a_pattern_meet_whichever_order_they_arrive_in() {
        let fixture = Fixture::new();
        fixture.write("alpha/src/one.rs");
        fixture.write("beta/src/two.rs");
        let alpha = fixture.root.join("alpha");
        let beta = fixture.root.join("beta");

        let entries = |walker: Walker| -> Vec<PathBuf> {
            walker
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds")
                .entries()
                .iter()
                .map(|entry| entry.path().to_path_buf())
                .collect()
        };

        let root_first = entries(
            Walker::new(&alpha)
                .add_root(&beta)
                .expect("root")
                .include("src/*.rs")
                .expect("include"),
        );
        let pattern_first = entries(
            Walker::new(&alpha)
                .include("src/*.rs")
                .expect("include")
                .add_root(&beta)
                .expect("root"),
        );
        assert_eq!(root_first, pattern_first);
        assert_eq!(root_first.len(), 2);

        // A pattern no root can be given is refused from whichever side it is
        // added, rather than only when the root happens to come first.
        let unprovable = fixture.absolute("/../x.rs");
        assert!(
            Walker::new(&alpha)
                .add_root(&beta)
                .expect("root")
                .include(&unprovable)
                .is_err()
        );
        assert!(
            Walker::new(&alpha)
                .include(&unprovable)
                .expect_err("`..` is refused for the first root already")
                .message()
                .starts_with("`..`")
        );
    }

    /// A root that cannot be read is that root's error, and the walk goes on to
    /// the others under `Collect`.
    #[test]
    fn an_unreadable_root_does_not_stop_the_other_roots() {
        let fixture = Fixture::new();
        fixture.write("alpha/one.rs");
        fixture.write("gamma/two.rs");
        let missing = fixture.root.join("beta");

        for threads in [1, 4] {
            let result = Walker::new(fixture.root.join("alpha"))
                .add_root(&missing)
                .expect("root")
                .add_root(fixture.root.join("gamma"))
                .expect("root")
                .threads(threads)
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("Collect keeps walking");
            assert_eq!(
                relative_paths(result.entries(), &fixture.root),
                vec![PathBuf::from("alpha/one.rs"), PathBuf::from("gamma/two.rs")],
                "the readable roots are walked on {threads} threads"
            );
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].operation().as_str(), "read_dir");
            assert_eq!(result.errors()[0].path(), missing);
        }
    }

    #[test]
    fn skip_reports_a_failed_root_while_walking_the_other_roots() {
        let fixture = Fixture::new();
        fixture.write("alpha/one.rs");
        fixture.write("gamma/two.rs");
        let missing = fixture.root.join("beta");
        let build = || {
            Walker::new(fixture.root.join("alpha"))
                .add_root(&missing)
                .expect("root")
                .add_root(fixture.root.join("gamma"))
                .expect("root")
                .error_policy(ErrorPolicy::Skip)
                .options(WalkOptions::default().sort(true).files_only(true))
        };

        for threads in [1, 4] {
            let result = build()
                .threads(threads)
                .collect()
                .expect("Skip preserves the other roots");
            assert_eq!(
                relative_paths(result.entries(), &fixture.root),
                vec![PathBuf::from("alpha/one.rs"), PathBuf::from("gamma/two.rs")]
            );
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].path(), missing);
        }

        let mut stream = build().stream();
        let mut entries = Vec::new();
        let mut errors = Vec::new();
        for item in &mut stream {
            match item {
                Ok(entry) => entries.push(entry),
                Err(error) => errors.push(error),
            }
        }
        entries.sort_by(|left, right| left.path().cmp(right.path()));
        assert_eq!(
            relative_paths(&entries, &fixture.root),
            vec![PathBuf::from("alpha/one.rs"), PathBuf::from("gamma/two.rs")]
        );
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].path(), missing);
    }

    /// `*.tmp/**` used to close `a/b.tmp` in both modes, because the subtree
    /// root was always read as separator-crossing. In the default mode the
    /// exclude does not reach that directory at all - `*.tmp` cannot match the
    /// component `a` - so its contents went missing from the walk without any
    /// pattern saying they should.
    /// A bare drive such as `C:` is the current directory on that drive, so
    /// its entries are spelled `C:x`, not `C:\x` below the drive's root
    /// (#436). Walked that way it must list, descend into, ignore, and select
    /// exactly what the same directory spelled `C:.` or absolutely does.
    #[cfg(windows)]
    #[test]
    fn a_bare_drive_root_walks_the_current_directory_on_that_drive() {
        let current = std::env::current_dir().expect("current directory");
        let drive = match current.components().next() {
            Some(std::path::Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::Disk(_)) =>
            {
                PathBuf::from(prefix.as_os_str())
            }
            _ => return,
        };
        let mut dot = drive.clone().into_os_string();
        dot.push(".");
        let walk = |root: &Path, include: Option<&str>| {
            let mut walker = Walker::new(root).respect_git_ignore(true);
            if let Some(include) = include {
                walker = walker.include(include).expect("valid include");
            }
            let result = walker
                .options(WalkOptions::default().sort(true).max_depth(2))
                .collect()
                .expect("walk succeeds");
            assert!(
                result.errors().is_empty(),
                "root {root:?}: {:?}",
                result.errors()
            );
            result
                .entries()
                .iter()
                .map(|entry| {
                    assert_eq!(entry.root().join(entry.relative_path()), entry.path());
                    entry.relative_path().to_path_buf()
                })
                .collect::<Vec<_>>()
        };
        for include in [None, Some("*"), Some("*/*")] {
            let expected = walk(&current, include);
            assert!(!expected.is_empty(), "the current directory has entries");
            assert_eq!(
                walk(&drive, include),
                expected,
                "{drive:?}, include {include:?}"
            );
            assert_eq!(
                walk(Path::new(&dot), include),
                expected,
                "{dot:?}, include {include:?}"
            );
        }
        let first = Walker::new(&drive)
            .options(WalkOptions::default().sort(true).max_depth(1))
            .collect()
            .expect("walk succeeds");
        let entry = &first.entries()[0];
        let mut spelled = drive.into_os_string();
        spelled.push(entry.relative_path());
        assert_eq!(entry.path().as_os_str(), spelled);
    }

    /// The trap from #94, on the one host that can observe it.
    ///
    /// A pattern built by joining `PathBuf`s carries `\` separators, which this
    /// dialect reads as escapes. Every one of these used to compile without
    /// complaint and select nothing; each is now refused with a message that
    /// names the cause.
    #[cfg(windows)]
    #[test]
    fn a_windows_path_handed_over_as_a_pattern_is_refused() {
        let fixture = Fixture::new();
        fixture.write("src/main.ts");
        fixture.write("src/deep/other.ts");
        let root = fixture.root.display().to_string();

        for pattern in [
            format!(r"{root}\src\**\*.ts"),
            format!(r"{root}\src\*.ts"),
            r"src\*.ts".to_owned(),
            r"src\**\*.ts".to_owned(),
        ] {
            let refused = Walker::new(&fixture.root)
                .include(&pattern)
                .expect_err("a path spelled as a pattern is refused");
            assert!(
                refused
                    .message()
                    .starts_with("this looks like a Windows path"),
                "{pattern:?} reported {refused}"
            );
            // Excludes are read by the same rules, so they are refused too -
            // an exclude that silently matches nothing is just as invisible.
            assert!(Walker::new(&fixture.root).exclude(&pattern).is_err());
        }

        // The spelling the dialect wants keeps working, absolute or relative.
        for pattern in [
            "src/**/*.ts",
            &format!("{}/src/**/*.ts", root.replace('\\', "/")),
        ] {
            let result = Walker::new(&fixture.root)
                .include(pattern)
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            assert_eq!(result.entries().len(), 2, "{pattern} selects both files");
        }

        // An escaped forbidden byte inside a group is one member among
        // several, so the pattern still selects - and must still be accepted.
        // The review of #94 found the first version refusing exactly these.
        for pattern in [
            r"src/[m\*]ain.ts",
            r"src/{main,\*}.ts",
            r"src/@(main|\*).ts",
        ] {
            let result = Walker::new(&fixture.root)
                .include(pattern)
                .unwrap_or_else(|error| panic!("{pattern} can match, got {error}"))
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                relative_paths(result.entries(), &fixture.root),
                vec![PathBuf::from("src/main.ts")],
                "{pattern} selects through its group"
            );
        }
    }

    /// `*.tmp/**` used to close `a/b.tmp` in both modes, because the subtree
    /// root was always read as separator-crossing. In the default mode the
    /// exclude does not reach that directory at all - `*.tmp` cannot match the
    /// component `a` - so its contents went missing from the walk without any
    /// pattern saying they should.
    #[test]
    fn subtree_pruning_agrees_with_the_exclude_it_came_from() {
        let fixture = Fixture::new();
        fixture.write("a/b.tmp/keep.rs");
        fixture.write("b.tmp/gone.rs");
        fixture.write("a/plain/keep.rs");

        let walk = |mode: WildcardMode| -> Vec<PathBuf> {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(mode)
                .exclude("*.tmp/**")
                .expect("valid exclude")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            relative_paths(result.entries(), &fixture.root)
        };

        assert_eq!(
            walk(WildcardMode::ComponentScoped),
            vec![
                PathBuf::from("a/b.tmp/keep.rs"),
                PathBuf::from("a/plain/keep.rs"),
            ],
            "a nested `.tmp` directory is out of a component-scoped exclude's reach"
        );
        assert_eq!(
            walk(WildcardMode::SeparatorCrossing),
            vec![PathBuf::from("a/plain/keep.rs")],
            "a crossing exclude reaches the nested one, and pruning may follow it"
        );
    }

    #[test]
    fn excludes_keep_descending_for_an_explicitly_included_descendant() {
        let fixture = Fixture::new();
        fixture.write("a/keep.txt");
        fixture.write("a/drop.txt");
        let result = Walker::new(&fixture.root)
            .include("a/keep.txt")
            .expect("valid include")
            .exclude("a")
            .expect("valid exclude")
            .options(WalkOptions::default().files_only(true).sort(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(result.entries(), &fixture.root),
            [PathBuf::from("a/keep.txt")]
        );
    }

    /// A covering exclude rejects every descendant, hidden ones included
    /// (#424), so no include can turn a rejected build tree back into
    /// traversal work - not even one that names a hidden descendant.
    #[test]
    fn covering_excludes_prune_whatever_the_includes_name() {
        struct PruningBackend {
            root: PathBuf,
            reads: Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for PruningBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root");
                self.reads
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(relative.to_path_buf());
                if relative.as_os_str().is_empty() {
                    listing.push("target".as_ref(), true, false);
                    listing.push("src".as_ref(), true, false);
                } else if relative == Path::new("target") {
                    listing.push("visible.rs".as_ref(), false, false);
                    listing.push(".hidden".as_ref(), true, false);
                } else if relative == Path::new("target/.hidden") || relative == Path::new("src") {
                    listing.push("keep.rs".as_ref(), false, false);
                }
                Ok(())
            }
        }

        let walk = |include: &str, match_hidden: bool| {
            let fixture = Fixture::new();
            let backend = PruningBackend {
                root: fixture.root.clone(),
                reads: Mutex::new(Vec::new()),
            };
            let result = Walker::new(&fixture.root)
                .threads(1)
                .match_hidden(match_hidden)
                .include(include)
                .expect("valid include")
                .exclude("**/target/**")
                .expect("valid exclude")
                .options(WalkOptions::default().files_only(true))
                .collect_with(&backend)
                .expect("mock walk succeeds");
            let paths = relative_paths(result.entries(), &fixture.root);
            let reads = backend
                .reads
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (paths, reads)
        };

        for (include, match_hidden) in [
            ("**/*.{rs,toml}", false),
            ("**/*.{rs,toml}", true),
            // The conventional `./` prefix is ignored, never a hidden `.`
            // component the walk would have to keep descending for (#395).
            ("./**/*.{rs,toml}", false),
            ("{./**/*.rs,**/*.toml}", false),
        ] {
            let (paths, reads) = walk(include, match_hidden);
            assert_eq!(paths, [PathBuf::from("src/keep.rs")]);
            assert_eq!(
                reads,
                [PathBuf::new(), PathBuf::from("src")],
                "{include} with match_hidden={match_hidden} must not open target"
            );
        }

        // An include that names the hidden descendant explicitly, directly or
        // through an extglob's zero-width branch, meets an exclude that covers
        // it: the exclude wins, so there is nothing to open `target` for.
        for (include, match_hidden) in [
            ("**/.hidden/keep.rs", false),
            ("**/.hidden/keep.rs", true),
            ("**/?(.visible).hidden/keep.rs", false),
            ("target/.hidden/keep.rs", false),
        ] {
            let (paths, reads) = walk(include, match_hidden);
            assert!(paths.is_empty(), "{include}: {paths:?}");
            assert!(
                !reads.iter().any(|read| read.starts_with("target")),
                "{include} with match_hidden={match_hidden} must not open target: {reads:?}"
            );
        }
    }

    /// Without an include, an exclude that rejects a directory below a hidden
    /// one closes it before it is opened, in each form that can reject a
    /// directory (#424).
    #[test]
    fn excludes_prune_directories_below_hidden_ones() {
        struct HiddenTreeBackend {
            root: PathBuf,
            reads: Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for HiddenTreeBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root");
                self.reads
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(relative.to_path_buf());
                if relative.as_os_str().is_empty() {
                    listing.push(".cache".as_ref(), true, false);
                } else if relative == Path::new(".cache") {
                    listing.push("node_modules".as_ref(), true, false);
                    listing.push(".pnpm".as_ref(), true, false);
                    listing.push("keep.ts".as_ref(), false, false);
                } else {
                    listing.push("must-not-be-read.ts".as_ref(), false, false);
                }
                Ok(())
            }
        }

        for (exclude, closed) in [
            ("**/node_modules/**", ".cache/node_modules"),
            ("**/node_modules", ".cache/node_modules"),
            ("**/node_modules/", ".cache/node_modules"),
            (".cache/*/", ".cache/.pnpm"),
            ("*/.*/**", ".cache/.pnpm"),
        ] {
            for match_hidden in [false, true] {
                let fixture = Fixture::new();
                let backend = HiddenTreeBackend {
                    root: fixture.root.clone(),
                    reads: Mutex::new(Vec::new()),
                };
                let result = Walker::new(&fixture.root)
                    .threads(1)
                    .match_hidden(match_hidden)
                    .exclude(exclude)
                    .expect("valid exclude")
                    .options(WalkOptions::default().files_only(true))
                    .collect_with(&backend)
                    .expect("mock walk succeeds");
                let paths = relative_paths(result.entries(), &fixture.root);
                assert!(
                    paths.contains(&PathBuf::from(".cache/keep.ts")),
                    "{exclude}: {paths:?}"
                );
                assert!(
                    !paths.iter().any(|path| path.starts_with(closed)),
                    "{exclude}: {paths:?}"
                );
                let reads = backend
                    .reads
                    .into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                assert!(
                    !reads.contains(&PathBuf::from(closed)),
                    "{exclude} with match_hidden={match_hidden} must close {closed}: {reads:?}"
                );
            }
        }
    }

    /// A covering exclude removes hidden descendants whatever the include
    /// that reaches them looks like (#424), so the subtree may be pruned.
    #[test]
    fn covering_excludes_prune_hidden_descendants_after_wildcards() {
        let fixture = Fixture::new();
        fixture.write("build/.env");
        fixture.write("x/foo/.hidden/keep.rs");

        for (label, mode, include, exclude) in [
            (
                "zero-width star",
                WildcardMode::ComponentScoped,
                "**/*.env",
                "build/**",
            ),
            (
                "separator-crossing star",
                WildcardMode::SeparatorCrossing,
                "x/f*.hidden/keep.rs",
                "x/**",
            ),
        ] {
            let build = || {
                Walker::new(&fixture.root)
                    .wildcard_mode(mode)
                    .include(include)
                    .expect("valid include")
                    .exclude(exclude)
                    .expect("valid exclude")
                    .options(WalkOptions::default().files_only(true).sort(true))
            };
            assert_frontends_agree(label, &fixture.root, build);
            assert_eq!(
                relative_paths(
                    build()
                        .threads(1)
                        .collect()
                        .expect("walk succeeds")
                        .entries(),
                    &fixture.root,
                ),
                Vec::<PathBuf>::new(),
                "{label}: the covering exclude may prune an unreachable hidden match"
            );
        }
    }

    /// An escaped separator is folded into a literal run, and the period
    /// behind it starts a component for the matcher. The include names that
    /// hidden component, but the covering exclude matches it too (#424), so
    /// every frontend drops it.
    #[test]
    fn covering_excludes_remove_hidden_descendants_behind_an_escaped_separator() {
        let fixture = Fixture::new();
        fixture.write("x/foo/.hidden/keep");
        fixture.write("x/foo/visible/keep");

        for include in [
            "x/f*\\/.hidden/keep",
            "x/*\\/.hidden/keep",
            "**/f*\\/.hidden/keep",
        ] {
            let build = || {
                Walker::new(&fixture.root)
                    .include(include)
                    .expect("valid include")
                    .exclude("x/**")
                    .expect("valid exclude")
                    .options(WalkOptions::default().files_only(true).sort(true))
            };
            assert_frontends_agree(include, &fixture.root, build);
            assert_eq!(
                relative_paths(
                    build()
                        .threads(1)
                        .collect()
                        .expect("walk succeeds")
                        .entries(),
                    &fixture.root,
                ),
                Vec::<PathBuf>::new(),
                "{include}: the covering exclude removes the hidden descendant"
            );
        }
    }

    /// With no includes, every exclude form that rejects a directory can
    /// prune it: a literal, a directory-only pattern, or an explicit subtree.
    #[test]
    fn excluded_directories_without_includes_are_never_opened() {
        struct ReadRecordingBackend {
            root: PathBuf,
            reads: Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for ReadRecordingBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk only reads descendants of its root");
                self.reads
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(relative.to_path_buf());
                if relative.as_os_str().is_empty() {
                    listing.push("target".as_ref(), true, false);
                } else if relative == Path::new("target") {
                    listing.push("must-not-be-read.txt".as_ref(), false, false);
                }
                Ok(())
            }
        }

        for exclude in ["target", "target/", "target/**"] {
            let fixture = Fixture::new();
            let backend = ReadRecordingBackend {
                root: fixture.root.clone(),
                reads: Mutex::new(Vec::new()),
            };
            let result = Walker::new(&fixture.root)
                .threads(1)
                .exclude(exclude)
                .expect("valid exclude")
                .collect_with(&backend)
                .expect("mock walk succeeds");

            assert!(result.entries().is_empty(), "{exclude}");
            assert_eq!(
                backend
                    .reads
                    .into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                [PathBuf::new()],
                "{exclude} must prune the directory before opening it"
            );
        }
    }

    /// A literal that shares a component with a wildcard proves nothing about a
    /// directory, so the planner may not prune on it.
    ///
    /// `src*` selects inside `srcfoo` as readily as inside `src`; the root
    /// prefilter used to cut at the last separator even when there was none,
    /// keeping the walk out of `srcfoo` entirely. The matcher was always right
    /// about this - corpus case `wildcard-mode-046-scoped` - only the traversal
    /// never asked it.
    #[test]
    fn a_partial_component_literal_does_not_prune_its_siblings() {
        let fixture = Fixture::new();
        fixture.write("src/x.ts");
        fixture.write("srcfoo/x.ts");
        fixture.write("other/x.ts");

        for mode in [
            WildcardMode::ComponentScoped,
            WildcardMode::SeparatorCrossing,
        ] {
            let result = Walker::new(&fixture.root)
                .wildcard_mode(mode)
                .include("src*/x.ts")
                .expect("valid include")
                .options(WalkOptions::default().sort(true).files_only(true))
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                relative_paths(result.entries(), &fixture.root),
                vec![PathBuf::from("src/x.ts"), PathBuf::from("srcfoo/x.ts")],
                "{mode:?}: a partial-component literal must not prune a sibling it matches"
            );
        }

        // What is still proven, and still pruned: a literal that ends at a
        // separator.
        assert_eq!(
            literal_pattern_root(b"src/*.ts"),
            Some(b"src".to_vec()),
            "a complete component is still a root"
        );
        assert_eq!(
            literal_pattern_root(b"src*/x.ts"),
            None,
            "a partial component is not"
        );
        assert_eq!(
            literal_pattern_root(b"docs/api*/x.ts"),
            Some(b"docs".to_vec()),
            "what precedes the last separator is still proven"
        );
    }

    #[test]
    fn prune_planner_only_accepts_explicit_whole_subtree_excludes() {
        let scoped = WildcardMode::ComponentScoped;
        let subtree = traversal_pattern(b"src/**");
        assert!(subtree.covers_subtree(b"src", scoped));
        assert!(!subtree.covers_subtree(b"src/nested", scoped));

        let suffix = traversal_pattern(b"*.tmp");
        assert!(!suffix.covers_subtree(b"cache", scoped));

        let nested = traversal_pattern(b"**/target/**");
        assert!(nested.covers_subtree(b"target", scoped));
        assert!(nested.covers_subtree(b"crates/ferralk/target", scoped));

        // The subtree root is read under the walk's own mode. A component-scoped
        // `*.tmp` cannot match the component `a`, so `a/b.tmp` must stay open;
        // a crossing one matches the whole path, so it may be closed.
        let wildcard_subtree = traversal_pattern(b"*.tmp/**");
        assert!(!wildcard_subtree.covers_subtree(b"a/b.tmp", scoped));
        assert!(wildcard_subtree.covers_subtree(b"b.tmp", scoped));
        assert!(wildcard_subtree.covers_subtree(b"a/b.tmp", WildcardMode::SeparatorCrossing));

        assert_eq!(
            literal_pattern_root(b"src/foo/*.rs"),
            Some(b"src/foo".to_vec())
        );
        assert_eq!(literal_pattern_root(b"src/foo*.rs"), Some(b"src".to_vec()));
        assert_eq!(literal_pattern_root(b"**/*.rs"), None);
        assert_eq!(
            literal_pattern_root(b"foo+bar/**/*.rs"),
            Some(b"foo+bar".to_vec())
        );
        assert_eq!(
            literal_pattern_root(b"foo@(bar/**/*.rs"),
            Some(b"foo@(bar".to_vec())
        );

        let rust_sources = traversal_pattern(b"src/**/*.rs");
        assert!(rust_sources.matches_extension(b"src/lib.rs"));
        assert!(!rust_sources.matches_extension(b"src/lib.txt"));
        assert_eq!(literal_extension(b"src/**/*.{rs,ts}"), None);
        assert_eq!(literal_extension(b"src/**/*.rs"), Some(b"rs".to_vec()));
    }

    #[test]
    fn a_visitor_skip_drops_the_entry_without_pruning_the_subtree() {
        // Skip is a result filter, not a traversal filter: excluding a
        // directory from the result must leave its children reachable.
        let fixture = Fixture::new();
        fixture.write("keep/inside.txt");

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .visit(|entry| {
                    if entry.path().file_name().is_some_and(|name| name == "keep") {
                        Verdict::Skip
                    } else {
                        Verdict::Keep
                    }
                })
                .expect("visited walk succeeds");
            let paths = relative_paths(result.entries(), &fixture.root);
            assert_eq!(
                paths,
                vec![PathBuf::from("keep/inside.txt")],
                "the skipped directory must still have been descended into"
            );
            assert!(!result.was_cancelled());
        }
    }

    #[test]
    fn a_visitor_stop_ends_the_walk_and_is_reported() {
        let fixture = Fixture::new();
        for index in 0..64 {
            fixture.write(format!("file-{index}.txt"));
        }

        for threads in [1, 4] {
            let seen = AtomicUsize::new(0);
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .visit(|_| {
                    if seen.fetch_add(1, Ordering::AcqRel) >= 8 {
                        Verdict::Stop
                    } else {
                        Verdict::Keep
                    }
                })
                .expect("visited walk succeeds");
            assert!(
                result.was_cancelled(),
                "a stop must be reported the way a cancellation is"
            );
            assert!(result.entries().len() <= 64);
        }
    }

    #[test]
    fn a_visitor_stop_leaves_a_caller_owned_cancellation_token_alone() {
        // The token belongs to the caller and may drive other work, so ending
        // one walk must not cancel it.
        let fixture = Fixture::new();
        fixture.write("only.txt");
        let cancellation = CancellationToken::default();

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .cancellation(cancellation.clone())
                .visit(|_| Verdict::Stop)
                .expect("visited walk succeeds");
            assert!(result.was_cancelled());
            assert!(
                !cancellation.is_cancelled(),
                "a stop must not cancel the caller's token"
            );
        }
    }

    #[test]
    fn a_visitor_panic_is_resumed_on_the_caller() {
        let fixture = Fixture::new();
        for branch in 0..12 {
            fixture.write(format!("branch-{branch}/file.txt"));
        }

        for threads in [1, 4] {
            let root = fixture.root.clone();
            let panicked = std::panic::catch_unwind(move || {
                let _ = Walker::new(&root)
                    .threads(threads)
                    .visit(|_| panic!("visitor panic"));
            });
            assert!(
                panicked.is_err(),
                "a panic inside the visitor must reach the caller on {threads} threads"
            );
        }
    }

    #[test]
    fn a_small_tree_stays_on_one_thread() {
        // The size floor: every parallel arm of the Palamedes trial lost to its
        // own serial form on a twelve-file tree.
        let fixture = Fixture::new();
        for index in 0..12 {
            fixture.write(format!("one/file-{index}.txt"));
        }
        fixture.write("two/only.txt");

        let threads = Mutex::new(HashSet::new());
        let result = Walker::new(&fixture.root)
            .threads(4)
            .visit(|_| {
                threads
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(std::thread::current().id());
                Verdict::Keep
            })
            .expect("visited walk succeeds");

        let observed = threads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        assert_eq!(
            observed, 1,
            "a tree below the size floor must not pay for helper threads"
        );
        // Two directories and the thirteen files under them.
        assert_eq!(result.entries().len(), 2 + 13);
    }

    #[test]
    fn the_three_frontends_agree_on_entries_and_errors() {
        let fixture = Fixture::new();
        fixture.write("src/lib.rs");
        fixture.write("src/nested/mod.rs");
        fixture.write("docs/guide.md");
        fixture.write("docs/notes/todo.md");
        fs::create_dir_all(fixture.root.join("empty")).expect("create empty fixture directory");

        assert_frontends_agree("plain tree", &fixture.root, || Walker::new(&fixture.root));
        assert_frontends_agree("with metadata", &fixture.root, || {
            Walker::new(&fixture.root).options(WalkOptions::default().metadata(true))
        });
        assert_frontends_agree("include filtered", &fixture.root, || {
            Walker::new(&fixture.root)
                .options(WalkOptions::default().metadata(true))
                .include("**/*.md")
                .expect("valid include")
        });
        assert_frontends_agree("directories only", &fixture.root, || {
            Walker::new(&fixture.root).options(
                WalkOptions::default()
                    .metadata(true)
                    .directories_only(true)
                    .max_depth(2),
            )
        });
    }

    #[cfg(unix)]
    #[test]
    fn the_three_frontends_agree_when_stat_fails() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("src/lib.rs");
        fixture.write("docs/guide.md");
        symlink("missing-target", fixture.root.join("src/dangling"))
            .expect("create dangling symlink");
        symlink("missing-target", fixture.root.join("docs/dangling"))
            .expect("create second dangling symlink");

        // Following the links stats them, and both stats fail: every frontend
        // has to report that the same way.
        assert_frontends_agree("dangling symlinks", &fixture.root, || {
            Walker::new(&fixture.root).options(
                WalkOptions::default()
                    .metadata(true)
                    .follow_symlinks(true)
                    .sort(true),
            )
        });
    }

    /// An entry whose `stat` would fail but that no filter emits must not be
    /// stat-ed at all, so the walk stays silent about it. The filters used here
    /// are the ones that only decide emission - `directories_only` and an
    /// include pattern without a literal extension - because those are exactly
    /// the ones the serial walk used to apply *after* its stat, which made it
    /// report an error the other two frontends never saw.
    #[cfg(unix)]
    #[test]
    fn a_filtered_entry_is_never_stat_ed() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = Fixture::new();
        fixture.write("keep/note.md");
        fixture.write("blocked/hidden.txt");
        let blocked = fixture.root.join("blocked");
        // Readable but not searchable: the directory still lists, stat-ing what
        // is inside it does not.
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o400))
            .expect("restrict fixture directory");

        // Running as root, or a filesystem that needs a stat to report the file
        // type, would not exercise this at all; leave it rather than fail.
        let listable = fs::read_dir(&blocked).is_ok_and(|entries| {
            entries
                .into_iter()
                .all(|entry| entry.is_ok_and(|entry| entry.file_type().is_ok()))
        });
        let stat_fails = fs::symlink_metadata(blocked.join("hidden.txt")).is_err();
        let outcomes = (listable && stat_fails).then(|| {
            let directories_only = || {
                Walker::new(&fixture.root)
                    .options(WalkOptions::default().metadata(true).directories_only(true))
            };
            let included = || {
                Walker::new(&fixture.root)
                    .options(WalkOptions::default().metadata(true))
                    .include("**/keep/**")
                    .expect("valid include")
            };
            assert_frontends_agree(
                "unreadable file, directories only",
                &fixture.root,
                directories_only,
            );
            assert_frontends_agree("unreadable file, not included", &fixture.root, included);
            (
                collect_outcome(directories_only().threads(1).collect(), &fixture.root),
                collect_outcome(included().threads(1).collect(), &fixture.root),
            )
        });
        // Restore before the fixture removes itself, and before any assertion
        // below can unwind past this point.
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))
            .expect("restore fixture directory");

        let Some((directories_only, included)) = outcomes else {
            return;
        };
        assert_eq!(
            directories_only,
            FrontendOutcome::Completed {
                entries: vec![PathBuf::from("blocked"), PathBuf::from("keep")],
                errors: Vec::new(),
            },
            "a file dropped by directories_only must not be stat-ed"
        );
        assert_eq!(
            included,
            FrontendOutcome::Completed {
                entries: vec![PathBuf::from("keep"), PathBuf::from("keep/note.md")],
                errors: Vec::new(),
            },
            "an entry dropped by the include patterns must not be stat-ed"
        );
    }

    #[test]
    fn a_mock_backend_drives_the_parallel_walker() {
        struct InjectingBackend {
            failing_stat: PathBuf,
            reads: std::sync::Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for InjectingBackend {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                self.reads
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(path.to_path_buf());
                super::StdBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn symlink_metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
                if path == self.failing_stat {
                    return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
                }
                fs::symlink_metadata(path)
            }
        }

        let fixture = Fixture::new();
        fixture.write("src/lib.rs");
        fixture.write("src/nested/mod.rs");
        fixture.write("docs/guide.md");
        let failing_stat = fixture.root.join("src/nested/mod.rs");
        let backend = InjectingBackend {
            failing_stat: failing_stat.clone(),
            reads: std::sync::Mutex::new(Vec::new()),
        };

        let result = Walker::new(&fixture.root)
            .threads(4)
            .options(WalkOptions::default().metadata(true).sort(true))
            .collect_with(&backend)
            .expect("collect policy retains the injected error");

        let reads = backend
            .reads
            .into_inner()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(
            reads.contains(&fixture.root.join("src")),
            "the parallel walker has to read through the injected backend"
        );
        assert_eq!(result.errors().len(), 1);
        assert_eq!(result.errors()[0].operation().as_str(), "symlink_metadata");
        assert_eq!(result.errors()[0].path(), failing_stat);
        assert!(
            !result
                .entries()
                .iter()
                .any(|entry| entry.path() == failing_stat)
        );

        // The same injected failure on an entry that is dropped before the
        // stat stays invisible. `directories_only` is the filter to use here:
        // it decides emission alone, so nothing rejects the file earlier.
        let backend = InjectingBackend {
            failing_stat: failing_stat.clone(),
            reads: std::sync::Mutex::new(Vec::new()),
        };
        let filtered = Walker::new(&fixture.root)
            .threads(4)
            .options(
                WalkOptions::default()
                    .metadata(true)
                    .directories_only(true)
                    .sort(true),
            )
            .collect_with(&backend)
            .expect("filtered walk succeeds");
        assert!(
            filtered.errors().is_empty(),
            "a filtered entry must not be stat-ed on the parallel path either"
        );
        assert_eq!(
            relative_paths(filtered.entries(), &fixture.root),
            vec![
                PathBuf::from("docs"),
                PathBuf::from("src"),
                PathBuf::from("src/nested")
            ]
        );
    }

    /// Native directory records on DT_UNKNOWN filesystems and portable
    /// `DirEntry::file_type` both use this channel. Keeping the test at the
    /// backend boundary pins the policy independently of the local filesystem
    /// (whose dirents normally already carry a type).
    #[test]
    fn deferred_entry_stat_failures_keep_siblings_and_report_permissions() {
        struct UnknownTypeBackend {
            root: PathBuf,
            failure: std::io::ErrorKind,
        }

        impl super::DirectoryBackend for UnknownTypeBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                if path == self.root {
                    listing.push("before".as_ref(), false, false);
                    super::defer_entry_stat_error(
                        listing,
                        self.root.join("unknown"),
                        std::io::Error::from(self.failure),
                    )?;
                    listing.push("after".as_ref(), false, false);
                }
                Ok(())
            }
        }

        let fixture = Fixture::new();
        let permission = UnknownTypeBackend {
            root: fixture.root.clone(),
            failure: std::io::ErrorKind::PermissionDenied,
        };
        let walker = Walker::new(&fixture.root)
            .threads(1)
            .error_policy(ErrorPolicy::Collect);
        let mut state = super::WalkState::new(&walker, &super::keep_every_entry);
        state
            .walk_root(
                &permission,
                directory_task(&walker, &permission, fixture.root.clone()),
            )
            .expect("collect keeps the usable listing");
        assert_eq!(
            relative_paths(&state.entries, &fixture.root),
            [PathBuf::from("before"), PathBuf::from("after")]
        );
        assert_eq!(state.errors.len(), 1);
        assert_eq!(state.errors[0].operation().as_str(), "read_dir");
        assert_eq!(state.errors[0].path(), fixture.root.join("unknown"));
        assert_eq!(
            state.errors[0].source.kind(),
            std::io::ErrorKind::PermissionDenied
        );

        let parallel = UnknownTypeBackend {
            root: fixture.root.clone(),
            failure: std::io::ErrorKind::PermissionDenied,
        };
        let result = Walker::new(&fixture.root)
            .threads(4)
            .error_policy(ErrorPolicy::Collect)
            .collect_with(&parallel)
            .expect("parallel collect keeps the usable listing");
        assert_eq!(
            relative_paths(result.entries(), &fixture.root),
            [PathBuf::from("before"), PathBuf::from("after")]
        );
        assert_eq!(result.errors().len(), 1);
        assert_eq!(result.errors()[0].path(), fixture.root.join("unknown"));

        for race in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::NotADirectory,
        ] {
            let backend = UnknownTypeBackend {
                root: fixture.root.clone(),
                failure: race,
            };
            let mut state = super::WalkState::new(&walker, &super::keep_every_entry);
            state
                .walk_root(
                    &backend,
                    directory_task(&walker, &backend, fixture.root.clone()),
                )
                .expect("a changed entry costs only that entry");
            assert_eq!(
                relative_paths(&state.entries, &fixture.root),
                [PathBuf::from("before"), PathBuf::from("after")]
            );
            assert!(state.errors.is_empty(), "{race:?} is a replacement race");
        }
    }

    #[test]
    fn stream_delivers_deferred_entry_errors_after_listing_siblings() {
        let fixture = Fixture::new();
        let mut stream = Walker::new(&fixture.root)
            .error_policy(ErrorPolicy::Collect)
            .stream();
        // Feed the stream the same completed listing native and portable
        // readers create. This isolates delivery order from a host filesystem
        // that usually supplies a file type without a fallible stat.
        assert!(stream.start(&super::SystemBackend));
        let SerialTask::Directory(mut task) = stream
            .pending
            .pop()
            .expect("the root is queued for reading")
        else {
            panic!("a started stream starts with its root directory task");
        };
        let ignores = std::mem::take(&mut task.ignores);
        let mut scratch = DirectoryScratch {
            path: fixture.root.clone(),
            ..DirectoryScratch::default()
        };
        scratch.listing.push("before".as_ref(), false, false);
        super::defer_entry_stat_error(
            &mut scratch.listing,
            fixture.root.join("unknown"),
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        )
        .expect("permission failure is deferred");
        scratch.listing.push("after".as_ref(), false, false);
        stream.pending.push(SerialTask::Resume(DirectoryFrame {
            task,
            ignores,
            scratch,
            next_entry: 0,
        }));

        let delivered = stream
            .map(|item| match item {
                Ok(entry) => Ok(entry
                    .path()
                    .strip_prefix(&fixture.root)
                    .expect("entry belongs to fixture")
                    .to_path_buf()),
                Err(error) => Err((
                    error.operation().as_str(),
                    error.path().to_path_buf(),
                    error.source.kind(),
                )),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            delivered,
            vec![
                Ok(PathBuf::from("before")),
                Ok(PathBuf::from("after")),
                Err((
                    "read_dir",
                    fixture.root.join("unknown"),
                    std::io::ErrorKind::PermissionDenied,
                )),
            ],
            "the stream must not let one deferred entry failure hide its siblings"
        );
    }

    #[test]
    fn literal_include_roots_prune_unrelated_sibling_directories() {
        /// One directory of the mock tree: entry names and whether each is a
        /// directory.
        type MockDirectory = Vec<(&'static str, bool)>;

        struct RecordingBackend {
            entries: HashMap<PathBuf, MockDirectory>,
            reads: RefCell<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for RecordingBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                self.reads.borrow_mut().push(path.to_path_buf());
                listing.clear();
                for &(name, is_dir) in self.entries.get(path).into_iter().flatten() {
                    listing.push(name.as_ref(), is_dir, false);
                }
                Ok(())
            }
        }

        let root = PathBuf::from("/fixture");
        let source = root.join("src");
        let mut entries = HashMap::new();
        entries.insert(root.clone(), vec![("src", true), ("docs", true)]);
        entries.insert(source.clone(), vec![("main.rs", false)]);
        let backend = RecordingBackend {
            entries,
            reads: RefCell::new(Vec::new()),
        };
        let walker = Walker::new(&root)
            .include("src/**/*.rs")
            .expect("valid include");
        let mut state = super::WalkState::new(&walker, &super::keep_every_entry);

        state
            .walk_root(&backend, directory_task(&walker, &backend, root.clone()))
            .expect("backend walk succeeds");

        assert_eq!(backend.reads.into_inner(), vec![root, source]);
        assert_eq!(state.entries.len(), 1);
        assert_eq!(state.entries[0].path(), Path::new("/fixture/src/main.rs"));
    }

    #[test]
    fn metadata_error_is_retained_when_a_dirent_disappears_before_stat() {
        struct DisappearingFileBackend {
            root: PathBuf,
            disappeared: PathBuf,
        }

        impl super::DirectoryBackend for DisappearingFileBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                if path == self.root {
                    let name = self
                        .disappeared
                        .file_name()
                        .expect("the disappearing entry has a name");
                    listing.push(name, false, false);
                }
                Ok(())
            }
        }

        let fixture = Fixture::new();
        let disappeared = fixture.root.join("gone.rs");
        let walker = Walker::new(&fixture.root)
            .threads(1)
            .options(WalkOptions::default().metadata(true));
        let backend = DisappearingFileBackend {
            root: fixture.root.clone(),
            disappeared: disappeared.clone(),
        };
        let mut state = super::WalkState::new(&walker, &super::keep_every_entry);

        state
            .walk_root(
                &backend,
                directory_task(&walker, &backend, fixture.root.clone()),
            )
            .expect("collect policy retains the metadata error");

        assert!(state.entries.is_empty());
        assert_eq!(state.errors.len(), 1);
        assert_eq!(state.errors[0].operation().as_str(), "symlink_metadata");
        assert_eq!(state.errors[0].path(), disappeared);
    }

    /// Resolving a symlink's kind treats a missing target as an answer, but a
    /// `metadata` failure for any other reason leaves the kind genuinely
    /// unknown - and that goes to the error policy rather than being swallowed.
    ///
    /// A mock backend, because a stat that fails with anything other than
    /// `NotFound` is not something a portable fixture can arrange.
    #[test]
    fn an_unreadable_symlink_target_is_reported_rather_than_silently_dropped() {
        struct UnreadableLinkBackend {
            root: PathBuf,
            kind: std::io::ErrorKind,
        }

        impl super::DirectoryBackend for UnreadableLinkBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                if path == self.root {
                    listing.push("link".as_ref(), false, true);
                }
                Ok(())
            }

            fn metadata(&self, _path: &Path) -> std::io::Result<fs::Metadata> {
                Err(std::io::Error::from(self.kind))
            }
        }

        let fixture = Fixture::new();
        let walker = Walker::new(&fixture.root).threads(1).options(
            WalkOptions::default()
                .files_only(true)
                .resolve_symlink_kind(true),
        );

        // A target that is not there — whether missing or traversing a
        // non-directory — answers the question: dropped, no error.
        for kind in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::NotADirectory,
        ] {
            let backend = UnreadableLinkBackend {
                root: fixture.root.clone(),
                kind,
            };
            let mut state = super::WalkState::new(&walker, &super::keep_every_entry);
            state
                .walk_root(
                    &backend,
                    directory_task(&walker, &backend, fixture.root.clone()),
                )
                .expect("a broken link does not end the walk");
            assert!(
                state.entries.is_empty(),
                "a broken link ({kind:?}) is not a file"
            );
            assert!(
                state.errors.is_empty(),
                "a broken link ({kind:?}) is not an error"
            );
        }

        // A target we were not allowed to look at does not: dropped and
        // reported, so the walk cannot silently lose an entry it could not
        // classify.
        let backend = UnreadableLinkBackend {
            root: fixture.root.clone(),
            kind: std::io::ErrorKind::PermissionDenied,
        };
        let mut state = super::WalkState::new(&walker, &super::keep_every_entry);
        state
            .walk_root(
                &backend,
                directory_task(&walker, &backend, fixture.root.clone()),
            )
            .expect("the collect policy retains the metadata error");
        assert!(state.entries.is_empty());
        assert_eq!(state.errors.len(), 1);
        assert_eq!(state.errors[0].operation().as_str(), "metadata");
        assert_eq!(state.errors[0].path(), fixture.root.join("link"));
    }

    /// The stat is not paid for entries that cannot need it: an ordinary file,
    /// and a symlink in a walk that has no kind filter to answer.
    #[test]
    fn resolving_stats_only_symlinks_that_a_kind_filter_asks_about() {
        struct CountingLinkBackend {
            root: PathBuf,
            stats: std::cell::Cell<usize>,
        }

        impl super::DirectoryBackend for CountingLinkBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                if path == self.root {
                    listing.push("plain.txt".as_ref(), false, false);
                    listing.push("link".as_ref(), false, true);
                }
                Ok(())
            }

            fn metadata(&self, _path: &Path) -> std::io::Result<fs::Metadata> {
                self.stats.set(self.stats.get() + 1);
                fs::metadata(&self.root)
            }
        }

        let count = |options: WalkOptions| {
            let fixture = Fixture::new();
            let walker = Walker::new(&fixture.root).threads(1).options(options);
            let backend = CountingLinkBackend {
                root: fixture.root.clone(),
                stats: std::cell::Cell::new(0),
            };
            let mut state = super::WalkState::new(&walker, &super::keep_every_entry);
            state
                .walk_root(
                    &backend,
                    directory_task(&walker, &backend, fixture.root.clone()),
                )
                .expect("walk succeeds");
            backend.stats.get()
        };

        assert_eq!(
            count(WalkOptions::default().resolve_symlink_kind(true)),
            0,
            "no kind filter is asking, so there is nothing to resolve"
        );
        assert_eq!(
            count(WalkOptions::default().files_only(true)),
            0,
            "the option is off"
        );
        assert_eq!(
            count(
                WalkOptions::default()
                    .files_only(true)
                    .resolve_symlink_kind(true)
            ),
            1,
            "one stat, for the symlink only"
        );
        assert_eq!(
            count(
                WalkOptions::default()
                    .files_only(true)
                    .directories_only(true)
                    .resolve_symlink_kind(true)
            ),
            0,
            "contradictory kind filters can never emit any entry"
        );
    }

    #[test]
    fn resolving_skips_stat_for_symlinks_rejected_by_includes_or_kind_filters() {
        struct CountingIncludeLinkBackend {
            root: PathBuf,
            file_target: PathBuf,
            statted: std::sync::Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for CountingIncludeLinkBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                if path == self.root {
                    listing.push("outside-link".as_ref(), false, true);
                    listing.push("dir-link".as_ref(), false, true);
                    listing.push("src".as_ref(), true, false);
                } else if path == self.root.join("src") {
                    listing.push("inside-link".as_ref(), false, true);
                }
                Ok(())
            }

            fn metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
                self.statted
                    .lock()
                    .expect("lock statted")
                    .push(path.to_path_buf());
                if path == self.root.join("src/inside-link") {
                    fs::metadata(&self.file_target)
                } else {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                }
            }
        }

        let fixture = Fixture::new();
        fixture.write("target.txt");
        let file_target = fixture.root.join("target.txt");
        let run = |walker: Walker| {
            let backend = CountingIncludeLinkBackend {
                root: fixture.root.clone(),
                file_target: file_target.clone(),
                statted: std::sync::Mutex::new(Vec::new()),
            };
            let result = walker
                .collect_with(&backend)
                .expect("walk should not abort on non-included symlinks");
            let statted = backend.statted.into_inner().expect("unlock statted");
            (result, statted)
        };

        for options in [
            WalkOptions::default()
                .files_only(true)
                .resolve_symlink_kind(true),
            WalkOptions::default()
                .directories_only(true)
                .resolve_symlink_kind(true),
        ] {
            let (result, statted) = run(Walker::new(&fixture.root)
                .threads(1)
                .include("src/**")
                .expect("valid include")
                .error_policy(ErrorPolicy::Abort)
                .options(options));
            assert!(result.errors().is_empty());
            assert_eq!(
                statted,
                vec![fixture.root.join("src/inside-link")],
                "only symlinks surviving includes may be statted"
            );
        }

        let (result, statted) = run(Walker::new(&fixture.root)
            .threads(1)
            .include("dir-link/")
            .expect("valid directory-only include")
            .error_policy(ErrorPolicy::Abort)
            .options(
                WalkOptions::default()
                    .directories_only(true)
                    .resolve_symlink_kind(true),
            ));
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());
        assert!(
            statted.is_empty(),
            "directory-only include does not match an unfollowed symlink, so it must not stat"
        );

        let (result, statted) = run(Walker::new(&fixture.root)
            .threads(1)
            .error_policy(ErrorPolicy::Abort)
            .options(
                WalkOptions::default()
                    .files_only(true)
                    .directories_only(true)
                    .resolve_symlink_kind(true),
            ));
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());
        assert!(
            statted.is_empty(),
            "contradictory kind filters must never stat any symlink"
        );
    }

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    #[test]
    fn native_backend_matches_portable_across_walker_option_matrix() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("src/lib.rs");
        fixture.write("src/nested/mod.rs");
        fixture.write("src/generated.tmp");
        fixture.write("ignored/skip.rs");
        fixture.write(".hidden/skip.rs");
        for index in 0..192 {
            fixture.write(format!("many/{index:03}-{}", "x".repeat(180)));
        }
        fixture.write(".gitignore");
        fs::write(fixture.root.join(".gitignore"), b"ignored/\n").expect("write ignore rule");
        symlink("src", fixture.root.join("source-link")).expect("create directory symlink");
        symlink("missing-target", fixture.root.join("dangling-link"))
            .expect("create dangling symlink");

        let cases = [
            ("baseline", WalkOptions::default().sort(true)),
            ("metadata", WalkOptions::default().sort(true).metadata(true)),
            (
                "directories_only",
                WalkOptions::default().sort(true).directories_only(true),
            ),
            (
                "files_only",
                WalkOptions::default().sort(true).files_only(true),
            ),
            (
                "skip_hidden",
                WalkOptions::default().sort(true).skip_hidden(true),
            ),
            (
                "follow_symlinks",
                WalkOptions::default().sort(true).follow_symlinks(true),
            ),
            ("max_depth", WalkOptions::default().sort(true).max_depth(1)),
        ];
        for (name, options) in cases {
            let walker = Walker::new(&fixture.root)
                .threads(1)
                .include("**/*")
                .expect("valid include")
                .exclude("**/*.tmp")
                .expect("valid exclude")
                .respect_git_ignore(true)
                .error_policy(ErrorPolicy::Collect)
                .options(options);
            let native = walker.clone().collect().expect("native walk succeeds");
            let (portable_entries, portable_errors) = collect_with_portable_backend(&walker);

            assert_eq!(
                describe_entries(native.entries(), &fixture.root),
                describe_entries(&portable_entries, &fixture.root),
                "native {name} differs from portable"
            );
            assert_eq!(
                describe_errors(native.errors(), &fixture.root),
                describe_errors(&portable_errors, &fixture.root),
                "native {name} errors differ from portable"
            );
            if name == "follow_symlinks" {
                assert_eq!(
                    describe_errors(native.errors(), &fixture.root),
                    vec![(PathBuf::from("dangling-link"), "metadata")]
                );
            } else {
                assert!(native.errors().is_empty(), "native {name} errors");
            }
        }
    }

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    #[test]
    fn native_backend_matches_portable_unreadable_directory_error() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let fixture = Fixture::new();
        if fs::metadata(&fixture.root)
            .expect("fixture root metadata")
            .uid()
            == 0
        {
            return;
        }
        fixture.write("visible.rs");
        fixture.write("locked/secret.rs");
        let locked = fixture.root.join("locked");
        let original_permissions = fs::metadata(&locked)
            .expect("locked directory metadata")
            .permissions();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o0))
            .expect("make locked directory unreadable");

        let walker = Walker::new(&fixture.root)
            .threads(1)
            .error_policy(ErrorPolicy::Collect)
            .options(WalkOptions::default().sort(true));
        let native = walker.clone().collect().expect("native walk succeeds");
        let (portable_entries, portable_errors) = collect_with_portable_backend(&walker);

        fs::set_permissions(&locked, original_permissions)
            .expect("restore locked directory permissions");
        assert_eq!(
            describe_entries(native.entries(), &fixture.root),
            describe_entries(&portable_entries, &fixture.root),
            "native unreadable-directory entries differ from portable"
        );
        assert_eq!(
            describe_errors(native.errors(), &fixture.root),
            describe_errors(&portable_errors, &fixture.root),
            "native unreadable-directory errors differ from portable"
        );
        assert_eq!(
            describe_errors(native.errors(), &fixture.root),
            vec![(PathBuf::from("locked"), "read_dir")]
        );
    }

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    type DescribedEntry = (PathBuf, bool, bool, usize, Option<(u64, bool, bool)>);

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    fn collect_with_portable_backend(walker: &Walker) -> (Vec<WalkEntry>, Vec<super::WalkError>) {
        let mut state = super::WalkState::new(walker, &super::keep_every_entry);
        state
            .walk_root(
                &super::StdBackend,
                directory_task(
                    walker,
                    &super::StdBackend,
                    walker
                        .roots()
                        .next()
                        .expect("a walk has a root")
                        .to_path_buf(),
                ),
            )
            .expect("portable walk succeeds");
        if walker.options.sort {
            state
                .entries
                .sort_by(|left, right| left.path().cmp(right.path()));
        }
        (state.entries, state.errors)
    }

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    fn describe_entries(entries: &[WalkEntry], root: &Path) -> Vec<DescribedEntry> {
        entries
            .iter()
            .map(|entry| {
                (
                    entry
                        .path()
                        .strip_prefix(root)
                        .expect("entry belongs to fixture")
                        .to_path_buf(),
                    entry.is_dir(),
                    entry.is_symlink(),
                    entry.depth(),
                    entry.metadata().map(|metadata| {
                        (
                            metadata.len(),
                            metadata.file_type().is_dir(),
                            metadata.file_type().is_symlink(),
                        )
                    }),
                )
            })
            .collect()
    }

    #[cfg(any(
        all(feature = "native-macos", target_os = "macos"),
        all(feature = "native-linux", target_os = "linux")
    ))]
    fn describe_errors(errors: &[super::WalkError], root: &Path) -> Vec<(PathBuf, &'static str)> {
        errors
            .iter()
            .map(|error| {
                (
                    error
                        .path()
                        .strip_prefix(root)
                        .expect("error belongs to fixture")
                        .to_path_buf(),
                    error.operation().as_str(),
                )
            })
            .collect()
    }

    #[test]
    fn a_failed_root_is_reported_under_every_error_policy() {
        let missing = std::env::temp_dir().join(format!(
            "ferralk-missing-{}",
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        let collected = Walker::new(&missing)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("collect policy retains the error");
        assert_eq!(collected.errors().len(), 1);
        for threads in [1, 4] {
            let skipped = Walker::new(&missing)
                .threads(threads)
                .error_policy(ErrorPolicy::Skip)
                .collect()
                .expect("Skip keeps walking after a caller-supplied root failure");
            assert_eq!(skipped.errors().len(), 1);
            assert_eq!(skipped.errors()[0].operation().as_str(), "read_dir");
            assert_eq!(skipped.errors()[0].path(), missing);
        }
        let streamed = Walker::new(&missing)
            .error_policy(ErrorPolicy::Skip)
            .stream()
            .collect::<Result<Vec<_>, _>>()
            .expect_err("stream reports a failed caller-supplied root under Skip");
        assert_eq!(streamed.operation().as_str(), "read_dir");
        assert_eq!(streamed.path(), missing);
        assert!(
            Walker::new(&missing)
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .is_err()
        );
    }

    #[test]
    fn a_plain_file_root_reports_not_a_directory_without_emitting_it() {
        let fixture = Fixture::new();
        let file = fixture.root.join("not-a-directory.txt");
        fs::write(&file, b"fixture").expect("write file root");

        for threads in [1, 4] {
            let result = Walker::new(&file)
                .threads(threads)
                .error_policy(ErrorPolicy::Skip)
                .collect()
                .expect("root error is collected while the walk completes");
            assert!(result.entries().is_empty());
            assert_eq!(result.errors().len(), 1);
            assert_eq!(result.errors()[0].operation().as_str(), "read_dir");
            assert_eq!(result.errors()[0].path(), file);
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_directory_symlink_root_is_traversed_even_without_following_descendants() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("real/inside.txt");
        let link = fixture.root.join("linked-root");
        symlink("real", &link).expect("create directory symlink root");

        for threads in [1, 4] {
            for follow_symlinks in [false, true] {
                let result = Walker::new(&link)
                    .threads(threads)
                    .options(WalkOptions::default().follow_symlinks(follow_symlinks))
                    .collect()
                    .expect("directory symlink root is opened");
                assert_eq!(
                    relative_paths(result.entries(), &link),
                    vec![PathBuf::from("inside.txt")]
                );
            }
        }
    }

    #[test]
    fn cancellation_returns_a_partial_result_without_an_io_error() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        let cancellation = CancellationToken::default();
        cancellation.cancel();

        let result = Walker::new(&fixture.root)
            .cancellation(cancellation)
            .collect()
            .expect("cancellation is a normal partial result");
        assert!(result.was_cancelled());
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());
    }

    #[test]
    fn stream_yields_filtered_entries_incrementally_and_honours_cancellation() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");
        fixture.write("src/lib.txt");

        let mut stream = Walker::new(&fixture.root)
            .include("**/*.rs")
            .expect("valid include")
            .stream();
        let entries = stream
            .by_ref()
            .map(|entry| entry.expect("fixture has no I/O errors"))
            .collect::<Vec<_>>();
        assert_eq!(
            relative_paths(&entries, &fixture.root),
            vec![PathBuf::from("src/main.rs")]
        );
        assert!(!stream.was_cancelled());

        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let mut cancelled = Walker::new(&fixture.root)
            .cancellation(cancellation)
            .stream();
        assert!(cancelled.next().is_none());
        assert!(cancelled.was_cancelled());
    }

    #[test]
    fn pre_cancelled_walk_performs_no_root_or_ignore_io() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct IoCountingBackend {
            begin_walks: AtomicUsize,
            read_dirs: AtomicUsize,
            read_ignores: AtomicUsize,
            metadata: AtomicUsize,
            symlink_metadata: AtomicUsize,
            cycle_keys: AtomicUsize,
        }

        impl IoCountingBackend {
            fn total_calls(&self) -> usize {
                self.begin_walks.load(Ordering::Relaxed)
                    + self.read_dirs.load(Ordering::Relaxed)
                    + self.read_ignores.load(Ordering::Relaxed)
                    + self.metadata.load(Ordering::Relaxed)
                    + self.symlink_metadata.load(Ordering::Relaxed)
                    + self.cycle_keys.load(Ordering::Relaxed)
            }

            fn reset(&self) {
                self.begin_walks.store(0, Ordering::Relaxed);
                self.read_dirs.store(0, Ordering::Relaxed);
                self.read_ignores.store(0, Ordering::Relaxed);
                self.metadata.store(0, Ordering::Relaxed);
                self.symlink_metadata.store(0, Ordering::Relaxed);
                self.cycle_keys.store(0, Ordering::Relaxed);
            }
        }

        impl super::DirectoryBackend for IoCountingBackend {
            fn begin_walk(&self) {
                self.begin_walks.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.begin_walk();
            }

            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                self.read_dirs.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                self.read_ignores.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.read_ignore_file(path)
            }

            fn metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
                self.metadata.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.metadata(path)
            }

            fn symlink_metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
                self.symlink_metadata.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.symlink_metadata(path)
            }

            fn cycle_key(&self, path: &Path) -> std::io::Result<super::CycleKey> {
                self.cycle_keys.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.cycle_key(path)
            }
        }

        static STATIC_BACKEND: IoCountingBackend = IoCountingBackend {
            begin_walks: AtomicUsize::new(0),
            read_dirs: AtomicUsize::new(0),
            read_ignores: AtomicUsize::new(0),
            metadata: AtomicUsize::new(0),
            symlink_metadata: AtomicUsize::new(0),
            cycle_keys: AtomicUsize::new(0),
        };

        let fixture = Fixture::new();
        fixture.write(".git/info/exclude");
        fixture.write(".gitignore");
        fixture.write("nested/src/main.rs");
        let walk_root = fixture.root.join("nested");

        let backend = IoCountingBackend::default();
        // Sanity check: an un-cancelled walk on this fixture actually performs
        // Git discovery and reads the repository/ancestor ignore files.
        let uncancelled = Walker::new(&walk_root)
            .threads(1)
            .respect_git_ignore(true)
            .collect_with(&backend)
            .expect("uncancelled walk succeeds");
        assert!(!uncancelled.was_cancelled());
        assert!(
            backend.read_ignores.load(Ordering::Relaxed) > 0,
            "fixture must exercise ancestor/repository ignore reads"
        );
        assert!(backend.read_dirs.load(Ordering::Relaxed) > 0);
        backend.reset();

        let pre_cancelled = CancellationToken::default();
        pre_cancelled.cancel();

        // collect() and visit() across both serial and parallel routes.
        for threads in [1, 4] {
            let result = Walker::new(&walk_root)
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(pre_cancelled.clone())
                .collect_with(&backend)
                .expect("pre-cancelled collect succeeds");
            assert!(result.was_cancelled());
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(
                backend.total_calls(),
                0,
                "pre-cancelled collect(threads={threads}) must perform zero backend I/O"
            );

            let visited = AtomicUsize::new(0);
            let visitor = |_: &super::WalkEntry| {
                visited.fetch_add(1, Ordering::Relaxed);
                super::Verdict::Keep
            };
            let result = Walker::new(&walk_root)
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(pre_cancelled.clone())
                .walk(&backend, &visitor)
                .expect("pre-cancelled visit succeeds");
            assert!(result.was_cancelled());
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(visited.load(Ordering::Relaxed), 0);
            assert_eq!(
                backend.total_calls(),
                0,
                "pre-cancelled visit(threads={threads}) must perform zero backend I/O"
            );
        }

        // parallel::collect() and parallel::stream() directly, guarding
        // parallel::run() even if entered after Walker::walk.
        let result = super::parallel::collect(
            Walker::new(&walk_root)
                .threads(4)
                .respect_git_ignore(true)
                .cancellation(pre_cancelled.clone()),
            &backend,
            None,
        )
        .expect("pre-cancelled parallel::collect succeeds");
        assert!(result.was_cancelled());
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());
        assert_eq!(
            backend.total_calls(),
            0,
            "pre-cancelled parallel::collect must perform zero backend I/O"
        );

        STATIC_BACKEND.reset();
        let (sink, receiver) = super::parallel_stream::test_sink(4);
        super::parallel::stream(
            Walker::new(&walk_root)
                .threads(4)
                .respect_git_ignore(true)
                .cancellation(pre_cancelled.clone()),
            &STATIC_BACKEND,
            sink,
        )
        .expect("pre-cancelled parallel::stream succeeds");
        assert!(receiver.try_recv().is_err());
        assert_eq!(
            STATIC_BACKEND.total_calls(),
            0,
            "pre-cancelled parallel::stream must perform zero backend I/O"
        );

        // WalkStream: pre-cancelled before stream().
        let mut stream = Walker::new(&walk_root)
            .respect_git_ignore(true)
            .cancellation(pre_cancelled.clone())
            .stream();
        assert!(!stream.was_cancelled());
        assert!(stream.next_with(&backend).is_none());
        assert!(stream.was_cancelled());
        assert_eq!(
            backend.total_calls(),
            0,
            "pre-cancelled stream() must perform zero backend I/O"
        );

        // WalkStream: cancelled after stream() and before the first next().
        let deferred_cancel = CancellationToken::default();
        let mut stream = Walker::new(&walk_root)
            .respect_git_ignore(true)
            .cancellation(deferred_cancel.clone())
            .stream();
        deferred_cancel.cancel();
        assert!(stream.next_with(&backend).is_none());
        assert!(stream.was_cancelled());
        assert_eq!(
            backend.total_calls(),
            0,
            "stream() cancelled before first next() must perform zero backend I/O"
        );
    }

    #[test]
    fn cancellation_during_root_setup_preserves_was_cancelled_and_stops_remaining_roots() {
        use std::sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        };

        struct CancelOnBeginWalk {
            token: CancellationToken,
            read_dirs: AtomicUsize,
            read_ignores: AtomicUsize,
        }

        impl super::DirectoryBackend for CancelOnBeginWalk {
            fn begin_walk(&self) {
                self.token.cancel();
            }

            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                self.read_dirs.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                self.read_ignores.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.read_ignore_file(path)
            }
        }

        let fixture = Fixture::new();
        fixture.write("repo-a/.git/info/exclude");
        fixture.write("repo-a/.gitignore");
        fixture.write("repo-a/nested/a.txt");
        fixture.write("repo-b/.git/info/exclude");
        fixture.write("repo-b/.gitignore");
        fixture.write("repo-b/nested/b.txt");
        let root_a = fixture.root.join("repo-a/nested");
        let root_b = fixture.root.join("repo-b/nested");

        // Case 1: token fires inside `begin_walk` (after `Walker::walk`'s
        // upfront check, before `root_tasks` reads any root).
        for threads in [1, 4] {
            let token = CancellationToken::default();
            let backend = CancelOnBeginWalk {
                token: token.clone(),
                read_dirs: AtomicUsize::new(0),
                read_ignores: AtomicUsize::new(0),
            };
            let result = Walker::new(&root_a)
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(token)
                .collect_with(&backend)
                .expect("cancelled collect succeeds");
            assert!(
                result.was_cancelled(),
                "collect(threads={threads}) must preserve cancellation from begin_walk"
            );
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
            assert_eq!(backend.read_ignores.load(Ordering::Relaxed), 0);

            let token = CancellationToken::default();
            let backend = CancelOnBeginWalk {
                token: token.clone(),
                read_dirs: AtomicUsize::new(0),
                read_ignores: AtomicUsize::new(0),
            };
            let visited = AtomicUsize::new(0);
            let visitor = |_: &super::WalkEntry| {
                visited.fetch_add(1, Ordering::Relaxed);
                super::Verdict::Keep
            };
            let result = Walker::new(&root_a)
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(token)
                .walk(&backend, &visitor)
                .expect("cancelled visit succeeds");
            assert!(
                result.was_cancelled(),
                "visit(threads={threads}) must preserve cancellation from begin_walk"
            );
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(visited.load(Ordering::Relaxed), 0);
            assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
            assert_eq!(backend.read_ignores.load(Ordering::Relaxed), 0);
        }

        let token = CancellationToken::default();
        let backend = CancelOnBeginWalk {
            token: token.clone(),
            read_dirs: AtomicUsize::new(0),
            read_ignores: AtomicUsize::new(0),
        };
        let mut stream = Walker::new(&root_a)
            .respect_git_ignore(true)
            .cancellation(token)
            .stream();
        assert!(stream.next_with(&backend).is_none());
        assert!(
            stream.was_cancelled(),
            "stream must preserve cancellation from begin_walk"
        );
        assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
        assert_eq!(backend.read_ignores.load(Ordering::Relaxed), 0);

        // Case 2: two-root walk where cancellation fires during root 1's
        // ignore-file setup; root 2 must not be read and `was_cancelled` must
        // be `true` across every frontend.
        struct CancelDuringFirstRoot {
            token: CancellationToken,
            read_dirs: AtomicUsize,
            ignore_paths: Mutex<Vec<PathBuf>>,
        }

        impl super::DirectoryBackend for CancelDuringFirstRoot {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                self.read_dirs.fetch_add(1, Ordering::Relaxed);
                super::SystemBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn read_ignore_file(&self, path: &Path) -> std::io::Result<super::BoundedFileRead> {
                self.ignore_paths
                    .lock()
                    .expect("lock ignore_paths")
                    .push(path.to_path_buf());
                self.token.cancel();
                super::SystemBackend.read_ignore_file(path)
            }
        }

        let repo_a = fixture.root.join("repo-a");
        let repo_a_canonical = fs::canonicalize(&repo_a).unwrap_or_else(|_| repo_a.clone());
        let repo_b = fixture.root.join("repo-b");
        let repo_b_canonical = fs::canonicalize(&repo_b).unwrap_or_else(|_| repo_b.clone());
        let assert_no_second_root = |paths: &[PathBuf], label: &str| {
            assert!(
                !paths.is_empty(),
                "{label}: root 1 must have triggered ignore reading"
            );
            assert!(
                paths.iter().all(|path| {
                    (path.starts_with(&repo_a) || path.starts_with(&repo_a_canonical))
                        && !path.starts_with(&repo_b)
                        && !path.starts_with(&repo_b_canonical)
                }),
                "{label}: only root 1 may be inspected after cancellation, saw {paths:?}"
            );
        };

        for threads in [1, 4] {
            let token = CancellationToken::default();
            let backend = CancelDuringFirstRoot {
                token: token.clone(),
                read_dirs: AtomicUsize::new(0),
                ignore_paths: Mutex::new(Vec::new()),
            };
            let result = Walker::new(&root_a)
                .add_root(&root_b)
                .expect("valid second root")
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(token)
                .collect_with(&backend)
                .expect("cancelled 2-root collect succeeds");
            assert!(
                result.was_cancelled(),
                "2-root collect(threads={threads}) must report cancellation"
            );
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
            assert_no_second_root(
                &backend.ignore_paths.into_inner().expect("unlock"),
                "collect",
            );

            let token = CancellationToken::default();
            let backend = CancelDuringFirstRoot {
                token: token.clone(),
                read_dirs: AtomicUsize::new(0),
                ignore_paths: Mutex::new(Vec::new()),
            };
            let visited = AtomicUsize::new(0);
            let visitor = |_: &super::WalkEntry| {
                visited.fetch_add(1, Ordering::Relaxed);
                super::Verdict::Keep
            };
            let result = Walker::new(&root_a)
                .add_root(&root_b)
                .expect("valid second root")
                .threads(threads)
                .respect_git_ignore(true)
                .cancellation(token)
                .walk(&backend, &visitor)
                .expect("cancelled 2-root visit succeeds");
            assert!(
                result.was_cancelled(),
                "2-root visit(threads={threads}) must report cancellation"
            );
            assert!(result.entries().is_empty());
            assert!(result.errors().is_empty());
            assert_eq!(visited.load(Ordering::Relaxed), 0);
            assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
            assert_no_second_root(&backend.ignore_paths.into_inner().expect("unlock"), "visit");
        }

        let token = CancellationToken::default();
        let backend = CancelDuringFirstRoot {
            token: token.clone(),
            read_dirs: AtomicUsize::new(0),
            ignore_paths: Mutex::new(Vec::new()),
        };
        let result = super::parallel::collect(
            Walker::new(&root_a)
                .add_root(&root_b)
                .expect("valid second root")
                .threads(4)
                .respect_git_ignore(true)
                .cancellation(token),
            &backend,
            None,
        )
        .expect("cancelled 2-root parallel::collect succeeds");
        assert!(result.was_cancelled());
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());
        assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
        assert_no_second_root(
            &backend.ignore_paths.into_inner().expect("unlock"),
            "parallel::collect",
        );

        let token = CancellationToken::default();
        let backend = CancelDuringFirstRoot {
            token: token.clone(),
            read_dirs: AtomicUsize::new(0),
            ignore_paths: Mutex::new(Vec::new()),
        };
        let mut stream = Walker::new(&root_a)
            .add_root(&root_b)
            .expect("valid second root")
            .respect_git_ignore(true)
            .cancellation(token)
            .stream();
        assert!(stream.next_with(&backend).is_none());
        assert!(
            stream.was_cancelled(),
            "2-root stream must report cancellation"
        );
        assert_eq!(backend.read_dirs.load(Ordering::Relaxed), 0);
        assert_no_second_root(
            &backend.ignore_paths.into_inner().expect("unlock"),
            "stream",
        );
    }

    #[test]
    fn stream_constructor_defers_ancestor_ignore_reads_until_first_next() {
        let fixture = Fixture::new();
        fixture.write(".git/HEAD");
        fixture.write("nested/keep.txt");
        fixture.write("nested/drop.tmp");
        let nested = fixture.root.join("nested");

        // Construct serial and parallel streams BEFORE the ancestor `.gitignore`
        // exists. An eager constructor would snapshot the missing ignore file
        // and fail to filter `drop.tmp` on iteration.
        let serial_stream = Walker::new(&nested).respect_git_ignore(true).stream();
        let parallel_1 = Walker::new(&nested)
            .threads(1)
            .respect_git_ignore(true)
            .stream_parallel();
        let parallel_4 = Walker::new(&nested)
            .threads(4)
            .respect_git_ignore(true)
            .stream_parallel();

        fs::write(fixture.root.join(".gitignore"), b"*.tmp\n")
            .expect("write ancestor .gitignore after stream construction");

        let collect_relative =
            |items: Vec<Result<super::WalkEntry, super::WalkError>>| -> Vec<PathBuf> {
                let mut paths = items
                    .into_iter()
                    .map(|item| item.expect("fixture walk succeeds"))
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect::<Vec<_>>();
                paths.sort();
                paths
            };

        assert_eq!(
            collect_relative(serial_stream.collect()),
            vec![PathBuf::from("keep.txt")],
            "stream() must read ancestor .gitignore lazily on first next()"
        );
        assert_eq!(
            collect_relative(parallel_1.collect()),
            vec![PathBuf::from("keep.txt")],
            "stream_parallel(threads=1) must read ancestor .gitignore lazily on first next()"
        );
        assert_eq!(
            collect_relative(parallel_4.collect()),
            vec![PathBuf::from("keep.txt")],
            "stream_parallel(threads=4) must read ancestor .gitignore lazily on first next()"
        );
    }

    #[test]
    fn path_bytes_bridge_entries_to_byte_first_matchers() {
        let fixture = Fixture::new();
        fixture.write("src/main.rs");

        let result = Walker::new(&fixture.root)
            .collect()
            .expect("fixture has no I/O errors");
        let entry = result
            .entries()
            .iter()
            .find(|entry| entry.path().ends_with("src/main.rs"))
            .expect("walk reports the fixture file");
        let matcher = Pattern::compile(
            "**/main.rs",
            PatternOptions::default().recursive_double_star(true),
        )
        .expect("valid pattern");

        assert_eq!(
            entry.path_bytes(),
            entry.path().as_os_str().as_encoded_bytes()
        );
        assert!(matcher.is_match(entry.path_bytes()));
    }

    #[cfg(unix)]
    #[test]
    fn symlink_aliases_are_entered_by_every_frontend() {
        use std::os::unix::fs::symlink;

        // Three names, one directory, but no loop: all aliases must be
        // traversed. A walk-wide visited set used to pick one winner (racy in
        // parallel); an ancestor chain sees no repeated key for any alias.
        let fixture = Fixture::new();
        fixture.write("real/inside.txt");
        symlink("real", fixture.root.join("first")).expect("create first directory symlink");
        symlink("real", fixture.root.join("second")).expect("create second directory symlink");
        let options = WalkOptions::default().follow_symlinks(true).sort(true);

        let inside_paths = |paths: Vec<PathBuf>| {
            let mut paths = paths
                .into_iter()
                .filter(|path| path.file_name().is_some_and(|name| name == "inside.txt"))
                .collect::<Vec<_>>();
            paths.sort_unstable();
            paths
        };
        let expected = vec![
            PathBuf::from("first/inside.txt"),
            PathBuf::from("real/inside.txt"),
            PathBuf::from("second/inside.txt"),
        ];

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .options(options)
                .collect()
                .expect("walk succeeds");
            assert_eq!(
                inside_paths(relative_paths(result.entries(), &fixture.root)),
                expected,
                "collect with {threads} thread(s) enters every acyclic alias"
            );
        }

        let streamed = Walker::new(&fixture.root)
            .options(options)
            .stream()
            .map(|entry| entry.expect("fixture has no I/O errors"))
            .collect::<Vec<_>>();
        assert_eq!(
            inside_paths(relative_paths(&streamed, &fixture.root)),
            expected,
            "the stream enters every acyclic alias"
        );
    }

    #[cfg(unix)]
    #[test]
    fn followed_directory_symlinks_use_the_target_kind_for_excludes_and_ignores() {
        use std::os::unix::fs::symlink;

        let excluded = Fixture::new();
        excluded.write("real/artifact.o");
        symlink("real", excluded.root.join("linked")).expect("create directory symlink");
        let follow = WalkOptions::default().follow_symlinks(true).sort(true);

        assert_frontends_agree(
            "followed symlink excluded as directory",
            &excluded.root,
            || {
                Walker::new(&excluded.root)
                    .exclude("linked/")
                    .expect("valid directory exclusion")
                    .options(follow)
            },
        );
        let result = Walker::new(&excluded.root)
            .exclude("linked/")
            .expect("valid directory exclusion")
            .options(follow)
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(result.entries(), &excluded.root),
            vec![PathBuf::from("real"), PathBuf::from("real/artifact.o")]
        );

        let ignored = Fixture::new();
        ignored.write("real/artifact.o");
        fs::write(ignored.root.join(".gitignore"), b"build/\n").expect("write gitignore");
        symlink("real", ignored.root.join("build")).expect("create ignored directory symlink");

        assert_frontends_agree(
            "followed symlink ignored as directory",
            &ignored.root,
            || {
                Walker::new(&ignored.root)
                    .respect_git_ignore(true)
                    .options(follow)
            },
        );
        let result = Walker::new(&ignored.root)
            .respect_git_ignore(true)
            .options(follow)
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(result.entries(), &ignored.root),
            vec![
                PathBuf::from(".gitignore"),
                PathBuf::from("real"),
                PathBuf::from("real/artifact.o"),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn includes_re_admit_descendants_through_followed_directory_symlinks() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("real/keep.txt");
        symlink("real", fixture.root.join("linked")).expect("create directory symlink");
        let follow = WalkOptions::default().follow_symlinks(true).sort(true);

        let real = Walker::new(&fixture.root)
            .exclude("real")
            .expect("valid real-directory exclusion")
            .include("real/keep.txt")
            .expect("valid real-directory include")
            .options(follow)
            .collect()
            .expect("real-directory walk succeeds");
        assert_eq!(
            relative_paths(real.entries(), &fixture.root),
            vec![PathBuf::from("real/keep.txt")]
        );

        assert_frontends_agree(
            "include below a path-excluded followed directory symlink",
            &fixture.root,
            || {
                Walker::new(&fixture.root)
                    .exclude("linked")
                    .expect("valid symlink exclusion")
                    .include("linked/keep.txt")
                    .expect("valid descendant include")
                    .options(follow)
            },
        );
        let linked = Walker::new(&fixture.root)
            .exclude("linked")
            .expect("valid symlink exclusion")
            .include("linked/keep.txt")
            .expect("valid descendant include")
            .options(follow)
            .collect()
            .expect("symlink walk succeeds");
        assert_eq!(
            relative_paths(linked.entries(), &fixture.root),
            vec![PathBuf::from("linked/keep.txt")]
        );

        symlink("missing-target", fixture.root.join("dangling")).expect("create dangling symlink");
        let dangling = Walker::new(&fixture.root)
            .exclude("dangling")
            .expect("valid dangling-link exclusion")
            .include("dangling/keep.txt")
            .expect("valid descendant include")
            .options(follow)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("excluded dangling link remains recoverable");
        assert!(dangling.entries().is_empty());
        assert!(dangling.errors().is_empty());
    }

    /// Resolving an excluded followed link only serves a possible descendant
    /// include. A self-loop has no reachable descendant, just like a dangling
    /// link, so ELOOP must restore the path-exclusion shortcut instead of
    /// aborting the walk.
    #[cfg(unix)]
    #[test]
    fn an_excluded_self_loop_cannot_abort_a_re_admitting_walk() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        symlink("loop", fixture.root.join("loop")).expect("create self-loop symlink");

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .exclude("loop")
                .expect("valid self-loop exclusion")
                .include("loop/keep.txt")
                .expect("valid descendant include")
                .options(WalkOptions::default().follow_symlinks(true))
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .expect("an excluded self-loop has no descendant that could be re-admitted");
            assert!(result.entries().is_empty(), "threads={threads}");
            assert!(result.errors().is_empty(), "threads={threads}");
        }
    }

    /// A target path that crosses a regular file cannot contain the descendant
    /// an include was trying to re-admit. It is the same terminal resolution
    /// class as a dangling or looped target, but only after the unresolved
    /// link itself was already excluded.
    #[cfg(unix)]
    #[test]
    fn an_excluded_link_through_a_file_has_no_re_admittable_descendant() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("plain.txt");
        symlink("plain.txt/inner", fixture.root.join("notdir"))
            .expect("create link whose target crosses a file");
        let follow = WalkOptions::default().follow_symlinks(true);

        for threads in [1, 4] {
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .exclude("notdir")
                .expect("valid link exclusion")
                .include("notdir/keep.txt")
                .expect("valid descendant include")
                .options(follow)
                .error_policy(ErrorPolicy::Abort)
                .collect()
                .expect("an excluded ENOTDIR link cannot reach a descendant");
            assert!(result.entries().is_empty(), "threads={threads}");
        }

        let error = Walker::new(&fixture.root)
            .options(follow)
            .error_policy(ErrorPolicy::Abort)
            .collect()
            .expect_err("an unexcluded ENOTDIR link remains a metadata error");
        assert_eq!(error.operation().as_str(), "metadata");
        assert_eq!(error.path(), fixture.root.join("notdir"));
        assert_eq!(error.source.kind(), std::io::ErrorKind::NotADirectory);
    }

    #[cfg(unix)]
    #[test]
    fn followed_symlinks_skipped_by_path_rules_do_not_need_a_target() {
        use std::os::unix::fs::symlink;

        let excluded = Fixture::new();
        symlink("missing-target", excluded.root.join("hidden-link"))
            .expect("create dangling symlink");
        let follow = WalkOptions::default().follow_symlinks(true).sort(true);

        assert_frontends_agree(
            "path-excluded dangling followed symlink",
            &excluded.root,
            || {
                Walker::new(&excluded.root)
                    .exclude("hidden-link")
                    .expect("valid path exclusion")
                    .options(follow)
            },
        );
        let result = Walker::new(&excluded.root)
            .exclude("hidden-link")
            .expect("valid path exclusion")
            .options(follow)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("excluded dangling link is not an error");
        assert!(result.entries().is_empty());
        assert!(result.errors().is_empty());

        let ignored = Fixture::new();
        fs::write(ignored.root.join(".gitignore"), b"hidden-link\n").expect("write gitignore");
        symlink("missing-target", ignored.root.join("hidden-link"))
            .expect("create dangling symlink");

        assert_frontends_agree(
            "path-ignored dangling followed symlink",
            &ignored.root,
            || {
                Walker::new(&ignored.root)
                    .respect_git_ignore(true)
                    .options(follow)
            },
        );
        let result = Walker::new(&ignored.root)
            .respect_git_ignore(true)
            .options(follow)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("ignored dangling link is not an error");
        assert_eq!(
            relative_paths(result.entries(), &ignored.root),
            vec![PathBuf::from(".gitignore")]
        );
        assert!(result.errors().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn symlink_policy_prevents_directory_cycles_without_pruning_aliases() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("real/inside.txt");
        // `real/back` resolves to the root, which is already an ancestor when
        // this entry is considered. It is a loop, unlike a sibling alias.
        symlink("..", fixture.root.join("real/back")).expect("create cycle symlink");

        let without_following = Walker::new(&fixture.root)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        assert!(
            !relative_paths(without_following.entries(), &fixture.root)
                .contains(&PathBuf::from("real/back/real/inside.txt"))
        );
        let link = without_following
            .entries()
            .iter()
            .find(|entry| entry.basename() == Some(std::ffi::OsStr::new("back")))
            .expect("symlink is reported");
        assert!(link.is_symlink());
        assert_eq!(link.kind(), WalkEntryKind::Symlink);

        let with_following = Walker::new(&fixture.root)
            .options(WalkOptions::default().follow_symlinks(true).sort(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(with_following.entries(), &fixture.root)
                .iter()
                .filter(|path| path.file_name().is_some_and(|name| name == "inside.txt"))
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn parallel_collect_retains_concurrent_metadata_errors() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("left/ok.txt");
        fixture.write("right/ok.txt");
        symlink("missing-left", fixture.root.join("left/dangling"))
            .expect("create left dangling symlink");
        symlink("missing-right", fixture.root.join("right/dangling"))
            .expect("create right dangling symlink");

        let options = WalkOptions::default().follow_symlinks(true).sort(true);
        let serial = Walker::new(&fixture.root)
            .threads(1)
            .options(options)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("serial walk retains errors");
        let parallel = Walker::new(&fixture.root)
            .threads(4)
            .options(options)
            .error_policy(ErrorPolicy::Collect)
            .collect()
            .expect("parallel walk retains errors");

        let error_paths = |result: &super::WalkResult| {
            let mut errors = result
                .errors()
                .iter()
                .map(|error| {
                    (
                        error.operation().as_str(),
                        error
                            .path()
                            .strip_prefix(&fixture.root)
                            .expect("error is rooted in fixture")
                            .to_path_buf(),
                    )
                })
                .collect::<Vec<_>>();
            errors.sort_unstable();
            errors
        };
        assert_eq!(error_paths(&parallel), error_paths(&serial));
        assert_eq!(parallel.errors().len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn parallel_abort_returns_an_error_without_cancelling_the_caller_token() {
        use std::os::unix::fs::symlink;

        let fixture = Fixture::new();
        fixture.write("left/ok.txt");
        fixture.write("right/ok.txt");
        symlink("missing-left", fixture.root.join("left/dangling"))
            .expect("create left dangling symlink");
        symlink("missing-right", fixture.root.join("right/dangling"))
            .expect("create right dangling symlink");
        let cancellation = CancellationToken::default();
        let serial_cancellation = CancellationToken::default();

        let serial_error = Walker::new(&fixture.root)
            .threads(1)
            .options(WalkOptions::default().follow_symlinks(true))
            .error_policy(ErrorPolicy::Abort)
            .cancellation(serial_cancellation.clone())
            .collect()
            .expect_err("serial abort returns the first metadata error");

        let error = Walker::new(&fixture.root)
            .threads(4)
            .options(WalkOptions::default().follow_symlinks(true))
            .error_policy(ErrorPolicy::Abort)
            .cancellation(cancellation.clone())
            .collect()
            .expect_err("abort policy returns the first metadata error");

        assert_eq!(error.operation().as_str(), "metadata");
        assert_eq!(
            serial_error.operation().as_str(),
            error.operation().as_str()
        );
        assert!(
            !serial_cancellation.is_cancelled(),
            "serial abort leaves the caller-owned token alone"
        );
        assert!(
            !cancellation.is_cancelled(),
            "parallel abort must match serial token ownership"
        );

        let reused = Walker::new(&fixture.root)
            .threads(4)
            .cancellation(cancellation.clone())
            .collect()
            .expect("the same token can drive a later walk");
        assert!(!reused.was_cancelled());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn preserves_non_utf8_native_paths() {
        use std::os::unix::ffi::OsStringExt;

        let fixture = Fixture::new();
        let name = std::ffi::OsString::from_vec(vec![b'n', 0xFF]);
        fixture.write(PathBuf::from(&name));

        let result = Walker::new(&fixture.root)
            .options(WalkOptions::default().sort(true))
            .collect()
            .expect("walk succeeds");
        assert_eq!(
            relative_paths(result.entries(), &fixture.root),
            vec![PathBuf::from(name)]
        );
    }

    #[test]
    fn deep_ancestor_chain_drops_iteratively_without_stack_overflow() {
        use std::sync::Arc;

        const DEPTH: usize = 25_000;

        #[cfg(unix)]
        let make_key = |depth: usize| (1_u64, depth as u64);
        #[cfg(not(unix))]
        let make_key = |depth: usize| PathBuf::from(format!("dir-{depth}"));

        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let shared_root = super::AncestorChain(Some(Arc::new(super::AncestorLink {
                    key: make_key(0),
                    parent: None,
                })));
                let mut chain = shared_root.clone();
                for depth in 1..=DEPTH {
                    chain = super::AncestorChain(Some(Arc::new(super::AncestorLink {
                        key: make_key(depth),
                        parent: chain.0,
                    })));
                }

                // Cycle detection traverses all 25,001 links iteratively.
                assert!(chain.enter(make_key(0)).is_none());
                let extended = chain
                    .enter(make_key(DEPTH + 1))
                    .expect("unseen key extends deep chain");

                // Dropping the deep tail unwinds 25,000+ uniquely-owned links
                // iteratively and stops at the shared root without overflowing
                // the 256 KiB thread stack.
                drop(extended);
                drop(chain);

                assert!(shared_root.enter(make_key(0)).is_none());
                drop(shared_root);
            })
            .expect("spawn small-stack thread");

        handle
            .join()
            .expect("deep AncestorChain drop succeeds on a 256 KiB stack");
    }

    #[test]
    fn listing_deferred_errors_drain_in_fifo_order_and_shrink_oversized_capacity() {
        let mut listing = super::Listing::default();
        let count = super::MAX_RETAINED_DEFERRED_ERRORS * 4;
        for index in 0..count {
            listing.defer_error(
                PathBuf::from(format!("entry-{index:04}")),
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("err-{index}")),
            );
        }
        assert!(listing.deferred_errors.capacity() >= count);

        let mut drained = Vec::with_capacity(count);
        while let Some(error) = listing.take_deferred_error() {
            drained.push(error.path);
        }
        let expected: Vec<PathBuf> = (0..count)
            .map(|index| PathBuf::from(format!("entry-{index:04}")))
            .collect();
        assert_eq!(drained, expected);
        assert!(listing.take_deferred_error().is_none());

        listing.clear();
        assert!(
            listing.deferred_errors.capacity() <= super::MAX_RETAINED_DEFERRED_ERRORS,
            "clear() must shrink oversized deferred_errors capacity ({})",
            listing.deferred_errors.capacity()
        );
    }

    #[test]
    fn listing_and_scratch_pool_release_peak_capacity_after_wide_and_deep_directories() {
        // 1. Direct Listing shrink after a one-time wide directory.
        let mut listing = super::Listing::default();
        let wide_count = super::MAX_RETAINED_LISTING_ENTRIES + 4_000;
        for index in 0..wide_count {
            let name = format!("file-{index:05}.txt");
            listing.push(std::ffi::OsStr::new(&name), false, false);
        }
        assert!(listing.entries.capacity() >= wide_count);
        listing.clear();
        assert!(listing.entries().is_empty());
        assert!(listing.entries.len() <= super::MAX_RETAINED_LISTING_ENTRIES);
        assert!(
            listing.entries.capacity() <= super::MAX_RETAINED_LISTING_ENTRIES,
            "Listing::clear() must release peak capacity after a wide directory: {}",
            listing.entries.capacity()
        );

        // 2. Bounded scratch pool and oversized path/normalization buffers.
        let mut pool = Vec::new();
        for _ in 0..(super::MAX_RETAINED_SCRATCH_FRAMES * 2) {
            let mut scratch = DirectoryScratch::default();
            scratch
                .path
                .push("a".repeat(super::MAX_RETAINED_SCRATCH_BYTES * 2));
            scratch
                .glob_bytes
                .resize(super::MAX_RETAINED_SCRATCH_BYTES * 2, b'b');
            super::recycle_scratch(&mut pool, scratch);
        }
        assert_eq!(pool.len(), super::MAX_RETAINED_SCRATCH_FRAMES);
        for scratch in &pool {
            assert!(scratch.path.capacity() <= super::MAX_RETAINED_SCRATCH_BYTES);
            assert!(scratch.glob_bytes.capacity() <= super::MAX_RETAINED_SCRATCH_BYTES);
        }
        let mut ignore_scratch = super::gitignore::IgnoreScratch::default();
        ignore_scratch.resize_for_test(super::MAX_RETAINED_SCRATCH_BYTES * 2);
        ignore_scratch.reset_for_reuse(super::MAX_RETAINED_SCRATCH_BYTES);
        assert!(ignore_scratch.max_capacity() <= super::MAX_RETAINED_SCRATCH_BYTES);

        // 3. WalkStream releases peak listing capacity after finishing a wide
        // directory while continuing to walk subsequent small directories.
        struct WideThenSmallBackend {
            root: PathBuf,
            wide_entries: usize,
        }

        impl super::DirectoryBackend for WideThenSmallBackend {
            fn read_directory(
                &self,
                path: &Path,
                _follow_symlinks: bool,
                _refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                listing.clear();
                let relative = path
                    .strip_prefix(&self.root)
                    .expect("walk stays under root");
                match relative.to_str().expect("UTF-8 mock path") {
                    "" => {
                        listing.push(std::ffi::OsStr::new("wide"), true, false);
                        listing.push(std::ffi::OsStr::new("small"), true, false);
                    }
                    "wide" => {
                        for index in 0..self.wide_entries {
                            let name = format!("f-{index:05}");
                            listing.push(std::ffi::OsStr::new(&name), false, false);
                        }
                    }
                    "small" => {
                        listing.push(std::ffi::OsStr::new("leaf.txt"), false, false);
                    }
                    other => panic!("unexpected mock read: {other}"),
                }
                Ok(())
            }
        }

        let wide_entries = super::MAX_RETAINED_LISTING_ENTRIES + 2_000;
        let backend = WideThenSmallBackend {
            root: PathBuf::from("/wide-then-small"),
            wide_entries,
        };
        let mut stream = Walker::new(&backend.root).stream();
        let mut yielded = 0;
        while let Some(item) = stream.next_with(&backend) {
            item.expect("mock stream succeeds");
            yielded += 1;
        }
        assert_eq!(yielded, 2 + wide_entries + 1);
        assert!(stream.scratch.len() <= super::MAX_RETAINED_SCRATCH_FRAMES);
        for scratch in &stream.scratch {
            assert!(
                scratch.listing.entries.capacity() <= super::MAX_RETAINED_LISTING_ENTRIES,
                "WalkStream must not retain peak listing capacity after wide directory finishes: {}",
                scratch.listing.entries.capacity()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn same_file_system_and_follow_symlinks_fuse_directory_metadata_calls() {
        use std::{
            collections::HashMap,
            os::unix::fs::symlink,
            sync::{Mutex, atomic::AtomicUsize},
        };

        struct MetadataCountingBackend {
            counts: Mutex<HashMap<PathBuf, usize>>,
            fail_path: Option<PathBuf>,
            total_metadata: AtomicUsize,
        }

        impl MetadataCountingBackend {
            fn new(fail_path: Option<PathBuf>) -> Self {
                Self {
                    counts: Mutex::new(HashMap::new()),
                    fail_path,
                    total_metadata: AtomicUsize::new(0),
                }
            }

            fn count_for(&self, path: &Path) -> usize {
                *self
                    .counts
                    .lock()
                    .expect("counts lock")
                    .get(path)
                    .unwrap_or(&0)
            }
        }

        impl super::DirectoryBackend for MetadataCountingBackend {
            fn read_directory(
                &self,
                path: &Path,
                follow_symlinks: bool,
                refuse_final_symlink: bool,
                listing: &mut super::Listing,
            ) -> std::io::Result<()> {
                super::SystemBackend.read_directory(
                    path,
                    follow_symlinks,
                    refuse_final_symlink,
                    listing,
                )
            }

            fn metadata(&self, path: &Path) -> std::io::Result<fs::Metadata> {
                self.total_metadata.fetch_add(1, Ordering::Relaxed);
                *self
                    .counts
                    .lock()
                    .expect("counts lock")
                    .entry(path.to_path_buf())
                    .or_insert(0) += 1;
                if self.fail_path.as_deref() == Some(path) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::PermissionDenied,
                        "injected directory metadata failure",
                    ));
                }
                super::SystemBackend.metadata(path)
            }
        }

        let fixture = Fixture::new();
        fixture.write("alpha/file.txt");
        fixture.write("alpha/nested/leaf.txt");
        fixture.write("beta/item.txt");
        // Include a symlink cycle back to root so loop detection is exercised
        // through the fused `(st_dev, st_ino)` path.
        let loop_link = fixture.root.join("alpha/loop_root");
        symlink(&fixture.root, &loop_link).expect("create directory cycle symlink");

        let normal_dirs = [
            fixture.root.clone(),
            fixture.root.join("alpha"),
            fixture.root.join("alpha/nested"),
            fixture.root.join("beta"),
        ];
        let options = WalkOptions::default()
            .same_file_system(true)
            .follow_symlinks(true)
            .sort(true);

        // Verify serial collect, parallel collect, and stream each issue
        // exactly ONE `metadata()` call per entered normal directory.
        let mut expected_paths = None;
        for threads in [1, 4] {
            let backend = MetadataCountingBackend::new(None);
            let result = Walker::new(&fixture.root)
                .threads(threads)
                .options(options)
                .collect_with(&backend)
                .expect("walk succeeds");
            assert!(result.errors().is_empty());
            for dir in &normal_dirs {
                assert_eq!(
                    backend.count_for(dir),
                    1,
                    "threads={threads}: expected fused single metadata() call for {}",
                    dir.display()
                );
            }
            let paths = relative_paths(result.entries(), &fixture.root);
            if let Some(expected) = &expected_paths {
                assert_eq!(&paths, expected);
            } else {
                expected_paths = Some(paths);
            }
        }

        // Stream frontend with the same counting backend.
        let stream_backend = MetadataCountingBackend::new(None);
        let mut stream = Walker::new(&fixture.root).options(options).stream();
        let mut streamed = Vec::new();
        while let Some(item) = stream.next_with(&stream_backend) {
            streamed.push(
                item.expect("stream entry succeeds")
                    .relative_path()
                    .to_path_buf(),
            );
        }
        streamed.sort();
        assert_eq!(Some(streamed), expected_paths);
        for dir in &normal_dirs {
            assert_eq!(
                stream_backend.count_for(dir),
                1,
                "stream: expected fused single metadata() call for {}",
                dir.display()
            );
        }

        // Verify error attribution stays `WalkOperation::Metadata` under both
        // `Collect` and `Abort` when the fused metadata call fails.
        let failing_dir = fixture.root.join("beta");
        for threads in [1, 4] {
            let collect_backend = MetadataCountingBackend::new(Some(failing_dir.clone()));
            let collected = Walker::new(&fixture.root)
                .threads(threads)
                .options(options)
                .error_policy(ErrorPolicy::Collect)
                .collect_with(&collect_backend)
                .expect("Collect returns Ok");
            assert_eq!(collected.errors().len(), 1);
            assert_eq!(
                collected.errors()[0].operation(),
                super::WalkOperation::Metadata
            );
            assert_eq!(collected.errors()[0].path(), failing_dir);
            assert_eq!(collect_backend.count_for(&failing_dir), 1);

            let abort_backend = MetadataCountingBackend::new(Some(failing_dir.clone()));
            let aborted = Walker::new(&fixture.root)
                .threads(threads)
                .options(options)
                .error_policy(ErrorPolicy::Abort)
                .collect_with(&abort_backend)
                .expect_err("Abort returns Err");
            assert_eq!(aborted.operation(), super::WalkOperation::Metadata);
            assert_eq!(aborted.path(), failing_dir);
        }
    }

    #[test]
    fn stream_start_reserves_exact_pending_slots_for_many_roots() {
        let root_count = 33; // power of two + 1: geometric growth would double to 64
        let mut walker = Walker::new("root-00");
        for index in 1..root_count {
            walker = walker
                .add_root(format!("root-{index:02}"))
                .expect("add root");
        }
        let mut stream = walker.clone().stream();
        assert!(stream.start(&super::SystemBackend));
        assert_eq!(stream.pending.len(), root_count);
        assert_eq!(
            stream.pending.capacity(),
            root_count,
            "WalkStream::start must reserve exact root slots without geometric doubling"
        );

        // If cancellation arrives while `start()` is preparing roots, release
        // the reserved `pending` buffer instead of retaining it on a stopped
        // stream.
        let token = CancellationToken::default();
        token.cancel();
        let mut cancelled_stream = walker.cancellation(token).stream();
        assert!(!cancelled_stream.start(&super::SystemBackend));
        assert!(cancelled_stream.was_cancelled());
        assert_eq!(
            cancelled_stream.pending.capacity(),
            0,
            "cancelled WalkStream::start must release reserved pending storage"
        );

        // Even when every root carries multiple unreadable ancestor `.gitignore`
        // files, `SerialTask::RootWithIgnoreErrors` keeps exactly one pending
        // slot per root and preserves exact FIFO ignore-error delivery before
        // each root's own directory entries/errors under every `ErrorPolicy`.
        let fixture = Fixture::new();
        let base = fs::canonicalize(&fixture.root).unwrap_or_else(|_| fixture.root.clone());
        let over_rule_limit = vec![b'\n'; 100_001];
        let mut roots = Vec::with_capacity(5);
        let mut expected_ignore_pairs = Vec::with_capacity(5);
        for index in 0..5 {
            let repo = base.join(format!("repo-{index:02}"));
            let sub = repo.join("sub");
            let walk_root = sub.join("leaf-root");
            fs::create_dir_all(repo.join(".git")).expect("create .git");
            fs::create_dir_all(&walk_root).expect("create walk root");
            let outer_ignore = repo.join(".gitignore");
            let inner_ignore = sub.join(".gitignore");
            fs::write(&outer_ignore, &over_rule_limit).expect("write outer .gitignore");
            fs::write(&inner_ignore, &over_rule_limit).expect("write inner .gitignore");
            fs::write(walk_root.join("file.txt"), b"ok").expect("write root file");
            roots.push(walk_root);
            expected_ignore_pairs.push((outer_ignore, inner_ignore));
        }

        let make_stream = |policy| {
            let mut walker = Walker::new(&roots[0])
                .respect_git_ignore(true)
                .error_policy(policy);
            for root in &roots[1..] {
                walker = walker.add_root(root).expect("add repo root");
            }
            walker.stream()
        };

        let mut collect_stream = make_stream(ErrorPolicy::Collect);
        assert!(collect_stream.start(&super::SystemBackend));
        assert_eq!(collect_stream.pending.len(), roots.len());
        assert_eq!(
            collect_stream.pending.capacity(),
            roots.len(),
            "roots with ignore errors must still occupy exactly one SerialTask slot each"
        );
        let mut observed_collect = Vec::new();
        for item in collect_stream {
            match item {
                Ok(entry) => observed_collect.push(("entry", entry.path().to_path_buf())),
                Err(error) => {
                    observed_collect.push((error.operation().as_str(), error.path().to_path_buf()));
                }
            }
        }
        let mut expected_collect = Vec::new();
        for (root, (outer, inner)) in roots.iter().zip(&expected_ignore_pairs) {
            expected_collect.push(("read_ignore", outer.clone()));
            expected_collect.push(("read_ignore", inner.clone()));
            expected_collect.push(("entry", root.join("file.txt")));
        }
        assert_eq!(observed_collect, expected_collect);

        let skip_items: Vec<PathBuf> = make_stream(ErrorPolicy::Skip)
            .map(|item| {
                item.expect("Skip drops non-root read_ignore errors")
                    .into_path()
            })
            .collect();
        let expected_skip: Vec<PathBuf> = roots.iter().map(|root| root.join("file.txt")).collect();
        assert_eq!(skip_items, expected_skip);

        let abort_items: Vec<_> = make_stream(ErrorPolicy::Abort).collect();
        assert_eq!(abort_items.len(), 1);
        let abort_err = abort_items[0]
            .as_ref()
            .expect_err("Abort stops on first root's first ignore error");
        assert_eq!(abort_err.operation(), super::WalkOperation::ReadIgnore);
        assert_eq!(abort_err.path(), expected_ignore_pairs[0].0);
    }

    #[cfg(unix)]
    #[test]
    fn entry_collector_handles_multi_chunk_multi_root_and_overflow_in_order() {
        let mut walker = Walker::new("/alpha")
            .add_root("/beta")
            .expect("second root is valid");
        walker.prepare_walk();
        let mut collector = super::EntryCollector::default();
        let mut expected = Vec::new();
        // Enough entries to spill across multiple 120 KiB path chunks and
        // multiple 120 KiB record segments, interleaved with root switches and
        // an overflow entry.
        for index in 0..8_000_usize {
            let root = usize::from(index >= 4_000);
            let root_str = if root == 0 { "/alpha" } else { "/beta" };
            let rel = format!("dir-{:03}/sub/file-{:05}.c", index % 200, index);
            let full = PathBuf::from(format!("{root_str}/{rel}"));
            if index == 4_000 {
                let overflow = WalkEntry::from_owned(
                    full.clone(),
                    std::sync::Arc::clone(&walker.roots[root].shared),
                    false,
                    false,
                    3,
                    None,
                );
                collector.push_entry(overflow);
            } else {
                collector.push_emitted(
                    &walker,
                    &full,
                    super::EmittedEntry {
                        is_dir: false,
                        is_symlink: index % 17 == 0,
                        depth: 3,
                        metadata: None,
                        root,
                    },
                );
            }
            expected.push((
                full,
                PathBuf::from(root_str),
                PathBuf::from(rel),
                index % 17 == 0,
            ));
        }

        let entries = collector.materialize(&walker);
        assert_eq!(entries.len(), expected.len());
        for (index, (entry, (full, root, rel, is_symlink))) in
            entries.iter().zip(expected.iter()).enumerate()
        {
            assert_eq!(entry.path(), full.as_path());
            assert_eq!(entry.path_bytes(), full.as_os_str().as_encoded_bytes());
            assert_eq!(entry.root(), root.as_path());
            assert_eq!(entry.relative_path(), rel.as_path());
            assert_eq!(entry.basename(), full.file_name());
            assert_eq!(entry.depth(), 3);
            if index != 4_000 {
                assert_eq!(entry.is_symlink(), *is_symlink);
            }
        }
        let cloned = entries[0].clone();
        assert_eq!(cloned.path(), entries[0].path());
        assert!(format!("{cloned:?}").contains("/alpha/dir-000/sub/file-00000.c"));
        assert_eq!(cloned.into_path(), expected[0].0);

        // Exercise `push_plain_file` directly, including trailing-slash root
        // (no separator needed) and depth overflow into the boxed owned path.
        let mut plain_collector = super::EntryCollector::default();
        plain_collector.push_plain_file(&walker, 0, b"/alpha", true, b"normal.c", 1);
        plain_collector.push_plain_file(&walker, 0, b"/alpha/", false, b"trailing.c", 1);
        plain_collector.push_plain_file(
            &walker,
            0,
            b"/alpha",
            true,
            b"deep.c",
            usize::from(u16::MAX) + 1,
        );
        let plain_entries = plain_collector.materialize(&walker);
        assert_eq!(plain_entries.len(), 3);
        assert_eq!(plain_entries[0].path(), Path::new("/alpha/normal.c"));
        assert_eq!(plain_entries[0].depth(), 1);
        assert!(!plain_entries[0].is_dir() && !plain_entries[0].is_symlink());
        assert_eq!(plain_entries[1].path(), Path::new("/alpha/trailing.c"));
        assert_eq!(plain_entries[2].path(), Path::new("/alpha/deep.c"));
        assert_eq!(plain_entries[2].depth(), usize::from(u16::MAX) + 1);
    }

    #[test]
    fn exact_recursive_extension_fast_path_agrees_with_full_matcher() {
        let fixture = Fixture::new();
        for dir in [
            "src",
            ".hidden",
            "a/.b",
            "dir.c",
            "homeassistant",
            "homeassistant/components",
            "homeassistant/.hidden",
            "homeassistant_extra",
            "packages/react/src",
            "packages/react/.internal",
        ] {
            fs::create_dir_all(fixture.root.join(dir)).expect("create directory");
        }
        for file in [
            ".c",
            "a.c",
            "a.h",
            "a.cc",
            "a.C",
            "setup.py",
            "src/x.h",
            "src/types.d.ts",
            ".hidden/a.c",
            "a/.b/c.c",
            "dir.c/nested.c",
            "homeassistant/init.py",
            "homeassistant/.secret.py",
            "homeassistant/components/sensor.py",
            "homeassistant/components/README.md",
            "homeassistant/.hidden/nested.py",
            "homeassistant_extra/other.py",
            "packages/react/index.js",
            "packages/react/src/app.tsx",
            "packages/react/.internal/dev.ts",
        ] {
            fs::write(fixture.root.join(file), b"ok").expect("write file");
        }

        let cases: &[(&[&str], bool, bool, WildcardMode)] = &[
            (&["**/*.{c,h}"], false, false, WildcardMode::ComponentScoped),
            (&["**/*.{c,h}"], true, false, WildcardMode::ComponentScoped),
            (&["**/*.{c,h}"], false, true, WildcardMode::ComponentScoped),
            (
                &["**/*.{c,h}"],
                false,
                false,
                WildcardMode::SeparatorCrossing,
            ),
            (
                &["**/*.c", "src/**/*.h"],
                false,
                false,
                WildcardMode::ComponentScoped,
            ),
            (
                &["homeassistant/**/*.py"],
                false,
                false,
                WildcardMode::ComponentScoped,
            ),
            (
                &["homeassistant/**/*.py"],
                true,
                false,
                WildcardMode::ComponentScoped,
            ),
            (
                &["homeassistant/**/*.py"],
                false,
                true,
                WildcardMode::ComponentScoped,
            ),
            (
                &["packages/react/**/*.{js,ts,tsx}"],
                false,
                false,
                WildcardMode::ComponentScoped,
            ),
            (
                &["packages/react/**/*.{js,ts,tsx}"],
                true,
                false,
                WildcardMode::ComponentScoped,
            ),
            (&["**/*.d.ts"], false, false, WildcardMode::ComponentScoped),
            (&["**/*.c/"], false, false, WildcardMode::ComponentScoped),
            (&[], false, false, WildcardMode::ComponentScoped),
        ];
        for &(includes, match_hidden, case_insensitive, mode) in cases {
            for threads in [1, 4] {
                let mut walker = Walker::new(&fixture.root)
                    .threads(threads)
                    .match_hidden(match_hidden)
                    .wildcard_mode(mode)
                    .options(WalkOptions::default().files_only(true).sort(true));
                for pattern in includes {
                    walker = walker.include(pattern).expect("valid include");
                }
                if case_insensitive {
                    walker = walker.case_insensitive(true).expect("valid case mode");
                }
                let collected: Vec<PathBuf> = walker
                    .clone()
                    .collect()
                    .expect("collect succeeds")
                    .entries()
                    .iter()
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect();
                // Independently verify every file against `ferralk_glob::Pattern`
                // directly so the exact-extension fast path is checked against
                // the full glob matcher rather than only against itself.
                let pattern_options = PatternOptions::walker()
                    .match_hidden(match_hidden)
                    .case_insensitive(case_insensitive);
                let compiled: Vec<(Pattern, bool)> = includes
                    .iter()
                    .map(|raw| {
                        let dirs_only = raw.ends_with('/');
                        let trimmed = raw.strip_suffix('/').unwrap_or(raw);
                        (
                            Pattern::compile(trimmed, pattern_options).expect("valid pattern"),
                            dirs_only,
                        )
                    })
                    .collect();
                let mut expected: Vec<PathBuf> = Walker::new(&fixture.root)
                    .threads(1)
                    .options(WalkOptions::default().files_only(true).sort(true))
                    .collect()
                    .expect("unfiltered walk succeeds")
                    .entries()
                    .iter()
                    .filter(|entry| {
                        if compiled.is_empty() {
                            return true;
                        }
                        let rel = entry.relative_path().as_os_str().as_encoded_bytes();
                        compiled.iter().any(|(pattern, dirs_only)| {
                            if *dirs_only {
                                return false;
                            }
                            match mode {
                                WildcardMode::ComponentScoped => pattern.is_match_glob_path(rel),
                                WildcardMode::SeparatorCrossing => {
                                    pattern.is_match_crossing_path(rel)
                                }
                            }
                        })
                    })
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect();
                expected.sort();
                assert_eq!(
                    collected, expected,
                    "fast-path mismatch vs full glob matcher for includes={includes:?} \
                     match_hidden={match_hidden} case_insensitive={case_insensitive} \
                     mode={mode:?} threads={threads}"
                );
                let visited: Vec<PathBuf> = walker
                    .visit(|_| Verdict::Keep)
                    .expect("visit succeeds")
                    .entries()
                    .iter()
                    .map(|entry| entry.relative_path().to_path_buf())
                    .collect();
                assert_eq!(
                    collected, visited,
                    "mismatch for includes={includes:?} match_hidden={match_hidden} \
                     case_insensitive={case_insensitive} mode={mode:?} threads={threads}"
                );
            }
        }
    }
}
