#![forbid(unsafe_code)]
//! The walker comparison on real repositories instead of a generated tree.
//!
//! `walker_palamedes` measures a reconstruction whose shape we chose. This
//! bench takes the projects in `tools/bench/repos/repos.json` — the Linux
//! kernel, React and Home Assistant, each at a pinned release tag — so the
//! tree is one nobody here designed. `tools/bench/repos/fetch.sh` clones them
//! and removes hidden entries and symbolic links, the two places where the
//! libraries' defaults disagree on what counts. Every arm counts files only:
//! React has a snapshot directory named `page.spec.ts`.
//!
//! Each repository gets two queries: one that has to read every folder, and
//! one that names the folders it searches. Every arm runs once first and has
//! to return the same file count before any of them is timed.
//!
//! ```text
//! tools/bench/repos/fetch.sh target/bench-repos
//! FERRALK_BENCH_REPOS=target/bench-repos cargo bench -p bench --bench walker_repos
//! FERRALK_BENCH_REPOS=target/bench-repos cargo bench -p bench --bench walker_repos --features zlob-oracle
//! ```
//!
//! Without `FERRALK_BENCH_REPOS` the bench measures nothing, so the ordinary
//! lanes never need the clones.

use std::{
    hint::black_box,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use criterion::{Criterion, criterion_group, criterion_main};
use ferralk::{WalkOptions, WalkPool, Walker};
use globset::{GlobSet, GlobSetBuilder};
use ignore::{WalkBuilder, WalkState, overrides::OverrideBuilder};
use jwalk::{Parallelism as JwalkParallelism, WalkDir as JwalkWalkDir};
use serde_json::Value;
use walkdir::WalkDir;

/// Threads for every parallel arm, as in `walker_palamedes`.
const THREADS: usize = 4;

const MANIFEST: &str = include_str!("../repos/repos.json");

struct Query {
    name: &'static str,
    pattern: String,
    roots: Vec<String>,
}

fn repositories(c: &mut Criterion) {
    let Some(directory) = std::env::var_os("FERRALK_BENCH_REPOS").map(PathBuf::from) else {
        println!("walker_repos: FERRALK_BENCH_REPOS is not set, nothing to measure");
        return;
    };
    let manifest: Value = serde_json::from_str(MANIFEST).expect("repos.json is valid JSON");
    let repositories = manifest["repositories"]
        .as_array()
        .expect("repos.json lists repositories");

    let mut group = c.benchmark_group("walker_repos");
    group
        .sample_size(10)
        .warm_up_time(Duration::from_secs(2))
        .measurement_time(Duration::from_secs(8));

    for repository in repositories {
        let name = repository["name"].as_str().expect("repository name");
        let root = directory.join(name);
        assert!(
            root.is_dir(),
            "{name} is missing under {}; run tools/bench/repos/fetch.sh first",
            directory.display()
        );
        let text = |key: &str| {
            repository[key]
                .as_str()
                .unwrap_or_else(|| panic!("{name}: {key} is missing"))
                .to_owned()
        };
        let roots = repository["scopedRoots"]
            .as_array()
            .expect("scoped roots")
            .iter()
            .map(|root| root.as_str().expect("scoped root").to_owned())
            .collect::<Vec<_>>();
        let queries = [
            Query {
                name: "unscoped",
                pattern: text("unscoped"),
                roots: Vec::new(),
            },
            Query {
                name: "scoped",
                pattern: text("scoped"),
                roots,
            },
        ];
        let files = WalkDir::new(&root)
            .into_iter()
            .filter(|entry| {
                entry
                    .as_ref()
                    .is_ok_and(|entry| entry.file_type().is_file())
            })
            .count();
        println!("walker_repos {name}: {files} files");

        let pool = WalkPool::new(THREADS);
        for query in &queries {
            let pattern = query.pattern.as_str();
            let set = globset(pattern);
            let found = ferralk_batch(&root, pattern, THREADS);
            let agree = |arm: &str, count: usize| {
                assert_eq!(
                    count, found,
                    "{name} {}: {arm} disagrees with ferralk",
                    query.name
                );
            };
            agree(
                "ferralk pool batch",
                ferralk_pool_batch(&pool, &root, pattern, THREADS),
            );
            agree("ferralk collect", ferralk_walk(&root, pattern, THREADS));
            agree("ferralk serial", ferralk_batch(&root, pattern, 1));
            agree("walkdir + globset", walkdir_globset(&root, &set));
            agree("jwalk + globset", jwalk_globset(&root, &set));
            agree("ignore overrides", ignore_parallel(&root, pattern, &[]));
            agree("glob", glob_serial(&root, pattern));
            if !query.roots.is_empty() {
                agree(
                    "hand-pruned ignore",
                    ignore_parallel(&root, pattern, &query.roots),
                );
            }
            #[cfg(feature = "zlob-oracle")]
            agree("zlob", zlob_walk(&root, pattern, THREADS));
            println!(
                "walker_repos {name} {}: every arm found {found} files",
                query.name
            );

            let id = |arm: &str| format!("{name}/{}/{arm}", query.name);
            group.bench_function(id("ferralk_parallel"), |benchmark| {
                benchmark.iter(|| black_box(ferralk_batch(&root, pattern, THREADS)))
            });
            group.bench_function(id("ferralk_pool_parallel"), |benchmark| {
                benchmark.iter(|| black_box(ferralk_pool_batch(&pool, &root, pattern, THREADS)))
            });
            group.bench_function(id("ferralk_collect_parallel"), |benchmark| {
                benchmark.iter(|| black_box(ferralk_walk(&root, pattern, THREADS)))
            });
            group.bench_function(id("ferralk_serial"), |benchmark| {
                benchmark.iter(|| black_box(ferralk_batch(&root, pattern, 1)))
            });
            group.bench_function(id("walkdir_serial_globset"), |benchmark| {
                benchmark.iter(|| black_box(walkdir_globset(&root, &globset(pattern))))
            });
            group.bench_function(id("jwalk_parallel_globset"), |benchmark| {
                benchmark.iter(|| black_box(jwalk_globset(&root, &globset(pattern))))
            });
            group.bench_function(id("glob_serial"), |benchmark| {
                benchmark.iter(|| black_box(glob_serial(&root, pattern)))
            });
            group.bench_function(id("ignore_parallel_overrides"), |benchmark| {
                benchmark.iter(|| black_box(ignore_parallel(&root, pattern, &[])))
            });
            if !query.roots.is_empty() {
                group.bench_function(id("ignore_parallel_pruned"), |benchmark| {
                    benchmark.iter(|| black_box(ignore_parallel(&root, pattern, &query.roots)))
                });
            }
            #[cfg(feature = "zlob-oracle")]
            group.bench_function(id("zlob_parallel"), |benchmark| {
                benchmark.iter(|| black_box(zlob_walk(&root, pattern, THREADS)))
            });
        }
    }
    group.finish();
}

fn ferralk_batch(root: &Path, pattern: &str, threads: usize) -> usize {
    Walker::new(root)
        .threads(threads)
        .include(pattern)
        .expect("benchmark include is valid")
        .options(WalkOptions::default().files_only(true))
        .collect_batch()
        .expect("benchmark walk succeeds")
        .len()
}

fn ferralk_pool_batch(pool: &WalkPool, root: &Path, pattern: &str, threads: usize) -> usize {
    pool.collect_batch(
        Walker::new(root)
            .threads(threads)
            .include(pattern)
            .expect("benchmark include is valid")
            .options(WalkOptions::default().files_only(true)),
    )
    .expect("benchmark walk succeeds")
    .len()
}

fn ferralk_walk(root: &Path, pattern: &str, threads: usize) -> usize {
    Walker::new(root)
        .threads(threads)
        .include(pattern)
        .expect("benchmark include is valid")
        .options(WalkOptions::default().files_only(true))
        .collect()
        .expect("benchmark walk succeeds")
        .entries()
        .len()
}

/// Compiled inside the timed operation, as the other walkers compile theirs.
fn globset(pattern: &str) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    builder.add(
        globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .build()
            .expect("benchmark glob is valid"),
    );
    builder.build().expect("benchmark glob set builds")
}

fn relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root)
        .expect("entry belongs to the repository")
}

fn walkdir_globset(root: &Path, set: &GlobSet) -> usize {
    WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.expect("benchmark walk succeeds"))
        .filter(|entry| entry.file_type().is_file() && set.is_match(relative(root, entry.path())))
        .count()
}

fn jwalk_globset(root: &Path, set: &GlobSet) -> usize {
    JwalkWalkDir::new(root)
        .skip_hidden(false)
        .parallelism(JwalkParallelism::RayonNewPool(THREADS))
        .into_iter()
        .map(|entry| entry.expect("benchmark walk succeeds"))
        .filter(|entry| entry.file_type().is_file() && set.is_match(relative(root, &entry.path())))
        .count()
}

/// `ignore` with the pattern as an override. With `roots`, it also prunes by
/// hand: a directory is opened only when a named root is on its line of
/// descent, the `filter_entry` a caller has to write to get what ferralk reads
/// from the pattern.
fn ignore_parallel(root: &Path, pattern: &str, roots: &[String]) -> usize {
    let mut overrides = OverrideBuilder::new(root);
    overrides.add(pattern).expect("benchmark override is valid");
    let mut builder = WalkBuilder::new(root);
    builder
        .threads(THREADS)
        .standard_filters(false)
        .overrides(overrides.build().expect("benchmark override builds"));
    if !roots.is_empty() {
        let root = root.to_path_buf();
        let roots = roots
            .iter()
            .map(|named| root.join(named))
            .collect::<Vec<_>>();
        builder.filter_entry(move |entry| {
            if entry.file_type().is_some_and(|kind| !kind.is_dir()) {
                return true;
            }
            entry.path() == root
                || roots
                    .iter()
                    .any(|named| entry.path().starts_with(named) || named.starts_with(entry.path()))
        });
    }
    let matched = AtomicUsize::new(0);
    builder.build_parallel().run(|| {
        Box::new(|entry| {
            let entry = entry.expect("benchmark walk succeeds");
            if entry.file_type().is_some_and(|kind| kind.is_file()) {
                matched.fetch_add(1, Ordering::Relaxed);
            }
            WalkState::Continue
        })
    });
    matched.load(Ordering::Relaxed)
}

/// The rust-lang `glob` crate, as a caller uses it. It has no braces, so the
/// pattern is expanded into one walk per alternative first; the alternatives
/// here never overlap, so the counts add up. It also returns directories
/// whose names match, so each result is checked with `is_file`.
fn glob_serial(root: &Path, pattern: &str) -> usize {
    let options = glob::MatchOptions {
        case_sensitive: true,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    let prefix = glob::Pattern::escape(root.to_str().expect("benchmark root is UTF-8"));
    expand_braces(pattern)
        .iter()
        .map(|alternative| {
            glob::glob_with(&format!("{prefix}/{alternative}"), options)
                .expect("benchmark glob is valid")
                .map(|path| path.expect("benchmark walk succeeds"))
                .filter(|path| path.is_file())
                .count()
        })
        .sum()
}

/// Expands every `{a,b}` group, outermost first. The manifest's patterns
/// never nest braces.
fn expand_braces(pattern: &str) -> Vec<String> {
    let Some(open) = pattern.find('{') else {
        return vec![pattern.to_owned()];
    };
    let close = open
        + pattern[open..]
            .find('}')
            .expect("benchmark braces are closed");
    pattern[open + 1..close]
        .split(',')
        .flat_map(|alternative| {
            expand_braces(&format!(
                "{}{alternative}{}",
                &pattern[..open],
                &pattern[close + 1..]
            ))
        })
        .collect()
}

#[cfg(feature = "zlob-oracle")]
fn zlob_walk(root: &Path, pattern: &str, threads: usize) -> usize {
    use zlob::{
        ZlobFlags,
        walk::{WalkBuilder as ZlobWalkBuilder, WalkFlags},
    };

    let mut walker = ZlobWalkBuilder::new(root).expect("benchmark root is valid");
    walker
        .options(WalkFlags::NO_REPORT_DIRS)
        .threads(threads)
        .include(pattern)
        .expect("benchmark include is valid")
        .include_flags(ZlobFlags::RECOMMENDED);
    walker.collect().expect("benchmark walk succeeds").len()
}

criterion_group!(benches, repositories);
criterion_main!(benches);
