# ADR-0010: Portable-only 1.0; native backends macOS → Linux; Windows tier 2

- **Status:** Accepted (amended 2026-08-19 and 2026-11-29)
- **Date:** 2026-08-18

## Context

The scheduler plus pruning captures most of the speedup portably; native
backends (batched directory syscalls) fight for the last ~10–20% and carry the
project's only substantial `unsafe`. Gating 1.0 on them would put months of
ABI work in front of API stability. We optimize for macOS and Linux; Windows
is not a performance target for us.

## Decision

- 1.0 ships portable (`std::fs`) on all platforms. Performance is assessed
  through reproducible comparison measurements, not a release gate.
- Native backends are post-1.0, feature-gated 1.x releases: macOS first
  (`getdirentries64`/`getattrlistbulk`; daily dogfooding), Linux second
  (`getdents64`).
- Windows is a tier-2 target: built and tested in CI on the portable backend,
  full matching correctness (ADR-0005), but no native backend.

## Consequences

- API stability is decoupled from unsafe backend work; each backend is
  independently reviewable and can miss a release without blocking anything.
- Windows users get correctness and portable speed only.
- Native macOS and Linux measurements inform implementation decisions but do
  not impose zlob-relative, p95, CI, or release thresholds.
- Native metadata continues to expose `std::fs::Metadata`; `statx` is deferred
  until a distinct native-attribute API is approved, rather than adding a
  second syscall without a public result.

## Evidence, 2026-08-19

The portable-first bet is confirmed. On scoped queries — the shape a consumer
actually issues — ferralk measures about 4.3× zlob, because pruning avoids the
work rather than performing it faster. zlob leads by about 20%, and only on
full traversal, where there is nothing to prune. Choosing a portable core with
native backends as an optimization, rather than the reverse, is what made the
pruning work available on every platform.

Amendment only; the decision above is unchanged.

## Amendment, 2026-11-29: `native-linux` becomes the Linux default

**Decision.** `native-linux` is a default feature of `ferralk`. On Linux the
default build reads directories through `getdents64`; on every other platform
the feature selects nothing and the portable reader stays. A consumer who
declares `default-features = false` keeps the portable `std::fs` backend on
Linux as well. Both selections, the default and the opt-out, are part of the
1.x contract in [`docs/stability.md`](../stability.md); the syscalls the
backend uses, its batching and its speed are not.

`native-macos` stays opt-in and outside the contract. It links Darwin's
private `__getdirentries64`, which App Store private-symbol checks can reject,
and its measured gain is small. Windows remains a tier-2 portable target.

**Why now.** The backend is exercised on every pull request (the Linux native
jobs on x86_64 and aarch64, AddressSanitizer, Miri, the native parity models
and a dirent fuzz target), and on the shape the
portable-first bet was made for it is now a clear gain rather than "the last
10–20%". On a `blacksmith-4vcpu-ubuntu-2404` runner, four threads, warm cache:

| Query | Portable | `native-linux` |
| --- | ---: | ---: |
| 53,601-file repository fixture, `**/*.{ts,tsx}` ([run 46180250538](https://github.com/sebastian-software/ferralk/actions/runs/46180250538)) | 3.17 ms | 2.55 ms |
| Same, `{src,packages}/**/*.{ts,tsx}` | 0.56 ms | 0.50 ms |
| Linux kernel v7.3, `**/*.{c,h}` ([run 46183679533](https://github.com/sebastian-software/ferralk/actions/runs/46183679533)) | 11.78 ms | 9.50 ms |
| React v19.3.1, `**/*.{js,ts,tsx}` | 1.23 ms | 1.13 ms |
| Home Assistant 2026.11.3, `**/*.py` | 4.55 ms | 3.55 ms |
| Linux kernel, `{fs,net}/**/*.{c,h}` | 0.55 ms | 0.49 ms |
| React, `packages/{react-dom,react-reconciler}/**/*.js` | 0.15 ms | 0.13 ms |
| Home Assistant, `homeassistant/**/*.py` | 2.26 ms | 1.90 ms |

The repository rows are the published comparison of 2026-11-28 (median of
three jobs). The per-entry work of
[#527](https://github.com/sebastian-software/ferralk/pull/527) widens the
fixture gap to 3.02 ms against 2.21 ms.

**Safeguards that come with the default.**

- The portable reader remains the runtime fallback: a `getdents64` that reports
  `ENOSYS` before its first batch is read through the same descriptor, and the
  process then stays on the portable reader. A test of the default build pins
  that path.
- CI runs the whole Linux suite, corpus included, in both modes: the default
  (native) build and `--no-default-features` (portable), and lints both.
- The repository's own tools depend on `ferralk` without default features, so
  a lane named portable measures the portable backend and `--features
  native-linux` keeps selecting the native one.
- `linux_native.rs` stays on the audited `unsafe` list in `ci.yml`, now
  described as on by default.

**Consequences.** A Linux consumer gets the native reader without asking, and
with it the crate's main `unsafe` code. The opt-out is one line of
`Cargo.toml` and is covered by the contract, so it cannot silently stop
selecting the portable backend in a 1.x release.
