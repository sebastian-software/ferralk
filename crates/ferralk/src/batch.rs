//! Arena-backed walk results whose entries borrow directly from per-worker
//! path chunks without per-entry reference counting or shard merging.

use std::{ffi::OsStr, fmt, fs, iter::FusedIterator, path::Path, sync::Arc};

#[cfg(unix)]
use crate::{OVERFLOW_CHUNK_INDEX, PENDING_FLAG_DIR, PENDING_FLAG_SYMLINK, PendingEntry};
use crate::{SharedRoot, WalkEntry, WalkEntryKind, WalkError, Walker, path_from};

/// One worker's accumulated entries moved directly into a [`WalkBatch`].
#[cfg(unix)]
#[derive(Default)]
pub(crate) struct BatchShard {
    pub(crate) chunks: Vec<(usize, Vec<u8>)>,
    pub(crate) segments: Vec<Vec<PendingEntry>>,
    pub(crate) overflow: Vec<WalkEntry>,
    pub(crate) len: usize,
}

/// One worker's accumulated entries moved directly into a [`WalkBatch`].
#[cfg(not(unix))]
#[derive(Default)]
pub(crate) struct BatchShard {
    pub(crate) entries: Vec<WalkEntry>,
}

impl BatchShard {
    #[inline]
    pub(crate) fn len(&self) -> usize {
        #[cfg(unix)]
        {
            self.len
        }
        #[cfg(not(unix))]
        {
            self.entries.len()
        }
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Compact coordinate identifying one entry inside [`WalkBatch::shards`] when
/// [`WalkOptions::sort`](crate::WalkOptions::sort) is enabled.
#[cfg(unix)]
#[derive(Clone, Copy)]
pub(crate) struct BatchIndex {
    shard: u16,
    record: u16,
    segment: u32,
}

/// Compact coordinate identifying one entry inside [`WalkBatch::shards`] when
/// [`WalkOptions::sort`](crate::WalkOptions::sort) is enabled.
#[cfg(not(unix))]
#[derive(Clone, Copy)]
pub(crate) struct BatchIndex {
    shard: u16,
    entry: usize,
}

#[cfg(unix)]
#[derive(Clone, Copy)]
enum EntryRefInner<'a> {
    Chunked {
        root: &'a Arc<SharedRoot>,
        bytes: &'a [u8],
        depth: u32,
        is_dir: bool,
        is_symlink: bool,
    },
    Owned(&'a WalkEntry),
}

#[cfg(not(unix))]
#[derive(Clone, Copy)]
enum EntryRefInner<'a> {
    Owned(&'a WalkEntry),
}

/// Borrowed view of one matching filesystem entry stored inside a
/// [`WalkBatch`].
///
/// Unlike [`WalkEntry`], a `WalkEntryRef` carries no per-entry reference count
/// or heap allocation; its path slices borrow straight from the batch's
/// internal byte chunks. Call [`WalkEntryRef::to_owned`] to detach an
/// individual entry as a standalone [`WalkEntry`].
#[derive(Clone, Copy)]
pub struct WalkEntryRef<'a> {
    inner: EntryRefInner<'a>,
}

impl fmt::Debug for WalkEntryRef<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WalkEntryRef")
            .field("path", &self.path())
            .field("root", self.shared_root())
            .field("is_dir", &self.is_dir())
            .field("is_symlink", &self.is_symlink())
            .field("depth", &self.depth())
            .field("metadata", &self.metadata())
            .finish()
    }
}

impl<'a> WalkEntryRef<'a> {
    #[cfg(unix)]
    #[inline]
    fn from_chunked(
        root: &'a Arc<SharedRoot>,
        bytes: &'a [u8],
        depth: u32,
        is_dir: bool,
        is_symlink: bool,
    ) -> Self {
        Self {
            inner: EntryRefInner::Chunked {
                root,
                bytes,
                depth,
                is_dir,
                is_symlink,
            },
        }
    }

    #[inline]
    fn from_owned(entry: &'a WalkEntry) -> Self {
        Self {
            inner: EntryRefInner::Owned(entry),
        }
    }

    #[inline]
    pub(crate) fn shared_root(&self) -> &'a Arc<SharedRoot> {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { root, .. } => root,
            EntryRefInner::Owned(entry) => entry.shared_root(),
        }
    }

    /// Absolute or caller-relative path preserved from the walker.
    #[must_use]
    #[inline]
    pub fn path(&self) -> &'a Path {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { bytes, .. } => {
                use std::os::unix::ffi::OsStrExt;
                Path::new(OsStr::from_bytes(bytes))
            }
            EntryRefInner::Owned(entry) => entry.path(),
        }
    }

    /// Encoded bytes of [`Self::path`], ready for byte-first matchers.
    #[must_use]
    #[inline]
    pub fn path_bytes(&self) -> &'a [u8] {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { bytes, .. } => bytes,
            EntryRefInner::Owned(entry) => entry.path_bytes(),
        }
    }

    /// The walk root this entry was found under, exactly as it was given to
    /// [`Walker::new`] or [`Walker::add_root`].
    #[must_use]
    #[inline]
    pub fn root(&self) -> &'a Path {
        &self.shared_root().path
    }

    /// The part of [`path`](Self::path) below [`root`](Self::root): the
    /// spelling the walk matched its include and exclude patterns against.
    #[must_use]
    #[inline]
    pub fn relative_path(&self) -> &'a Path {
        path_from(self.path(), self.shared_root().relative_start)
    }

    /// Native basename of this entry, when the path has a final component.
    #[must_use]
    #[inline]
    pub fn basename(&self) -> Option<&'a OsStr> {
        self.path().file_name()
    }

    /// Whether this entry is a directory according to the selected backend.
    #[must_use]
    #[inline]
    pub const fn is_dir(&self) -> bool {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { is_dir, .. } => is_dir,
            EntryRefInner::Owned(entry) => entry.is_dir(),
        }
    }

    /// Whether this entry was observed as a symbolic link.
    #[must_use]
    #[inline]
    pub const fn is_symlink(&self) -> bool {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { is_symlink, .. } => is_symlink,
            EntryRefInner::Owned(entry) => entry.is_symlink(),
        }
    }

    /// Filesystem kind observed for this entry.
    #[must_use]
    #[inline]
    pub const fn kind(&self) -> WalkEntryKind {
        if self.is_symlink() {
            WalkEntryKind::Symlink
        } else if self.is_dir() {
            WalkEntryKind::Directory
        } else {
            WalkEntryKind::File
        }
    }

    /// Number of path components between the walk root and this entry.
    #[must_use]
    #[inline]
    pub const fn depth(&self) -> usize {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { depth, .. } => depth as usize,
            EntryRefInner::Owned(entry) => entry.depth(),
        }
    }

    /// Metadata collected when [`WalkOptions::metadata`](crate::WalkOptions::metadata)
    /// is enabled.
    #[must_use]
    #[inline]
    pub fn metadata(&self) -> Option<&'a fs::Metadata> {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked { .. } => None,
            EntryRefInner::Owned(entry) => entry.metadata(),
        }
    }

    /// Detaches this entry into a standalone owned [`WalkEntry`].
    #[must_use]
    pub fn to_owned(&self) -> WalkEntry {
        match self.inner {
            #[cfg(unix)]
            EntryRefInner::Chunked {
                root,
                depth,
                is_dir,
                is_symlink,
                ..
            } => WalkEntry::from_owned(
                self.path().to_path_buf(),
                Arc::clone(root),
                is_dir,
                is_symlink,
                depth as usize,
                None,
            ),
            EntryRefInner::Owned(entry) => entry.clone(),
        }
    }
}

/// Completed walk output whose entries live in batch-owned path chunks rather
/// than individually reference-counted [`WalkEntry`] values.
///
/// Returned by [`Walker::collect_batch`] and
/// [`WalkPool::collect_batch`](crate::WalkPool::collect_batch). Retaining the
/// raw per-worker byte chunks directly eliminates per-entry `Arc` cloning and
/// dropping, entry materialization, and post-walk shard merging. Iterate over
/// borrowed [`WalkEntryRef`] views with [`WalkBatch::entries`] or
/// `for entry in &batch`.
pub struct WalkBatch {
    #[cfg(unix)]
    roots: Vec<Arc<SharedRoot>>,
    shards: Vec<BatchShard>,
    sorted: Option<Vec<BatchIndex>>,
    len: usize,
    errors: Vec<WalkError>,
    cancelled: bool,
}

impl fmt::Debug for WalkBatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WalkBatch")
            .field("len", &self.len)
            .field("errors", &self.errors)
            .field("cancelled", &self.cancelled)
            .finish()
    }
}

impl WalkBatch {
    pub(crate) fn empty(cancelled: bool) -> Self {
        Self {
            #[cfg(unix)]
            roots: Vec::new(),
            shards: Vec::new(),
            sorted: None,
            len: 0,
            errors: Vec::new(),
            cancelled,
        }
    }

    pub(crate) fn from_shards(
        walker: &Walker,
        mut shards: Vec<BatchShard>,
        errors: Vec<WalkError>,
        cancelled: bool,
    ) -> Self {
        shards.retain(|shard| !shard.is_empty());
        let len: usize = shards.iter().map(BatchShard::len).sum();
        #[cfg(unix)]
        let roots = walker
            .roots
            .iter()
            .map(|plan| Arc::clone(&plan.shared))
            .collect();
        let mut batch = Self {
            #[cfg(unix)]
            roots,
            shards,
            sorted: None,
            len,
            errors,
            cancelled,
        };
        if walker.options.sort && len > 1 {
            let mut indices = batch.build_indices();
            crate::sort_order::sort_batch_indices(walker, &batch, &mut indices);
            batch.sorted = Some(indices);
        }
        batch
    }

    fn build_indices(&self) -> Vec<BatchIndex> {
        let mut indices = Vec::with_capacity(self.len);
        #[cfg(unix)]
        for (shard_idx, shard) in self.shards.iter().enumerate() {
            let shard_idx = shard_idx as u16;
            for (seg_idx, segment) in shard.segments.iter().enumerate() {
                let seg_idx = seg_idx as u32;
                for rec_idx in 0..segment.len() {
                    indices.push(BatchIndex {
                        shard: shard_idx,
                        record: rec_idx as u16,
                        segment: seg_idx,
                    });
                }
            }
        }
        #[cfg(not(unix))]
        for (shard_idx, shard) in self.shards.iter().enumerate() {
            let shard_idx = shard_idx as u16;
            for entry_idx in 0..shard.entries.len() {
                indices.push(BatchIndex {
                    shard: shard_idx,
                    entry: entry_idx,
                });
            }
        }
        indices
    }

    #[inline]
    pub(crate) fn entry_at(&self, index: BatchIndex) -> WalkEntryRef<'_> {
        #[cfg(unix)]
        {
            let shard = &self.shards[usize::from(index.shard)];
            let record = shard.segments[index.segment as usize][usize::from(index.record)];
            self.resolve_record(shard, record)
        }
        #[cfg(not(unix))]
        {
            let shard = &self.shards[usize::from(index.shard)];
            WalkEntryRef::from_owned(&shard.entries[index.entry])
        }
    }

    #[cfg(unix)]
    #[inline]
    fn resolve_record<'a>(
        &'a self,
        shard: &'a BatchShard,
        record: PendingEntry,
    ) -> WalkEntryRef<'a> {
        if record.chunk_index == OVERFLOW_CHUNK_INDEX {
            WalkEntryRef::from_owned(&shard.overflow[record.start as usize])
        } else {
            let (root_index, chunk_bytes) = &shard.chunks[record.chunk_index as usize];
            let start = record.start as usize;
            let bytes = &chunk_bytes[start..start + usize::from(record.len)];
            WalkEntryRef::from_chunked(
                &self.roots[*root_index],
                bytes,
                u32::from(record.depth),
                record.flags & PENDING_FLAG_DIR != 0,
                record.flags & PENDING_FLAG_SYMLINK != 0,
            )
        }
    }

    /// Number of matching entries in this batch.
    #[must_use]
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Whether this batch holds zero matching entries.
    #[must_use]
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Iterates over every matching entry as a borrowed [`WalkEntryRef`].
    #[must_use]
    pub fn entries(&self) -> WalkBatchIter<'_> {
        match &self.sorted {
            Some(indices) => WalkBatchIter {
                inner: BatchIterInner::Sorted {
                    batch: self,
                    indices: indices.iter(),
                },
            },
            None => WalkBatchIter {
                inner: BatchIterInner::Unsorted {
                    batch: self,
                    shard: 0,
                    #[cfg(unix)]
                    segment: 0,
                    #[cfg(unix)]
                    record: 0,
                    #[cfg(not(unix))]
                    entry: 0,
                    remaining: self.len,
                },
            },
        }
    }

    /// Recoverable errors collected during the walk under
    /// [`ErrorPolicy::Collect`](crate::ErrorPolicy::Collect) or root-open
    /// errors under [`ErrorPolicy::Skip`](crate::ErrorPolicy::Skip).
    #[must_use]
    #[inline]
    pub fn errors(&self) -> &[WalkError] {
        &self.errors
    }

    /// Whether traversal ended early because the
    /// [`CancellationToken`](crate::CancellationToken) was triggered.
    #[must_use]
    #[inline]
    pub const fn was_cancelled(&self) -> bool {
        self.cancelled
    }
}

impl<'a> IntoIterator for &'a WalkBatch {
    type Item = WalkEntryRef<'a>;
    type IntoIter = WalkBatchIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries()
    }
}

#[derive(Clone)]
enum BatchIterInner<'a> {
    Sorted {
        batch: &'a WalkBatch,
        indices: std::slice::Iter<'a, BatchIndex>,
    },
    Unsorted {
        batch: &'a WalkBatch,
        shard: usize,
        #[cfg(unix)]
        segment: usize,
        #[cfg(unix)]
        record: usize,
        #[cfg(not(unix))]
        entry: usize,
        remaining: usize,
    },
}

/// Iterator over borrowed [`WalkEntryRef`] views from a [`WalkBatch`].
#[derive(Clone)]
pub struct WalkBatchIter<'a> {
    inner: BatchIterInner<'a>,
}

impl fmt::Debug for WalkBatchIter<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WalkBatchIter")
            .field("remaining", &self.len())
            .finish()
    }
}

impl<'a> Iterator for WalkBatchIter<'a> {
    type Item = WalkEntryRef<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            BatchIterInner::Sorted { batch, indices } => {
                indices.next().map(|&index| batch.entry_at(index))
            }
            #[cfg(unix)]
            BatchIterInner::Unsorted {
                batch,
                shard,
                segment,
                record,
                remaining,
            } => {
                if *remaining == 0 {
                    return None;
                }
                loop {
                    let current_shard = batch.shards.get(*shard)?;
                    if let Some(current_segment) = current_shard.segments.get(*segment) {
                        if let Some(&entry_record) = current_segment.get(*record) {
                            *record += 1;
                            *remaining -= 1;
                            return Some(batch.resolve_record(current_shard, entry_record));
                        }
                        *segment += 1;
                        *record = 0;
                    } else {
                        *shard += 1;
                        *segment = 0;
                        *record = 0;
                    }
                }
            }
            #[cfg(not(unix))]
            BatchIterInner::Unsorted {
                batch,
                shard,
                entry,
                remaining,
            } => {
                if *remaining == 0 {
                    return None;
                }
                loop {
                    let current_shard = batch.shards.get(*shard)?;
                    if let Some(item) = current_shard.entries.get(*entry) {
                        *entry += 1;
                        *remaining -= 1;
                        return Some(WalkEntryRef::from_owned(item));
                    }
                    *shard += 1;
                    *entry = 0;
                }
            }
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for WalkBatchIter<'_> {
    #[inline]
    fn len(&self) -> usize {
        match &self.inner {
            BatchIterInner::Sorted { indices, .. } => indices.len(),
            BatchIterInner::Unsorted { remaining, .. } => *remaining,
        }
    }
}

impl FusedIterator for WalkBatchIter<'_> {}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        sync::atomic::{AtomicUsize, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    use crate::{CancellationToken, ErrorPolicy, WalkEntryKind, WalkOptions, Walker};

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> Self {
            let root = loop {
                let candidate = std::env::temp_dir().join(format!(
                    "ferralk-batch-{tag}-{}-{}-{}",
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
    fn collect_batch_matches_collect_across_modes_roots_and_metadata() {
        let tree_a = TempTree::new("parity-a");
        let tree_b = TempTree::new("parity-b");
        for dir in 0..12 {
            let sub = tree_a.root.join(format!("dir-{dir:02}"));
            fs::create_dir_all(&sub).expect("create dir");
            for file in 0..24 {
                fs::write(sub.join(format!("file-{file:02}.rs")), b"rs").expect("write rs");
                fs::write(sub.join(format!("note-{file:02}.txt")), b"txt").expect("write txt");
            }
        }
        fs::create_dir_all(tree_b.root.join("extra")).expect("create extra");
        fs::write(tree_b.root.join("extra/mod.rs"), b"mod").expect("write mod");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            tree_a.root.join("dir-00/file-00.rs"),
            tree_a.root.join("dir-00/link.rs"),
        )
        .expect("create symlink");

        for threads in [1, 4] {
            for sort in [false, true] {
                for metadata in [false, true] {
                    let walker = Walker::new(&tree_a.root)
                        .add_root(&tree_b.root)
                        .expect("second root")
                        .threads(threads)
                        .include("**/*.rs")
                        .expect("valid include")
                        .options(WalkOptions::default().sort(sort).metadata(metadata));

                    let expected = walker.clone().collect().expect("collect succeeds");
                    let batch = walker.collect_batch().expect("collect_batch succeeds");
                    assert_eq!(batch.len(), expected.entries().len());
                    assert!(!batch.is_empty());
                    assert_eq!(batch.errors().len(), expected.errors().len());
                    assert_eq!(batch.was_cancelled(), expected.was_cancelled());
                    assert!(format!("{batch:?}").contains("WalkBatch"));

                    let mut iter = batch.entries();
                    assert_eq!(iter.len(), batch.len());
                    assert_eq!(iter.size_hint(), (batch.len(), Some(batch.len())));
                    assert!(format!("{iter:?}").contains("WalkBatchIter"));
                    let cloned_iter = iter.clone();
                    assert_eq!(cloned_iter.count(), batch.len());

                    let mut actual_paths: Vec<(
                        PathBuf,
                        PathBuf,
                        PathBuf,
                        usize,
                        WalkEntryKind,
                        bool,
                    )> = Vec::with_capacity(batch.len());
                    for entry in &mut iter {
                        assert_eq!(
                            entry.path_bytes(),
                            entry.path().as_os_str().as_encoded_bytes()
                        );
                        assert_eq!(entry.basename(), entry.path().file_name());
                        assert_eq!(entry.metadata().is_some(), metadata);
                        let owned = entry.to_owned();
                        assert_eq!(owned.path(), entry.path());
                        assert_eq!(owned.root(), entry.root());
                        assert_eq!(owned.relative_path(), entry.relative_path());
                        assert_eq!(owned.depth(), entry.depth());
                        assert_eq!(owned.kind(), entry.kind());
                        assert_eq!(owned.is_dir(), entry.is_dir());
                        assert_eq!(owned.is_symlink(), entry.is_symlink());
                        assert_eq!(owned.metadata().is_some(), metadata);
                        assert!(format!("{entry:?}").contains("WalkEntryRef"));
                        actual_paths.push((
                            entry.path().to_path_buf(),
                            entry.root().to_path_buf(),
                            entry.relative_path().to_path_buf(),
                            entry.depth(),
                            entry.kind(),
                            entry.is_symlink(),
                        ));
                    }
                    assert_eq!(iter.len(), 0);
                    assert!(iter.next().is_none());
                    assert!(iter.next().is_none());

                    let mut expected_paths: Vec<_> = expected
                        .entries()
                        .iter()
                        .map(|entry| {
                            (
                                entry.path().to_path_buf(),
                                entry.root().to_path_buf(),
                                entry.relative_path().to_path_buf(),
                                entry.depth(),
                                entry.kind(),
                                entry.is_symlink(),
                            )
                        })
                        .collect();
                    if !sort {
                        actual_paths.sort_by(|a, b| a.0.cmp(&b.0));
                        expected_paths.sort_by(|a, b| a.0.cmp(&b.0));
                    }
                    assert_eq!(
                        actual_paths, expected_paths,
                        "mismatch for threads={threads} sort={sort} metadata={metadata}"
                    );
                }
            }
        }
    }

    #[test]
    fn collect_batch_handles_directories_empty_cancellation_and_errors() {
        let tree = TempTree::new("edge");
        fs::create_dir_all(tree.root.join("sub")).expect("create sub");
        fs::write(tree.root.join("sub/file.txt"), b"x").expect("write file");

        let batch = Walker::new(&tree.root)
            .threads(1)
            .options(WalkOptions::default().sort(true))
            .collect_batch()
            .expect("collect_batch succeeds");
        let kinds: Vec<(PathBuf, WalkEntryKind)> = (&batch)
            .into_iter()
            .map(|entry| (entry.relative_path().to_path_buf(), entry.kind()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (PathBuf::from("sub"), WalkEntryKind::Directory),
                (PathBuf::from("sub/file.txt"), WalkEntryKind::File),
            ]
        );

        let token = CancellationToken::default();
        token.cancel();
        let cancelled = Walker::new(&tree.root)
            .threads(4)
            .cancellation(token)
            .collect_batch()
            .expect("cancelled batch returns Ok");
        assert!(cancelled.is_empty());
        assert!(cancelled.was_cancelled());

        let missing = tree.root.join("does-not-exist");
        let collected = Walker::new(&missing)
            .threads(4)
            .error_policy(ErrorPolicy::Collect)
            .collect_batch()
            .expect("collect policy returns Ok");
        assert!(collected.is_empty());
        assert_eq!(collected.errors().len(), 1);
        assert_eq!(collected.errors()[0].path(), Path::new(&missing));

        let aborted = Walker::new(&missing)
            .threads(4)
            .error_policy(ErrorPolicy::Abort)
            .collect_batch();
        assert!(aborted.is_err());
    }
}
