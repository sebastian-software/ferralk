/* eslint-disable security/detect-non-literal-fs-filename -- Source and output paths come from the repository-owned document manifest. */
import { highlightCode } from "ardo/vite";
import { paperTheme } from "ferramenta-family/syntax";
import assert from "node:assert/strict";
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { posix } from "node:path";
import { format } from "oxfmt";

import { documents } from "./site-pages.mjs";

const repository = new URL("../../", import.meta.url);
const routes = new URL("../app/routes/", import.meta.url);
const data = new URL("../app/data/", import.meta.url);
const destinations = new Map(documents.map(({ source, path }) => [source, `/${path}/`]));
destinations.set("README.md", "/reference/readme/");
const repoUrl = "https://github.com/sebastian-software/ferralk";
await mkdir(data, { recursive: true });
for (const section of ["reference", "evidence", "architecture", "contributing", "archive"]) {
  await rm(new URL(`${section}/`, routes), { recursive: true, force: true });
}

for (const document of documents) {
  const source = await readFile(new URL(document.source, repository), "utf8");
  const body = source.startsWith("---\n") ? source.slice(source.indexOf("\n---\n") + 5) : source;
  // This integration fragment needs the caller's context. Keep it out of rustdoc's compiled examples.
  const page =
    document.source === "docs/palamedes-adoption.md"
      ? body.replace("```text\nWalker::new(first)", "```rust\nWalker::new(first)")
      : body;
  const content = rewriteLinks(page.replace(/^# .+\n/, ""), document.source);
  const destination = new URL(`${document.path}.md`, routes);
  await mkdir(new URL(".", destination), { recursive: true });
  await writeFile(destination, `---\ntitle: ${JSON.stringify(document.title)}\n---\n${content}`);
}

const cargo = await readFile(new URL("Cargo.toml", repository), "utf8");
const version = /^version = "([^"]+)"/m.exec(cargo)?.[1];
if (!version) throw new Error("The package has no release version.");
const declared = /^rust-version = "([^"]+)"$/m.exec(cargo)?.[1];
if (!declared) throw new Error("Cargo.toml must declare the minimum supported Rust version.");
await writeData("site.json", { version, rustVersion: declared });
const labels = {
  guide: "Guide",
  reference: "Reference",
  evidence: "Evidence",
  architecture: "Architecture",
  contributing: "Contributing",
  archive: "Archive",
};
await writeData(
  "navigation.json",
  Object.entries(labels).map(([id, label]) => {
    const pages = documents
      .filter((document) => document.section === id)
      .map(({ path, title }) => ({ title, to: `/${path}/` }));
    return { id, label, to: pages[0].to, pages };
  }),
);

// The corpus counts on the homepage: every checked-in case, by where its
// expected answer comes from. They change with every new case, so they are
// derived here rather than committed with the homepage samples.
const corpusEntries = await readdir(new URL("corpus/", repository));
const corpusFiles = corpusEntries.filter((file) => file.endsWith(".jsonl")).toSorted();
const cases = [];
for (const file of corpusFiles) {
  const text = await readFile(new URL(`corpus/${file}`, repository), "utf8");
  for (const line of text.split("\n").filter((entry) => entry.trim() !== "")) {
    cases.push(JSON.parse(line));
  }
}
const bySource = (source) => cases.filter((entry) => entry.source === source).length;
const zlobSource = cases.map((entry) => entry.source).find((source) => source.startsWith("zlob_"));
if (!zlobSource) throw new Error("The corpus has no zlob reference cases.");
const corpus = {
  cases: cases.length,
  topics: corpusFiles.length,
  zlobVersion: zlobSource.slice("zlob_".length).replaceAll("_", "."),
  zlob: bySource(zlobSource),
  git: bySource("git_check_ignore"),
  fastGlob: bySource("fast_glob"),
  handwritten: bySource("handwritten"),
  decided: cases.filter((entry) => entry.adr !== undefined).length,
};
if (corpus.zlob + corpus.git + corpus.fastGlob + corpus.handwritten !== corpus.cases)
  throw new Error("A corpus case has a source the homepage does not name.");
await writeData("corpus.json", corpus);

// Build-time Rust syntax highlighting for the homepage's walk specimen, using
// Ferriki with the shared family theme.
const homeSamples = JSON.parse(await readFile(new URL("home-samples.json", data), "utf8"));
const walkCode = Object.fromEntries(
  await Promise.all(
    homeSamples.walk.queries.map(async ({ id, pattern, gitIgnore }) => [
      id,
      await highlightRustLines(walkQuerySource(pattern, gitIgnore)),
    ]),
  ),
);
await writeData("walk-code.json", walkCode);

async function writeData(name, value) {
  const result = await format(name, JSON.stringify(value));
  if (result.errors.length) throw new Error(`Cannot format ${name}`);
  await writeFile(new URL(name, data), result.code);
}

function walkQuerySource(pattern, gitIgnore) {
  return [
    'let result = Walker::new(".")',
    `    .include("${pattern}")?`,
    `    .respect_git_ignore(${String(gitIgnore)})`,
    "    .options(WalkOptions::default().files_only(true).sort(true))",
    "    .collect()?;",
  ].join("\n");
}

async function highlightRustLines(source) {
  const html = await highlightCode(source, "rust", { theme: paperTheme });
  const start = html.indexOf("<code>");
  const end = html.lastIndexOf("</code>");
  assert(start !== -1 && end > start, "Ferriki did not render a <code> block.");
  const renderedLines = html.slice(start + "<code>".length, end).split("\n");
  const rawLines = source.split("\n");
  assert.equal(renderedLines.length, rawLines.length, "Highlighted line count changed.");
  return renderedLines.map((lineHtml, index) => parseHighlightedLine(lineHtml, rawLines[index]));
}

function parseHighlightedLine(lineHtml, rawLine) {
  const prefix = '<span class="line">';
  const suffix = "</span>";
  assert(
    lineHtml.startsWith(prefix) && lineHtml.endsWith(suffix),
    `Unexpected highlighted line wrapper: ${lineHtml}`,
  );
  const inner = lineHtml.slice(prefix.length, -suffix.length);
  const rawTokens = [
    ...inner.matchAll(/<span style="color:(#[\da-f]{3,8})">([^<]*)<\/span>/gi),
  ].map(([, color, text]) => ({
    color,
    text: decodeHtml(text),
  }));
  const indent = rawLine.length - rawLine.trimStart().length;
  const tokens = stripLeadingSpaces(rawTokens, indent);
  assert.equal(
    `${" ".repeat(indent)}${tokens.map((token) => token.text).join("")}`,
    rawLine,
    "Highlighted tokens drifted from the Rust source line.",
  );
  return { indent, tokens };
}

function stripLeadingSpaces(tokens, count) {
  let remaining = count;
  const result = [];
  for (const token of tokens) {
    if (remaining === 0) {
      result.push(token);
    } else if (token.text.length <= remaining) {
      remaining -= token.text.length;
    } else {
      result.push({ color: token.color, text: token.text.slice(remaining) });
      remaining = 0;
    }
  }
  return result;
}

function decodeHtml(value) {
  return value
    .replaceAll("&amp;", "&")
    .replaceAll("&quot;", '"')
    .replaceAll("&#39;", "'")
    .replaceAll("&#x27;", "'")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll(/&#(\d+);/g, (_, digits) => String.fromCodePoint(Number(digits)))
    .replaceAll(/&#x([\da-f]+);/gi, (_, digits) =>
      String.fromCodePoint(Number.parseInt(digits, 16)),
    );
}

function openFence(line, delimiter) {
  const info = line.slice(delimiter[0].length).trim();
  const rust = info === "rust" || info.startsWith("rust,");
  return {
    fence: { character: delimiter[1][0], length: delimiter[1].length, rust },
    // Strip rustdoc attributes such as `,no_run` so Ardo highlights the fence as Rust.
    line: rust && info !== "rust" ? `${delimiter[0]}rust` : line,
  };
}

function rewriteLinks(markdown, source) {
  let fence;
  return markdown
    .split("\n")
    .map((line) => {
      const delimiter = /^\s*(`{3,}|~{3,})/.exec(line);
      if (delimiter) {
        if (!fence) {
          const opened = openFence(line, delimiter);
          fence = opened.fence;
          return opened.line;
        }
        if (delimiter[1][0] === fence.character && delimiter[1].length >= fence.length)
          fence = undefined;
        return line;
      }
      if (fence) return fence.rust && /^#(?: |$)/.test(line) ? null : line;
      return line.replaceAll(/(?<=\]\()[^\s)]+/g, (href) => resolveLink(href, source));
    })
    .filter((line) => line !== null)
    .join("\n");
}

function resolveLink(href, source) {
  if (/^(?:[a-z][a-z0-9+.-]*:|\/|#)/i.test(href)) return href;
  const [file, fragment] = href.split("#");
  const target = posix.normalize(posix.join(posix.dirname(source), file));
  const destination = destinations.get(target);
  if (destination) {
    const aliases = {
      "patterns-are-written-with--on-every-platform": "patterns-are-written-with-on-every-platform",
      "contract-change-audit-since-090": "contract-change-audit-since-0-9-0",
      "10-release-checklist": "1-0-release-checklist",
      "releasing-10": "releasing-1-0",
    };
    return `${destination}${fragment ? `#${aliases[fragment] ?? fragment}` : ""}`;
  }
  const kind = file.endsWith("/") || !posix.extname(file) ? "tree" : "blob";
  return `${repoUrl}/${kind}/main/${target}${fragment ? `#${fragment}` : ""}`;
}
