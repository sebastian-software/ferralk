/* eslint-disable security/detect-non-literal-fs-filename -- Only fixed, repository-owned paths are read or written. */
/**
 * Writes app/data/home-samples.json, everything the homepage shows:
 *
 * - the matcher, walk, ignore-rule and byte-name specimens, printed by
 *   homepage/samples, a small program that depends on the published ferralk and
 *   ferralk-glob crates from crates.io at the exact versions pinned in
 *   homepage/samples/Cargo.toml;
 * - the first program, homepage/samples/examples/first.rs, and what it prints;
 * - the speed comparison, read from the published tables in
 *   docs/benchmark-evidence.md, and Palamedes' own measurement in
 *   docs/palamedes-adoption.md.
 *
 * The corpus counts change with every new case, so write-site-data.mjs derives
 * them at build time instead.
 *
 * `pnpm sample:write` writes the file, `pnpm sample:check` fails when it no
 * longer matches. Nobody edits the file by hand.
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { format } from "oxfmt";

const check = process.argv.includes("--check");
const destination = new URL("../app/data/home-samples.json", import.meta.url);
const repository = (path) => new URL(`../../${path}`, import.meta.url);

// The specimens: real output of the pinned, published crates.
const manifest = await readFile(new URL("../samples/Cargo.toml", import.meta.url), "utf8");
const pinned = /^ferralk = "=([^"]+)"$/m.exec(manifest)?.[1];
const pinnedGlob = /^ferralk-glob = "=([^"]+)"$/m.exec(manifest)?.[1];
assert(pinned, "homepage/samples/Cargo.toml must pin ferralk to one exact version.");
assert.equal(pinnedGlob, pinned, "Pin ferralk and ferralk-glob to the same release.");
const releases = JSON.parse(await readFile(repository(".release-please-manifest.json"), "utf8"));
const release = releases["."];
if (!check && pinned !== release) {
  console.warn(
    `Rendering with ferralk ${pinned}; the current release is ${release}. Update the pins in homepage/samples/Cargo.toml once ${release} is on crates.io.`,
  );
}
const targetDirectory = fileURLToPath(new URL("../../target/homepage-samples", import.meta.url));
const samplesDirectory = fileURLToPath(new URL("../samples/", import.meta.url));
/** Runs a program of homepage/samples in that folder and returns what it prints. */
const run = (...target) =>
  execFileSync(
    "cargo",
    ["run", "--locked", "--quiet", "--target-dir", targetDirectory, ...target],
    {
      cwd: samplesDirectory,
      encoding: "utf8",
    },
  );
const specimens = JSON.parse(run("--bin", "ferralk-homepage-samples"));
const first = {
  source: await readFile(new URL("../samples/examples/first.rs", import.meta.url), "utf8"),
  output: run("--example", "first"),
};
assert.match(first.output, /^\.\/examples\/first\.rs$/m, "The first program should find itself.");
const queryOf = ({ queries }, id) => {
  const found = queries.find((entry) => entry.id === id);
  assert(found, `The samples have no ${id} query.`);
  return found;
};
const { walk, scopes } = specimens;
assert.equal(queryOf(walk, "scoped").errors.length, 0, "The scoped walk should not open pgdata.");
assert.equal(queryOf(walk, "unscoped").errors.length, 1, "The broad walk should report pgdata.");
// What the homepage says about names, stars and excludes.
const opensDependencies = (id) => queryOf(scopes, id).opened.includes("packages/api/node_modules");
assert.equal(opensDependencies("named"), false, "Named folders should keep node_modules closed.");
assert.equal(
  opensDependencies("star"),
  true,
  "A star before src should open every package folder.",
);
assert.equal(opensDependencies("exclude"), false, "The exclude should keep node_modules closed.");

// The speed comparison: the current comparison in docs/benchmark-evidence.md,
// every published library on all three repositories.
const evidence = await readFile(repository("docs/benchmark-evidence.md"), "utf8");
const current = evidence.split("\n## Current comparison, ")[1]?.split("\n## ")[0];
assert(current, "The current comparison is missing from the benchmark evidence.");
const date = /^(\d{4}-\d{2}-\d{2})/.exec(current)?.[1];
const hostRow = (name) => {
  const prefix = `| ${name} | `;
  const row = current
    .split("\n")
    .find((line) => line.startsWith(prefix))
    ?.slice(prefix.length, -2);
  assert(row, `The comparison's host table has no ${name} row.`);
  return row;
};
const runner = /^Blacksmith `[^`]+`: (\d+) vCPU ([^,]+) under KVM,/.exec(hostRow("Runner"));
const measuredVersion = /^(\S+) at/.exec(hostRow("Ferralk version"))?.[1];
const revision = /`([0-9a-f]{7,})`/.exec(hostRow("Ferralk version"))?.[1];
const threads = /^(\d+) for every/.exec(hostRow("Threads"))?.[1];
assert(date && runner && measuredVersion && revision && threads, "The host table is incomplete.");
const count = (text) => Number(text.replaceAll(",", ""));

/** A Markdown table under a heading, as rows of plain cells after the header. */
function table(heading) {
  const section = current.split(`${heading}\n`)[1];
  assert(section, `The current comparison has no "${heading}" section.`);
  const lines = section.split("\n");
  const start = lines.findIndex((line) => line.startsWith("|"));
  const end = lines.findIndex((line, index) => index > start && !line.startsWith("|"));
  return lines.slice(start, end === -1 ? undefined : end).map((line) =>
    line
      .split("|")
      .slice(1, -1)
      .map((cell) => cell.trim().replaceAll("*", "").replaceAll("`", "")),
  );
}
const TIMES = { ms: /^([\d.]+) ms$/, ns: /^([\d.]+) ns$/ };
const unit = (text, suffix) => {
  const value = TIMES[suffix].exec(text)?.[1];
  assert(value, `Not a time in ${suffix}: ${text}`);
  return Number(value);
};

const REPOSITORIES = [
  { id: "linux", label: "Linux kernel" },
  { id: "react", label: "React" },
  { id: "home-assistant", label: "Home Assistant" },
];
const repositories = REPOSITORIES.map(({ id, label }) => {
  const row = current
    .split("\n")
    .find((line) => line.startsWith(`| [${label}]`))
    ?.split("|")
    .slice(1, -1)
    .map((entry) => entry.trim().replaceAll("`", ""));
  assert(row, `The repository table has no ${label} row.`);
  const [, tag, files, everyPattern, everyMatches, namedPattern, namedMatches] = row;
  return {
    id,
    label,
    tag,
    files: count(files),
    every: { pattern: everyPattern, matches: count(everyMatches) },
    named: { pattern: namedPattern, matches: count(namedMatches) },
  };
});

const matcherBench = await readFile(repository("tools/bench/benches/matcher.rs"), "utf8");
const commonCase = {
  pattern: /let common_pattern = "([^"]+)";/.exec(matcherBench)?.[1],
  path: /let common_matching = "([^"]+)";/.exec(matcherBench)?.[1],
};
assert(commonCase.pattern && commonCase.path, "The matcher benchmark's common case moved.");

/** Who each published row is: how it is labeled and what it is written in. */
const LIBRARIES = {
  "Ferralk (WalkPool::collect_batch)": { id: "pool", label: "Ferralk with WalkPool", kind: "own" },
  Ferralk: { id: "ferralk", label: "Ferralk", kind: "own" },
  "zlob 1.8.3": { id: "zlob", label: "zlob", kind: "Zig" },
  "ignore, pruning written by hand": {
    id: "ignore-pruned",
    label: "ignore",
    note: "pruned by hand",
    kind: "Rust",
  },
  "ignore, globs as overrides": {
    id: "ignore",
    label: "ignore",
    note: "globs as overrides",
    kind: "Rust",
  },
  "jwalk + globset": { id: "jwalk", label: "jwalk + globset", kind: "Rust" },
  "walkdir + globset, serial": {
    id: "walkdir",
    label: "walkdir + globset",
    note: "one thread",
    kind: "Rust",
  },
  "glob, serial": { id: "glob", label: "glob", note: "one thread", kind: "Rust" },
  "tinyglobby (Node.js)": { id: "tinyglobby", label: "tinyglobby", kind: "Node.js" },
  "fast-glob (Node.js)": { id: "fast-glob-node", label: "fast-glob", kind: "Node.js" },
  "glob (Node.js)": { id: "glob-node", label: "glob", kind: "Node.js" },
  "fdir + picomatch (Node.js)": { id: "fdir", label: "fdir + picomatch", kind: "Node.js" },
  wax: { id: "wax", label: "wax", kind: "Rust" },
  globset: { id: "globset", label: "globset", kind: "Rust" },
  "fast-glob (Rust)": { id: "fast-glob", label: "fast-glob", kind: "Rust" },
  glob: { id: "glob", label: "glob", kind: "Rust" },
  "glob-match": { id: "glob-match", label: "glob-match", kind: "Rust" },
  "picomatch (Node.js)": { id: "picomatch", label: "picomatch", kind: "Node.js" },
  "micromatch (Node.js)": { id: "micromatch", label: "micromatch", kind: "Node.js" },
  "minimatch (Node.js)": { id: "minimatch", label: "minimatch", kind: "Node.js" },
};

/** One published table: a row per library, a value or null per column. */
function task({ id, unit: taskUnit, heading, columns }) {
  const [header, , ...body] = table(heading);
  assert.deepEqual(header.slice(1), columns, `The columns of "${heading}" changed.`);
  const rows = body.map(([name, ...cells]) => {
    const library = LIBRARIES[name];
    assert(library, `Name the published row "${name}".`);
    return {
      ...library,
      values: cells.map((text) => (text === "—" ? null : unit(text, taskUnit))),
    };
  });
  const own = rows.find((row) => row.id === "ferralk");
  assert(own, `"${heading}" has no Ferralk row.`);
  // The homepage calls Ferralk the fastest pure-Rust option measured, ahead of
  // every Node.js library: true in each cell, or this fails.
  for (const row of rows.filter(({ kind }) => kind === "Rust" || kind === "Node.js")) {
    for (const [index, value] of row.values.entries()) {
      assert(value === null || value > own.values[index], `${row.label} is ahead in "${heading}".`);
    }
  }
  return { id, unit: taskUnit, rows };
}
const walkColumns = REPOSITORIES.map(({ label }) => label);
const speed = {
  measured: {
    date,
    machine: `${runner[1]}-vCPU ${runner[2]} Linux runner`,
    ferralk: measuredVersion,
    revision,
    threads: Number(threads),
    repositories,
    matcher: commonCase,
  },
  tasks: [
    task({ id: "roots", unit: "ms", heading: "### Search named folders", columns: walkColumns }),
    task({ id: "tree", unit: "ms", heading: "### Search every folder", columns: walkColumns }),
    task({
      id: "match",
      unit: "ns",
      heading: "### Match one path",
      columns: ["Match", "Non-match"],
    }),
  ],
};

// What Palamedes measured in its own repository when it moved to Ferralk.
const adoption = await readFile(repository("docs/palamedes-adoption.md"), "utf8");
const adoptionTime = (arm) => {
  const prefix = `| ${arm} | `;
  const row = adoption.split("\n").find((line) => line.startsWith(prefix));
  assert(row, `The Palamedes report has no "${arm}" row.`);
  return unit(row.slice(prefix.length).split(" | ")[0].replaceAll("*", ""), "ms");
};
const palamedes = {
  before: adoptionTime("`ignore` serial — what palamedes had"),
  prunedIgnore: adoptionTime("`ignore` pruned x4 — the #875 plan"),
  ferralk: adoptionTime("**ferralk x4**"),
};

const samples = {
  note: "Generated by homepage/scripts/render-home-samples.mjs. Do not edit.",
  renderedWith: { ferralk: pinned },
  ...specimens,
  first,
  speed,
  palamedes,
};
const formatted = await format("home-samples.json", JSON.stringify(samples));
assert.equal(formatted.errors.length, 0);
if (check) {
  assert.equal(
    await readFile(destination, "utf8"),
    formatted.code,
    "The homepage samples changed. Run pnpm sample:write and commit the result.",
  );
  console.log(`The homepage samples match ferralk ${pinned} and the benchmarks.`);
} else {
  await writeFile(destination, formatted.code);
  console.log(`Wrote app/data/home-samples.json with ferralk ${pinned}.`);
}
