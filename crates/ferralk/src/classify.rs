//! The one entry-classification pipeline behind all three walk frontends.
//!
//! Serial `collect`, `stream` and parallel `collect` differ in how they
//! schedule directories, report errors and deliver entries. What an entry
//! *means* - filtered away, traversed into, emitted - is decided here, once,
//! so the frontends cannot drift apart on it again.
//!
//! Filters run before any `stat`: an entry that no pattern will emit costs no
//! filesystem call, and therefore also produces no error for the walk to
//! report. The only stat that runs earlier is the symlink resolution, because
//! whether a link points at a directory is itself an input to the filters.
//!
//! Nothing here owns a path. The entry's path lives in the scratch buffer the
//! frontend keeps for the directory it is reading, and is copied out only
//! where something has to keep it: a queued subdirectory, a reported error, or
//! an entry that survived every filter — and, for a visited walk, the visitor.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(not(windows))]
use super::glob_bytes;
use super::{
    AncestorChain, DirectoryBackend, DirectoryOpen, ListedEntry, Listing, SharedRoot, WalkEntry,
    WalkOperation, Walker,
    gitignore::{IgnoreReadError, IgnoreScope, IgnoreScratch},
    should_skip_git_directory,
};

/// What a frontend has to do with one directory entry.
pub(crate) enum EntryAction {
    /// The entry is filtered away: nothing to traverse, nothing to emit.
    Skip,
    /// Traverse into this directory; the directory itself is not emitted.
    Descend(DirectoryTask),
    /// Emit this entry; there is nothing to traverse into.
    Emit(EmittedEntry),
    /// Traverse into this directory and emit it as well.
    DescendAndEmit(EmittedEntry, DirectoryTask),
    /// A filesystem call failed. The error policy, which each frontend applies
    /// its own way, decides what happens next. A directory that was already
    /// cleared for traversal is still reported, so a failed stat cannot
    /// silently prune a subtree.
    Failed {
        failure: EntryFailure,
        descend: Option<DirectoryTask>,
    },
}

/// An entry that passed every filter, minus its path.
///
/// The path is still in the frontend's scratch buffer when this is returned.
/// Keeping it there is the point: a visited walk copies it only once the
/// visitor has said `Keep`, so a `Verdict::Skip` costs no allocation.
pub(crate) struct EmittedEntry {
    pub(crate) is_dir: bool,
    pub(crate) is_symlink: bool,
    pub(crate) depth: usize,
    /// Boxed for the same reason [`WalkEntry`] boxes it: the inline `stat`
    /// struct dominated both this type and [`EntryAction`], which is returned
    /// by value from `classify_entry` for every entry the walk classifies -
    /// including the ones it drops.
    pub(crate) metadata: Option<Box<fs::Metadata>>,
    /// Index of the walk root this entry was found under. Keeping the plain
    /// index here avoids cloning the shared `Arc<SharedRoot>` on every match
    /// when a collecting frontend stores entries in per-worker chunks.
    pub(crate) root: usize,
}

impl EmittedEntry {
    /// Completes the entry with the path and shared root the frontend
    /// materialized for it.
    pub(crate) fn with_path(self, path: PathBuf, root: Arc<SharedRoot>) -> WalkEntry {
        WalkEntry::from_owned(
            path,
            root,
            self.is_dir,
            self.is_symlink,
            self.depth,
            self.metadata,
        )
    }
}

/// A directory the walk still has to visit, carrying the ignore state it
/// inherits. Its own ignore files join the chain when the walk enters it, which
/// happens exactly once per directory and therefore exactly once per walk.
#[derive(Debug)]
pub(crate) struct DirectoryTask {
    pub(crate) path: PathBuf,
    /// Backend-specific capability for opening this directory without
    /// resolving its complete path again. Empty on backends that do not expose
    /// one.
    pub(crate) open: DirectoryOpen,
    /// Which of the walk's roots this directory sits under. Carried down the
    /// tree rather than rediscovered, because it selects the patterns and the
    /// root-relative offset that apply here.
    pub(crate) root: usize,
    /// The directories between this task's root and its parent while following
    /// symlinks. It detects loops without deduplicating sibling aliases.
    pub(crate) ancestors: AncestorChain,
    /// Components between the walk root and this directory. The walk counts
    /// them once, on the way down, instead of recounting the components of
    /// every entry's path.
    pub(crate) depth: usize,
    pub(crate) ignores: IgnoreScope,
}

/// An initial root directory together with any repository-level ignore errors
/// discovered while preparing its root [`IgnoreScope`].
///
/// Kept separate from [`DirectoryTask`] so every queued subdirectory does not
/// carry an empty `Vec<IgnoreReadError>` (24 bytes) inline in the work-stealing
/// deques.
#[derive(Debug)]
pub(crate) struct RootTask {
    pub(crate) task: DirectoryTask,
    pub(crate) ignore_errors: Vec<IgnoreReadError>,
}

/// Directory-specific state carried while one of its entries is classified.
pub(crate) struct TraversalContext<'a> {
    pub(crate) root: usize,
    pub(crate) ancestors: &'a AncestorChain,
    pub(crate) listing: &'a Listing,
    /// Reusable Windows-normalized bytes for both glob filters and gitignore.
    pub(crate) glob_bytes_scratch: &'a mut Vec<u8>,
    /// Reusable ignore evaluation buffers (discovery spelling, NFC
    /// precomposition, and ASCII case folding).
    pub(crate) ignore_scratch: &'a mut IgnoreScratch,
    /// The frontend already ran [`rejected_by_extension`] on this entry.
    pub(crate) extension_prefiltered: bool,
    /// Whether the parent directory's root-relative path already contains a
    /// hidden component (leading `.`). Computed once per directory instead of
    /// rescanning the full path for every entry.
    pub(crate) dir_has_hidden: bool,
    /// Whether this directory lies inside the single literal prefix of an exact
    /// `[<prefix>/]**/*.<ext>` include set under `WildcardMode::ComponentScoped`.
    pub(crate) exact_recursive_dir: bool,
}

/// Whether `entry` is a file that no include's extension can accept.
///
/// A file's extension is the end of its name, so this needs neither the
/// entry's path nor any other filter: every other check could only skip such
/// a file too, and none of them has a side effect. The frontends ask before
/// they assemble the entry's path, which most entries of an extension-only
/// query never need. A followed link is not known to be a file until it is
/// resolved, so it is left to [`classify_entry`].
///
/// A reader that already applied the root's filter to `listing` answered the
/// question for every plain file it kept, so those are not asked twice.
pub(crate) fn rejected_by_extension(
    walker: &Walker,
    root: usize,
    listing: &Listing,
    entry: ListedEntry<'_>,
) -> bool {
    !entry.is_dir()
        && !(entry.is_symlink() && walker.options.follow_symlinks)
        && !listing.admitted_by_reader(entry)
        && !walker.may_include_file(root, entry.name().as_encoded_bytes())
}

/// A filesystem call that failed while classifying one entry.
pub(crate) struct EntryFailure {
    pub(crate) operation: WalkOperation,
    pub(crate) path: PathBuf,
    pub(crate) source: std::io::Error,
}

/// Whether the configured kind filters (`files_only` / `directories_only`)
/// accept an entry with resolved kind `kind_is_dir`.
///
/// `kind_is_dir` is what the kind filters count this entry as: a directory, a
/// file, or - only ever for a symlink with no reachable target - neither. It
/// is what the listing observed unless
/// [`WalkOptions::resolve_symlink_kind`](crate::WalkOptions::resolve_symlink_kind)
/// asked for the target's kind instead.
fn matches_kind_filter(walker: &Walker, kind_is_dir: Option<bool>) -> bool {
    if walker.options.directories_only && kind_is_dir != Some(true) {
        return false;
    }
    if walker.options.files_only && kind_is_dir != Some(false) {
        return false;
    }
    true
}

/// Whether the walk's include patterns accept this entry.
///
/// Traversal and emission are separate questions: a directory can be walked
/// into without being emitted, and the other way round. `is_dir` is always the
/// kind observed for matching (unresolved symlinks stay non-directories even
/// under [`WalkOptions::resolve_symlink_kind`](crate::WalkOptions::resolve_symlink_kind)).
fn matches_includes(walker: &Walker, root: usize, is_dir: bool, bytes: &[u8]) -> bool {
    let includes = &walker.roots[root].includes;
    includes.is_empty()
        || includes
            .iter()
            .any(|pattern| pattern.matches(bytes, is_dir, walker.wildcard_mode))
}

/// Whether an exclude is strong enough to close a directory before it is
/// opened. Literal and directory-only matches need every include ruled out;
/// a `/**` covering exclude already rejects every descendant. Excludes cover
/// a leading period whatever `match_hidden` says, so that includes hidden
/// ones and leaves no include anything to re-admit.
fn exclude_proves_no_re_admission(
    walker: &Walker,
    root: usize,
    bytes: &[u8],
    excluded: bool,
    no_include_can_re_admit: bool,
) -> bool {
    (no_include_can_re_admit && excluded)
        || walker.roots[root]
            .excludes
            .iter()
            .any(|pattern| pattern.covers_subtree(bytes, walker.wildcard_mode))
}

/// Whether resolving a path-excluded link proves that it has no reachable
/// descendant for an include to re-admit.
fn excluded_link_has_no_reachable_target(error: &std::io::Error) -> bool {
    if matches!(
        error.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    ) {
        return true;
    }
    #[cfg(unix)]
    if error.raw_os_error() == Some(libc::ELOOP) {
        return true;
    }
    #[cfg(windows)]
    if error.raw_os_error() == Some(1921) {
        // ERROR_CANT_RESOLVE_FILENAME, which std maps to the still-unstable
        // ErrorKind::FilesystemLoop variant.
        return true;
    }
    false
}

/// Decides what one directory entry means for the walk.
///
/// `path` is the frontend's scratch buffer, already holding this entry's whole
/// path. `directory_depth` is how deep the directory holding the entry sits
/// below the walk root, so the entry itself is one deeper.
pub(crate) fn classify_entry<B: DirectoryBackend + ?Sized>(
    walker: &Walker,
    backend: &B,
    path: &Path,
    entry: ListedEntry<'_>,
    ignores: &IgnoreScope,
    directory_depth: usize,
    context: TraversalContext<'_>,
) -> EntryAction {
    #[cfg(windows)]
    if windows_normalizes_name(entry.name().as_encoded_bytes()) {
        return EntryAction::Skip;
    }
    let glob_bytes_scratch = context.glob_bytes_scratch;
    #[cfg(not(windows))]
    let _ = glob_bytes_scratch;
    let ignore_scratch = context.ignore_scratch;
    let plan = &walker.roots[context.root];
    let mut is_dir = entry.is_dir();
    let path_bytes = path.as_os_str().as_encoded_bytes();
    // Every walked path is its root with names pushed onto it, so the
    // root-relative part is a suffix at a fixed offset rather than something
    // `strip_prefix` has to rediscover component by component.
    #[cfg(not(windows))]
    let relative = &path_bytes[plan.relative_start.min(path_bytes.len())..];
    let depth = directory_depth + 1;
    if walker
        .options
        .max_depth
        .is_some_and(|max_depth| depth > max_depth)
    {
        return EntryAction::Skip;
    }
    #[cfg(windows)]
    super::glob_bytes_into(path_bytes, glob_bytes_scratch);
    #[cfg(not(windows))]
    let normalized_bytes = glob_bytes(relative);
    #[cfg(not(windows))]
    let bytes = normalized_bytes.as_ref();
    #[cfg(windows)]
    let bytes = &glob_bytes_scratch[plan.relative_start.min(glob_bytes_scratch.len())..];
    let followed_link = entry.is_symlink() && walker.options.follow_symlinks;
    if !context.extension_prefiltered
        && rejected_by_extension(walker, context.root, context.listing, entry)
    {
        return EntryAction::Skip;
    }
    if walker.options.skip_hidden
        && (context.dir_has_hidden || entry.name().as_encoded_bytes().first() == Some(&b'.'))
    {
        return EntryAction::Skip;
    }
    if should_skip_git_directory(walker, entry.name()) {
        return EntryAction::Skip;
    }
    if followed_link {
        // A path-only rule can reject a link without observing its target, as
        // it did before follow mode resolved directory links. Preserve that
        // shortcut: an excluded dangling link is not a metadata error. Rules
        // ending in `/` do need the target's kind, so resolve only after they
        // have had no say as an unresolved link.
        let excluded_as_link = plan
            .excludes
            .iter()
            .any(|pattern| pattern.matches(bytes, false, walker.wildcard_mode));
        #[cfg(windows)]
        let ignored_as_link = ignores.is_ignored_bytes(glob_bytes_scratch, false, ignore_scratch);
        #[cfg(not(windows))]
        let ignored_as_link = ignores.is_ignored(path, false, ignore_scratch);
        // Git ignores cannot be overridden by the walker's include patterns.
        // A plain exclude can: when one of those patterns may select a
        // descendant, resolve the link and let the regular directory path
        // decide whether to descend.
        let no_include_can_re_admit =
            plan.includes.is_empty() || !walker.may_descend_into(context.root, bytes);
        if ignored_as_link
            || exclude_proves_no_re_admission(
                walker,
                context.root,
                bytes,
                excluded_as_link,
                no_include_can_re_admit,
            )
        {
            return EntryAction::Skip;
        }

        // A followed link acts as its target for every remaining
        // directory-sensitive filter as well as for traversal.
        match backend.metadata(path) {
            Ok(metadata) => is_dir = metadata.is_dir(),
            // The unresolved path exclusion already answers a dangling link;
            // resolving it only served a possible descendant include. With no
            // reachable target there can be no such descendant, so keep the
            // shortcut's historical no-error behavior for dangling and looped
            // links.
            Err(source) if excluded_as_link && excluded_link_has_no_reachable_target(&source) => {
                return EntryAction::Skip;
            }
            Err(source) => {
                return EntryAction::Failed {
                    failure: EntryFailure {
                        operation: WalkOperation::Metadata,
                        path: path.to_path_buf(),
                        source,
                    },
                    descend: None,
                };
            }
        }
    }
    let excluded = plan
        .excludes
        .iter()
        .any(|pattern| pattern.matches(bytes, is_dir, walker.wildcard_mode));
    // A matching directory is not emitted, but its descendants may still be
    // selected by an include. Files have no descendants to re-admit.
    if excluded && !is_dir {
        return EntryAction::Skip;
    }
    #[cfg(windows)]
    let git_ignored = ignores.is_ignored_bytes(glob_bytes_scratch, is_dir, ignore_scratch);
    #[cfg(not(windows))]
    let git_ignored = ignores.is_ignored(path, is_dir, ignore_scratch);
    if git_ignored && !is_dir {
        return EntryAction::Skip;
    }
    if !is_dir && followed_link && !walker.may_include_file(context.root, bytes) {
        return EntryAction::Skip;
    }

    // An ignored directory is not entered, the way Git does not enter one:
    // its contents are ignored whatever the ignore files inside it say.
    let may_include_descendant = walker.may_descend_into(context.root, bytes);
    let no_include_can_re_admit = plan.includes.is_empty() || !may_include_descendant;
    let exclude_proves_no_re_admission = exclude_proves_no_re_admission(
        walker,
        context.root,
        bytes,
        excluded,
        no_include_can_re_admit,
    );
    let descend = is_dir
        && !git_ignored
        && !exclude_proves_no_re_admission
        && walker.may_descend_at(context.root, depth, bytes);
    if descend && followed_link && !walker.reserve_followed_link() {
        return EntryAction::Failed {
            descend: None,
            failure: EntryFailure {
                operation: WalkOperation::ReadDir,
                path: path.to_path_buf(),
                source: std::io::Error::other("walk exceeded its directory symlink descent limit"),
            },
        };
    }
    // What the kind filters count this entry as. A listing reports a symlink as
    // a symlink and nothing about its target, so left alone the filters read
    // every unfollowed symlink as a non-directory. Resolving costs one stat and
    // is therefore paid only for a symlink, only when exactly one kind filter
    // is on to ask the question, only when following has not already answered
    // it, and only after excludes, gitignore, and includes have cleared the
    // entry for emission.
    let emit = if excluded
        || git_ignored
        || (walker.options.files_only && walker.options.directories_only)
    {
        false
    } else if walker.options.resolve_symlink_kind
        && entry.is_symlink()
        && !walker.options.follow_symlinks
        && (walker.options.files_only || walker.options.directories_only)
    {
        if !matches_includes(walker, context.root, is_dir, bytes) {
            false
        } else {
            let kind_is_dir = match backend.metadata(path) {
                Ok(metadata) => Some(metadata.is_dir()),
                // A link with nothing reachable at the end of it (missing
                // target or a target traversing a non-directory) is neither a
                // file nor a directory. That is an answer, not a failure:
                // dangling links are ordinary, and reporting one per link would
                // flood the error channel and end an `Abort` walk over a build
                // artifact.
                Err(source)
                    if matches!(
                        source.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    None
                }
                // Anything else leaves the kind genuinely unknown, which the
                // error policy gets to decide about. The entry is dropped either
                // way, because neither filter can be answered for it.
                Err(source) => {
                    return EntryAction::Failed {
                        failure: EntryFailure {
                            operation: WalkOperation::Metadata,
                            path: path.to_path_buf(),
                            source,
                        },
                        // Nothing to traverse: a listing never reports a
                        // symlink as a directory, and this branch is only
                        // reached when the walk is not following symlinks, so
                        // `descend` is false.
                        descend: None,
                    };
                }
            };
            matches_kind_filter(walker, kind_is_dir)
        }
    } else {
        matches_kind_filter(walker, Some(is_dir))
            && if !is_dir
                && context.exact_recursive_dir
                && context.listing.admitted_by_reader(entry)
            {
                walker.match_hidden || !context.dir_has_hidden
            } else {
                matches_includes(walker, context.root, is_dir, bytes)
            }
    };

    // The rules a subtree inherits travel with it, so the frontends never
    // re-derive them. A queued directory outlives the scratch buffer, so this
    // is one of the few places that has to own a path.
    let task = || DirectoryTask {
        path: path.to_path_buf(),
        // A retained parent descriptor is safe only while every later
        // filesystem operation for this task stays on that descriptor-backed
        // identity. Ignore loading, cycle detection, and requested metadata
        // still use the public path, so those modes deliberately retain the
        // established full-path open instead of mixing two directory trees if
        // an ancestor is replaced between scheduling and execution.
        open: backend.child_directory_open(
            context.listing,
            entry.name(),
            walker.allows_descriptor_relative_descent(),
        ),
        depth,
        root: context.root,
        ancestors: context.ancestors.clone(),
        ignores: ignores.clone(),
    };
    if !emit {
        if descend {
            return EntryAction::Descend(task());
        }
        return EntryAction::Skip;
    }
    // Last, and only for an entry that is actually emitted.
    let metadata = if walker.options.metadata {
        match backend.symlink_metadata(path) {
            Ok(metadata) => Some(Box::new(metadata)),
            Err(source) => {
                return EntryAction::Failed {
                    descend: descend.then(task),
                    failure: EntryFailure {
                        operation: WalkOperation::SymlinkMetadata,
                        path: path.to_path_buf(),
                        source,
                    },
                };
            }
        }
    } else {
        None
    };
    let emitted = EmittedEntry {
        is_dir,
        is_symlink: entry.is_symlink(),
        depth,
        metadata,
        root: context.root,
    };
    if descend {
        EntryAction::DescendAndEmit(emitted, task())
    } else {
        EntryAction::Emit(emitted)
    }
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, size_of};

    use super::{DirectoryTask, RootTask};
    use crate::{
        AncestorChain, DirectoryOpen,
        gitignore::{IgnoreReadError, IgnoreScope},
    };

    #[test]
    fn directory_task_omits_root_only_ignore_errors_vec() {
        // Independent field-sum pin (rounded to struct alignment so 32-bit
        // targets with 8-byte-aligned `DirectoryOpen::Suspended((u64, u64))`
        // account for trailing padding): re-adding `Vec<IgnoreReadError>`
        // (3 words) or another unexpected field fails this check.
        let kept_fields = size_of::<std::path::PathBuf>()
            + size_of::<DirectoryOpen>()
            + size_of::<usize>()
            + size_of::<AncestorChain>()
            + size_of::<usize>()
            + size_of::<IgnoreScope>();
        let expected_size = kept_fields.next_multiple_of(align_of::<DirectoryTask>());
        assert_eq!(
            size_of::<DirectoryTask>(),
            expected_size,
            "DirectoryTask ({}) must hold only its kept traversal fields rounded to alignment ({expected_size})",
            size_of::<DirectoryTask>()
        );
        // Independent word-count ceiling on the portable build: PathBuf plus
        // root + depth (2 words), AncestorChain (1 word), and IgnoreScope (3
        // words) — 72 bytes on 64-bit Unix and 80 bytes on 64-bit Windows where
        // PathBuf is 4 words. Re-adding a 3-word Vec<IgnoreReadError> fails
        // this bound on every target.
        #[cfg(not(any(
            all(feature = "native-macos", target_os = "macos"),
            all(feature = "native-linux", target_os = "linux"),
        )))]
        {
            let budget = size_of::<std::path::PathBuf>() + 6 * size_of::<usize>();
            assert!(
                size_of::<DirectoryTask>() <= budget,
                "portable DirectoryTask ({}) exceeded PathBuf + 6-word budget ({budget})",
                size_of::<DirectoryTask>(),
            );
        }
        assert!(
            size_of::<RootTask>() - size_of::<DirectoryTask>() >= size_of::<Vec<IgnoreReadError>>(),
            "DirectoryTask ({}) must stay at least one Vec ({}) smaller than RootTask ({})",
            size_of::<DirectoryTask>(),
            size_of::<Vec<IgnoreReadError>>(),
            size_of::<RootTask>(),
        );
    }
}

/// Win32 may address another object when opening non-verbatim paths with these names.
#[cfg(windows)]
fn windows_normalizes_name(name: &[u8]) -> bool {
    if name.ends_with(b".") || name.ends_with(b" ") {
        return true;
    }
    let stem = name.split(|&byte| byte == b'.').next().unwrap_or(name);
    let stem = stem.trim_ascii_end();
    [b"CON".as_slice(), b"PRN", b"AUX", b"NUL"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || (stem.len() >= 4
            && (stem[..3].eq_ignore_ascii_case(b"COM") || stem[..3].eq_ignore_ascii_case(b"LPT"))
            && matches!(
                &stem[3..],
                [b'1'..=b'9'] | b"\xc2\xb9" | b"\xc2\xb2" | b"\xc2\xb3"
            ))
}
