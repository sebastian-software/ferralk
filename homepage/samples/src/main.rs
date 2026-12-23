//! Prints the homepage samples as JSON: real output of the published ferralk
//! and ferralk-glob crates at the versions pinned in Cargo.toml.
//!
//! `homepage/scripts/render-home-samples.mjs` runs this program and writes its
//! output to `homepage/app/data/home-samples.json`. The walks build their
//! projects in fresh temporary directories, and the program needs a Unix
//! filesystem: it makes folders unreadable to observe which ones a walk opens.
//! The ignore samples need `git`, which has to agree with every verdict.

use std::{
    collections::BTreeSet,
    env,
    fmt::Write as _,
    fs,
    io::Write as _,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use ferralk::{WalkOptions, Walker};
use ferralk_glob::{Pattern, PatternOptions};
use serde_json::{Value, json};

type Failure = Box<dyn std::error::Error>;

/// The paths and patterns of the matcher sample, read the way the walker reads
/// them: wildcards stay inside one folder, `**` crosses folders.
const MATCH_PATHS: [&str; 5] = [
    "main.ts",
    "src/main.ts",
    "src/main.test.ts",
    "src/components/button.tsx",
    "docs/guide.md",
];
const MATCH_PATTERNS: [(&str, &str); 4] = [
    ("star", "*.ts"),
    ("globstar", "**/*.ts"),
    ("braces", "src/**/*.{ts,tsx}"),
    ("extglob", "**/!(*.test).ts"),
];

/// The project the walk sample searches.
const PROJECT_FILES: [&str; 8] = [
    "src/main.ts",
    "src/components/button.tsx",
    "packages/ui/index.ts",
    "public/legacy.ts",
    "node_modules/vendor/index.ts",
    "dist/main.js",
    ".cache/old.ts",
    "pgdata/base.ts",
];
const GIT_IGNORE: &str = "node_modules/\ndist/\n";
const UNREADABLE: &str = "pgdata";
const WALK_QUERIES: [(&str, &str, bool); 3] = [
    ("scoped", "{src,packages}/**/*.{ts,tsx}", true),
    ("unscoped", "**/*.{ts,tsx}", true),
    ("unignored", "**/*.{ts,tsx}", false),
];

/// A monorepo for the workbench, and three ways to name a part of it.
const MONOREPO_FILES: [&str; 8] = [
    "packages/ui/src/button.ts",
    "packages/ui/src/icons/arrow.ts",
    "packages/ui/dist/button.js",
    "packages/api/src/server.ts",
    "packages/api/node_modules/zod/index.ts",
    "apps/web/src/main.ts",
    "apps/web/public/worker.ts",
    "docs/examples/setup.ts",
];
struct ScopeQuery {
    id: &'static str,
    include: &'static str,
    exclude: Option<&'static str>,
}
const SCOPE_QUERIES: [ScopeQuery; 3] = [
    ScopeQuery {
        id: "named",
        include: "{packages/ui,apps/web}/src/**/*.ts",
        exclude: None,
    },
    ScopeQuery {
        id: "star",
        include: "packages/*/src/**/*.ts",
        exclude: None,
    },
    ScopeQuery {
        id: "exclude",
        include: "packages/*/src/**/*.ts",
        exclude: Some("**/node_modules/**"),
    },
];

/// Two projects whose ignore files disagree, checked against Git itself.
struct IgnoreCase {
    id: &'static str,
    rules: &'static [(&'static str, &'static str)],
    files: &'static [&'static str],
}
const IGNORE_CASES: [IgnoreCase; 2] = [
    IgnoreCase {
        id: "nested",
        rules: &[
            (".gitignore", "*.log\n/target/\n"),
            ("fixtures/.gitignore", "!golden.log\n"),
        ],
        files: &[
            "server.log",
            "src/main.rs",
            "fixtures/golden.log",
            "fixtures/latest.log",
            "target/debug/app",
            "tools/target/notes.md",
        ],
    },
    IgnoreCase {
        id: "parent",
        rules: &[(
            ".gitignore",
            "build/\n!build/keep.txt\ncache/*\n!cache/keep.txt\n",
        )],
        files: &[
            "build/app.js",
            "build/keep.txt",
            "cache/index.bin",
            "cache/keep.txt",
            "src/main.ts",
        ],
    },
];

/// Three file names that differ only in one letter's bytes.
const BYTE_NAMES: [(&str, &[u8]); 3] = [
    ("UTF-8", b"caf\xc3\xa9.txt"),
    ("Latin-1", b"caf\xe9.txt"),
    ("Latin-1", b"caf\xe8.txt"),
];
const BYTE_PATTERNS: [(&str, &[u8]); 3] = [
    ("latin-1", b"caf\xe9.txt"),
    ("utf8", b"caf\xc3\xa9.txt"),
    ("star", b"*.txt"),
];

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        process::exit(1);
    }
}

fn run() -> Result<(), Failure> {
    let samples = json!({
        "matcher": matcher()?,
        "walk": walk()?,
        "scopes": scopes()?,
        "ignores": ignores()?,
        "bytes": bytes()?,
    });
    println!("{}", serde_json::to_string_pretty(&samples)?);
    Ok(())
}

fn matcher() -> Result<Value, Failure> {
    let mut patterns = Vec::new();
    for (id, source) in MATCH_PATTERNS {
        let pattern = Pattern::compile(source, PatternOptions::walker())?;
        let matches: Vec<bool> = MATCH_PATHS
            .iter()
            .map(|path| pattern.is_match_glob_path(path))
            .collect();
        patterns.push(json!({ "id": id, "pattern": source, "matches": matches }));
    }
    Ok(json!({ "paths": MATCH_PATHS, "patterns": patterns }))
}

fn walk() -> Result<Value, Failure> {
    in_project("walk", |project| {
        write_files(project, &PROJECT_FILES)?;
        fs::create_dir_all(project.join(".git"))?;
        fs::write(project.join(".gitignore"), GIT_IGNORE)?;
        let queries = WALK_QUERIES
            .iter()
            .map(|&(id, pattern, git_ignore)| {
                let walker = Walker::new(".")
                    .include(pattern)?
                    .respect_git_ignore(git_ignore);
                // Before the lock below, so the probe sees every folder alike.
                let opened = opened_folders(&walker, &folders(&PROJECT_FILES))?;
                let result = locked(Path::new(UNREADABLE), || collect(&walker))??;
                Ok(json!({
                    "id": id,
                    "pattern": pattern,
                    "gitIgnore": git_ignore,
                    "opened": opened,
                    "paths": result.paths,
                    "errors": result.errors,
                }))
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        Ok(json!({
            "files": PROJECT_FILES,
            "gitIgnore": GIT_IGNORE,
            "unreadable": UNREADABLE,
            "queries": queries,
        }))
    })
}

fn scopes() -> Result<Value, Failure> {
    in_project("scopes", |project| {
        write_files(project, &MONOREPO_FILES)?;
        let queries = SCOPE_QUERIES
            .iter()
            .map(|query| {
                let mut walker = Walker::new(".").include(query.include)?;
                if let Some(exclude) = query.exclude {
                    walker = walker.exclude(exclude)?;
                }
                Ok(json!({
                    "id": query.id,
                    "include": query.include,
                    "exclude": query.exclude,
                    "opened": opened_folders(&walker, &folders(&MONOREPO_FILES))?,
                    "paths": collect(&walker)?.paths,
                }))
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        Ok(json!({ "files": MONOREPO_FILES, "queries": queries }))
    })
}

/// Ferralk's verdicts under each set of ignore files, asserted equal to the
/// answers of `git check-ignore` on the same files.
fn ignores() -> Result<Value, Failure> {
    let cases = IGNORE_CASES
        .iter()
        .map(|case| {
            in_project(case.id, |project| {
                write_files(project, case.files)?;
                git(project, &["init", "--quiet"], "")?;
                for (file, rules) in case.rules {
                    fs::write(project.join(file), rules)?;
                }
                let walker = Walker::new(".")
                    .include("**")?
                    .exclude("**/.gitignore")?
                    .exclude(".git/**")?
                    .respect_git_ignore(true);
                let kept: BTreeSet<String> = collect(&walker)?.paths.into_iter().collect();
                let ignored = git(
                    project,
                    &["check-ignore", "--no-index", "--stdin"],
                    &case.files.join("\n"),
                )?;
                let ignored: BTreeSet<&str> = ignored.lines().collect();
                for file in case.files {
                    if kept.contains(*file) == ignored.contains(file) {
                        return Err(format!("Ferralk and Git disagree on {file}").into());
                    }
                }
                let rules: Vec<Value> = case
                    .rules
                    .iter()
                    .map(|(file, text)| json!({ "file": file, "text": text }))
                    .collect();
                Ok(json!({ "id": case.id, "rules": rules, "files": case.files, "paths": kept }))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Array(cases))
}

/// Runs Git without the user's or the machine's configuration.
fn git(project: &Path, arguments: &[&str], input: &str) -> Result<String, Failure> {
    let mut child = Command::new("git")
        .args(arguments)
        .current_dir(project)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(format!("git {} failed", arguments.join(" ")).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Runs `sample` inside a fresh temporary directory and removes it afterwards.
fn in_project<T>(
    name: &str,
    sample: impl FnOnce(&Path) -> Result<T, Failure>,
) -> Result<T, Failure> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let project =
        env::temp_dir().join(format!("ferralk-homepage-{name}-{}-{stamp}", process::id()));
    fs::create_dir_all(&project)?;
    let previous: PathBuf = env::current_dir()?;
    env::set_current_dir(&project)?;
    let result = sample(&project);
    env::set_current_dir(previous)?;
    fs::remove_dir_all(&project)?;
    result
}

fn write_files(project: &Path, files: &[&str]) -> Result<(), Failure> {
    for file in files {
        let path = project.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, "// A file of the homepage's sample project.\n")?;
    }
    Ok(())
}

/// Every folder that holds one of `files`, directly or further down.
fn folders(files: &'static [&'static str]) -> BTreeSet<&'static str> {
    files
        .iter()
        .flat_map(|file| Path::new(file).ancestors().skip(1))
        .filter_map(Path::to_str)
        .filter(|folder| !folder.is_empty())
        .collect()
}

/// Runs `action` while `folder` cannot be read, and restores it afterwards.
fn locked<T>(folder: &Path, action: impl FnOnce() -> T) -> Result<T, Failure> {
    fs::set_permissions(folder, fs::Permissions::from_mode(0o000))?;
    let unreadable = fs::read_dir(folder).is_err();
    let result = action();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755))?;
    if unreadable {
        Ok(result)
    } else {
        Err("The sample needs a user who cannot read a 000 folder; do not run it as root.".into())
    }
}

/// The folders a walk tries to open. Each one is made unreadable in turn: the
/// walk reports an error for a folder it opens and none for one it leaves
/// closed.
fn opened_folders(
    walker: &Walker,
    folders: &BTreeSet<&'static str>,
) -> Result<Vec<&'static str>, Failure> {
    let mut opened = Vec::new();
    for folder in folders {
        let result = locked(Path::new(folder), || collect(walker))??;
        if !result.errors.is_empty() {
            opened.push(*folder);
        }
    }
    Ok(opened)
}

struct Found {
    paths: Vec<String>,
    errors: Vec<Value>,
}

fn collect(walker: &Walker) -> Result<Found, Failure> {
    let result = walker
        .clone()
        .options(WalkOptions::default().files_only(true).sort(true))
        .collect()?;
    let paths = result
        .entries()
        .iter()
        .map(|entry| entry.relative_path().display().to_string())
        .collect();
    let errors = result
        .errors()
        .iter()
        .map(|error| {
            let cause = std::error::Error::source(error).map(ToString::to_string);
            json!({ "error": error.to_string(), "cause": cause })
        })
        .collect();
    Ok(Found { paths, errors })
}

fn bytes() -> Result<Value, Failure> {
    let names: Vec<Value> = BYTE_NAMES
        .iter()
        .map(|(encoding, name)| {
            json!({
                "encoding": encoding,
                "escaped": escaped(name),
                "hex": name.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" "),
                "lossy": String::from_utf8_lossy(name),
            })
        })
        .collect();
    let mut patterns = Vec::new();
    for (id, source) in BYTE_PATTERNS {
        let pattern = Pattern::compile(source, PatternOptions::walker())?;
        let matches: Vec<bool> = BYTE_NAMES
            .iter()
            .map(|(_, name)| pattern.is_match_glob_path(name))
            .collect();
        patterns.push(json!({ "id": id, "pattern": escaped(source), "matches": matches }));
    }
    Ok(json!({ "names": names, "patterns": patterns }))
}

/// Printable ASCII and valid UTF-8 as text, every other byte as `\xHH`.
fn escaped(bytes: &[u8]) -> String {
    bytes
        .utf8_chunks()
        .map(|chunk| {
            let mut text = chunk.valid().to_owned();
            for byte in chunk.invalid() {
                let _ = write!(text, "\\x{byte:02X}");
            }
            text
        })
        .collect()
}
