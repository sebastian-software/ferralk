/* eslint-disable security/detect-non-literal-fs-filename -- Only fixed, repository-owned paths are read or written. */
/**
 * Writes app/data/home-samples.json, everything the homepage shows:
 *
 * - the matcher, walk and byte-name specimens, printed by homepage/samples, a
 *   small program that depends on the published ferralk and ferralk-glob
 *   crates from crates.io at the exact versions pinned in
 *   homepage/samples/Cargo.toml;
 * - the speed comparison, read from the published tables in
 *   docs/benchmark-evidence.md.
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

const root = fileURLToPath(new URL("../../", import.meta.url));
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
const specimens = JSON.parse(
  execFileSync(
    "cargo",
    [
      "run",
      "--locked",
      "--quiet",
      "--manifest-path",
      "homepage/samples/Cargo.toml",
      "--target-dir",
      "target/homepage-samples",
    ],
    { cwd: root, encoding: "utf8" },
  ),
);
const { walk } = specimens;
const query = (id) => walk.queries.find((entry) => entry.id === id);
assert.equal(query("scoped")?.errors.length, 0, "The scoped walk should never open pgdata.");
assert.equal(query("unscoped")?.errors.length, 1, "The broad walk should report pgdata.");

// The speed comparison: the current comparison in docs/benchmark-evidence.md,
// as times relative to Ferralk. The chart shows the Linux kernel, the largest
// of the three repositories; the evidence page has all three.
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
/** A cell from a table with a header row: the row named `name`, the column named `column`. */
function cell(rows, name, column) {
  const [header, , ...body] = rows;
  const index = header.indexOf(column);
  assert(index > 0, `No "${column}" column.`);
  const row = body.find(([label]) => label === name);
  assert(row, `No "${name}" row.`);
  return row[index];
}
const TIMES = { ms: /^([\d.]+) ms$/, ns: /^([\d.]+) ns$/ };
const unit = (text, suffix) => {
  const value = TIMES[suffix].exec(text)?.[1];
  assert(value, `Not a time in ${suffix}: ${text}`);
  return Number(value);
};

const KERNEL = "Linux kernel";
const repositoryRow = current
  .split("\n")
  .find((line) => line.startsWith(`| [${KERNEL}]`))
  ?.split("|")
  .slice(1, -1)
  .map((entry) => entry.trim().replaceAll("`", ""));
assert(repositoryRow, "The repository table has no Linux kernel row.");
const [, tag, files, everyPattern, everyMatches, namedPattern, namedMatches] = repositoryRow;
const named = table("### Search named folders");
const every = table("### Search every folder");
const matcher = table("### Match one path");
const ms = (rows, name) => unit(cell(rows, name, KERNEL), "ms");
const ns = (name) => unit(cell(matcher, name, "Match"), "ns");

const matcherBench = await readFile(repository("tools/bench/benches/matcher.rs"), "utf8");
const commonCase = {
  pattern: /let common_pattern = "([^"]+)";/.exec(matcherBench)?.[1],
  path: /let common_matching = "([^"]+)";/.exec(matcherBench)?.[1],
};
assert(commonCase.pattern && commonCase.path, "The matcher benchmark's common case moved.");

/** Each task: Ferralk's arm and three alternatives, as times relative to Ferralk. */
function task({ id, unit: taskUnit, own }, alternatives) {
  return {
    id,
    unit: taskUnit,
    ferralk: own,
    rows: alternatives.map(({ id: tool, label, value }) => ({
      id: tool,
      label,
      value,
      ratio: Number((value / own).toFixed(2)),
    })),
  };
}
const speed = {
  measured: {
    date,
    machine: `${runner[1]}-vCPU ${runner[2]} Linux runner`,
    ferralk: measuredVersion,
    revision,
    threads: Number(threads),
    repository: {
      label: KERNEL,
      tag,
      files: count(files),
      every: { pattern: everyPattern, matches: count(everyMatches) },
      named: { pattern: namedPattern, matches: count(namedMatches) },
    },
    matcher: commonCase,
  },
  tasks: [
    task({ id: "roots", unit: "ms", own: ms(named, "Ferralk") }, [
      { id: "ignore", label: "ignore", value: ms(named, "ignore, pruning written by hand") },
      { id: "tinyglobby", label: "tinyglobby", value: ms(named, "tinyglobby (Node.js)") },
      { id: "zlob", label: "zlob", value: ms(named, "zlob 1.8.3") },
    ]),
    task({ id: "tree", unit: "ms", own: ms(every, "Ferralk") }, [
      { id: "zlob", label: "zlob", value: ms(every, "zlob 1.8.3") },
      { id: "ignore", label: "ignore", value: ms(every, "ignore, globs as overrides") },
      { id: "tinyglobby", label: "tinyglobby", value: ms(every, "tinyglobby (Node.js)") },
    ]),
    task({ id: "match", unit: "ns", own: ns("Ferralk") }, [
      { id: "zlob", label: "zlob", value: ns("zlob 1.8.3") },
      { id: "globset", label: "globset", value: ns("globset") },
      { id: "picomatch", label: "picomatch", value: ns("picomatch (Node.js)") },
    ]),
  ],
};

const samples = {
  note: "Generated by homepage/scripts/render-home-samples.mjs. Do not edit.",
  renderedWith: { ferralk: pinned },
  ...specimens,
  speed,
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
