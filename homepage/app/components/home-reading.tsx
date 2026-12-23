import { ArdoLink as Link } from "ardo/runtime";
import {
  MonoCapabilityGrid,
  MonoCaption,
  MonoChapter,
  MonoCredit,
  MonoWorkbench,
} from "ferramenta-family/monografie";
import { names, pattern, roots } from "ferramenta-family/photography/ferralk";

import {
  corpus,
  formatTime,
  kernelMatches,
  published,
  renderedWith,
  samples,
  speedTask,
} from "./home-data";
import { ByteStage, IgnoreStage, PatternStage, ScopeStage, WalkStage } from "./stages";

/* The homepage's reading chapters: what a glob opens, the overview, patterns
   and file names. */

const { bytes } = samples;

export function Pruning() {
  return (
    <MonoChapter
      id="example"
      label="Search scope"
      title="Name the folders. The rest stay closed."
      photo={{ ...roots, position: "right" }}
      lead={
        <>
          <p>
            A TypeScript build needs the files in <code>src</code> and <code>packages</code>.
            Ferralk reads both names from the glob and starts there. It never opens the vendor
            folder, or the database folder it has no permission to read.
          </p>
          <p>Search the whole project instead, and that locked folder shows up as an error.</p>
        </>
      }
    >
      <WalkStage />
      <MonoCaption>
        Real output of Ferralk {renderedWith}. To see which folders a search opens, we locked each
        one in turn and checked whether the search reported it.
      </MonoCaption>
    </MonoChapter>
  );
}

const namedFolders = speedTask("roots");
const CAPABILITIES = [
  {
    tag: "Pruning",
    title: "Folders it never opens",
    summary:
      "Folder names at the start of a glob decide where the search begins. An exclude keeps whole subtrees closed.",
    meta: "Try it on a monorepo",
    href: "#scopes",
  },
  {
    tag: "Speed",
    title: "Quick even on the Linux kernel",
    summary:
      "Parallel workers share the folders that are left. A pool keeps the threads ready between searches.",
    meta: `${formatTime(published(namedFolders, "ferralk"), namedFolders.unit)} for ${kernelMatches.toLocaleString("en-US")} files`,
    href: "#speed",
  },
  {
    tag: "Git rules",
    title: "Ignore files, read Git’s way",
    summary:
      "Nested .gitignore files, exceptions and local excludes work as they do in Git. You turn them on.",
    meta: `${String(corpus.git)} cases answered by Git`,
    href: "#git-rules",
  },
  {
    tag: "File names",
    title: "Names that aren’t valid text",
    summary:
      "Ferralk matches the bytes on disk and returns the native path, so every file it finds can be opened.",
    meta: "Bytes on Unix, WTF-8 on Windows",
    href: "#names",
  },
  {
    tag: "Policy",
    title: "Errors you get to see",
    summary:
      "An unreadable folder is reported next to the files. Or skip it, or stop at the first problem.",
    meta: "Collect, Skip or Abort",
    href: "#policy",
  },
  {
    tag: "Evidence",
    title: "Behavior on record",
    summary:
      "Expected results from zlob, Git and fast-glob are checked in and replayed on every pull request.",
    meta: `${corpus.cases.toLocaleString("en-US")} recorded cases`,
    href: "#verification",
  },
];

export function Capabilities() {
  return (
    <MonoChapter
      id="capabilities"
      label="Overview"
      title="From one glob to a list you can trust."
      lead="Build tools, linters and code search all start with a list of files. These are the parts that make the list fast and right."
    >
      <MonoCapabilityGrid items={CAPABILITIES} />
    </MonoChapter>
  );
}

const WORKBENCH = [
  {
    id: "scopes",
    label: "Folders and excludes",
    meta: "include, exclude",
    content: <ScopeStage />,
  },
  { id: "globs", label: "Stars and braces", meta: "*.ts, **/*.ts", content: <PatternStage /> },
  { id: "git-rules", label: "Git ignore rules", meta: ".gitignore", content: <IgnoreStage /> },
  {
    id: "bytes",
    label: "Names as bytes",
    meta: String.raw`caf\xE9.txt`,
    content: <ByteStage />,
  },
];

export function Patterns() {
  return (
    <MonoChapter
      id="overview"
      label="Glob patterns"
      title="How far does a star reach?"
      photo={{ ...pattern, position: "right" }}
      lead={
        <>
          <p>
            In Ferralk, <code>*</code> stays inside one folder, as it does in your shell. Two stars
            cross folders. Braces list alternatives, and <code>!(…)</code> leaves names out.
          </p>
          <p>
            The walker understands all of this by default. In the standalone matcher,{" "}
            <code>PatternOptions::walker()</code> gives you the same patterns.
          </p>
        </>
      }
    >
      <MonoWorkbench label="Patterns and rules" tabs={WORKBENCH} />
      <MonoCredit>
        Real output of Ferralk {renderedWith} on small example projects.{" "}
        <Link to="/guide/migration/">Coming from globset, ignore or zlob?&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}

/** Each name as its bytes, as decoded text and as Ferralk compares it. */
function NamesTable() {
  return (
    <div
      className="fk-scroll"
      role="region"
      aria-label="Three file names as bytes and as text"
      tabIndex={0}
    >
      <table className="mono-table fk-bytes">
        <thead>
          <tr>
            <th scope="col">Bytes on disk</th>
            <th scope="col">Encoding</th>
            <th scope="col">Decoded as text</th>
            <th scope="col">What Ferralk compares</th>
          </tr>
        </thead>
        <tbody>
          {bytes.names.map((name) => (
            <tr key={name.escaped}>
              <td>
                <code>{name.hex}</code>
              </td>
              <td>{name.encoding}</td>
              <td>
                <code>{name.lossy}</code>
              </td>
              <td>
                <code>{name.escaped}</code>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function Names() {
  return (
    <MonoChapter
      id="names"
      label="Native paths"
      title="Two files. One misleading name."
      photo={{ ...names, position: "left" }}
      lead={
        <>
          <p>
            Only the last byte differs on these cards. Decode both as text, replace the invalid
            byte, and the two files look like one.
          </p>
          <p>
            Ferralk compares raw bytes on Unix and lossless WTF-8 on Windows. The path you get back
            still opens the file it found.
          </p>
        </>
      }
    >
      <NamesTable />
      <MonoCaption>
        Decoded with Rust’s <code>String::from_utf8_lossy</code>.{" "}
        <Link to="/architecture/adr/0005-byte-matching-wtf8-on-windows/">
          Why Ferralk matches bytes&nbsp;→
        </Link>
      </MonoCaption>
    </MonoChapter>
  );
}
