import { useState } from "ardo/react";
import {
  MonoCaption,
  MonoFacing,
  MonoFileTree,
  MonoSegmented,
  MonoSheet,
  MonoWide,
} from "ferramenta-family/monografie";

import { type HighlightedLine, renderedWith, samples, spelled, walkCode } from "./home-data";
import "./walk-specimens.css";

/* The homepage's specimens: every path, result and error here is real output
   of the published crates, from app/data/home-samples.json. */

const { matcher, walk, bytes } = samples;
const capitalized = (text: string) => `${text.charAt(0).toUpperCase()}${text.slice(1)}`;

/** Numbered lines of plain text; a long line wraps under a hanging indent. */
function Lines({ text }: { text: string }) {
  const lines = text.endsWith("\n") ? text.slice(0, -1).split("\n") : text.split("\n");
  return (
    <ol className="fk-lines">
      {lines.map((line, index) => {
        // Indentation becomes padding, so a wrapped line never breaks after its spaces.
        const indent = line.length - line.trimStart().length;
        return (
          <li key={`${String(index)}:${line}`}>
            <code style={{ paddingLeft: `${String(indent + 4)}ch` }}>{line.trimStart()}</code>
          </li>
        );
      })}
    </ol>
  );
}

/** Numbered lines of build-time syntax-highlighted code with a hanging indent. */
function HighlightedLines({ lines }: { lines: HighlightedLine[] }) {
  return (
    <ol className="fk-lines fk-code">
      {lines.map((line, lineIndex) => {
        const text = line.tokens.map((token) => token.text).join("");
        return (
          <li key={`${String(lineIndex)}:${text}`}>
            <code style={{ paddingLeft: `${String(line.indent + 4)}ch` }}>
              {line.tokens.map((token, tokenIndex) => (
                <span key={`${String(tokenIndex)}:${token.text}`} style={{ color: token.color }}>
                  {token.text}
                </span>
              ))}
            </code>
          </li>
        );
      })}
    </ol>
  );
}

/** What each pattern of the matcher sample shows, in words. */
const PATTERN_NOTES: Record<string, string> = {
  star: "A single star stays inside one folder, so only the file at the top matches.",
  globstar: "The double star stands for any number of folders, including none.",
  braces: "Braces list alternatives: a name ending in .ts or in .tsx, anywhere below src.",
  extglob: "The !(…) group accepts any name except the one inside it, so the test file drops out.",
};

/** Five paths and the patterns that select them. */
export function MatcherSpecimen() {
  const [id, setId] = useState("globstar");
  const current = matcher.patterns.find((entry) => entry.id === id) ?? matcher.patterns[0];
  if (!current) throw new Error("The matcher sample has no patterns.");
  const count = current.matches.filter(Boolean).length;
  return (
    <MonoWide>
      <div className="fk-toggles">
        <MonoSegmented
          label="Pattern"
          value={current.id}
          options={matcher.patterns.map((entry) => ({
            value: entry.id,
            label: <code>{entry.pattern}</code>,
          }))}
          onChange={setId}
        />
      </div>
      <MonoFacing className="fk-single">
        <MonoSheet
          label={capitalized(`${spelled(matcher.paths.length)} paths, ${spelled(count)} selected`)}
          meta={current.pattern}
        >
          <div aria-live="polite">
            <MonoFileTree
              label="Paths checked against the pattern"
              files={matcher.paths.map((path, index) => {
                const selected = current.matches[index] === true;
                return { path, selected, status: selected ? "Selected" : "No match" };
              })}
            />
          </div>
        </MonoSheet>
      </MonoFacing>
      <MonoCaption>
        Real output of ferralk-glob {renderedWith}, which checks each path the way the walker reads
        a pattern. {PATTERN_NOTES[current.id]}
      </MonoCaption>
    </MonoWide>
  );
}

const QUERY_LABELS: Record<string, string> = {
  scoped: "Named folders",
  unscoped: "Whole project",
  unignored: "Without ignore rules",
};

type WalkQuery = (typeof walk.queries)[number];

/** Show every file in the fixture, including paths the walker never reads. */
function WalkResult({ query }: { query: WalkQuery }) {
  return (
    <MonoSheet
      label={capitalized(`${spelled(query.paths.length)} files found`)}
      meta="Project tree"
    >
      <MonoFileTree
        label="Project files"
        files={walk.files.map((path) => {
          const selected = query.paths.includes(path);
          const unreadable =
            path.startsWith(`${walk.unreadable}/`) &&
            query.errors.some((entry) => entry.error.endsWith(`/${walk.unreadable}`));
          return {
            path,
            selected,
            status: selected ? "Found" : unreadable ? "Unreadable" : "Skipped",
          };
        })}
      />
    </MonoSheet>
  );
}

const QUERY_NOTES: Record<string, string> = {
  scoped:
    "The pattern starts at src and packages. Both contain source files. The walker never needs to open pgdata, so its permissions don’t matter.",
  unscoped:
    "Starting at the project root adds public/legacy.ts. Ferralk also tries to read pgdata and reports the failure alongside the files it found.",
  unignored:
    "The same pattern now reaches node_modules/vendor/index.ts. The hidden .cache folder still stays out because wildcards skip leading dots by default.",
};

function WalkExplanation({ query }: { query: WalkQuery }) {
  return (
    <>
      <p className="fk-sub">Why these files?</p>
      <p className="fk-clear">{QUERY_NOTES[query.id]}</p>
      <p className="fk-sub">Errors, from result.errors()</p>
      {query.errors.length === 0 ? (
        <p className="fk-clear">None.</p>
      ) : (
        <ul className="fk-errors">
          {query.errors.map((error) => (
            <li key={error.error}>
              <code>{error.error}</code>
              {error.cause && <span>{error.cause}</span>}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

/** The sample project and its ignore rules, folded under the result. */
function ProjectFiles() {
  return (
    <details className="fk-details">
      <summary>Show the project’s files and its .gitignore</summary>
      <MonoFacing className="fk-facing">
        <MonoSheet label="The project" meta={`${String(walk.files.length)} files`}>
          <Lines text={walk.files.join("\n")} />
        </MonoSheet>
        <MonoSheet label="The ignore rules" meta=".gitignore">
          <Lines text={walk.gitIgnore} />
        </MonoSheet>
      </MonoFacing>
    </details>
  );
}

/** The same project searched three ways, with the code beside its result. */
export function WalkSpecimen() {
  const [id, setId] = useState("scoped");
  const current = walk.queries.find((entry) => entry.id === id) ?? walk.queries[0];
  if (!current) throw new Error("The walk sample has no queries.");
  const highlighted = walkCode[current.id];
  if (!highlighted) throw new Error(`Missing highlighted Rust lines for query "${current.id}".`);
  return (
    <MonoWide>
      <div className="fk-toggles">
        <MonoSegmented
          label="Search"
          value={current.id}
          options={walk.queries.map((entry) => ({
            value: entry.id,
            label: QUERY_LABELS[entry.id] ?? entry.id,
          }))}
          onChange={setId}
        />
      </div>
      <MonoFacing className="fk-facing" aria-live="polite">
        <MonoSheet label="The search, in Rust" meta="Walker">
          <HighlightedLines lines={highlighted} />
          <WalkExplanation query={current} />
        </MonoSheet>
        <WalkResult query={current} />
      </MonoFacing>
      <MonoCaption>
        The tree shows all {spelled(walk.files.length)} files in the sample project. Check marks
        show the paths returned by Ferralk {renderedWith}. The test runs with read access to{" "}
        <code>{walk.unreadable}</code> denied.
      </MonoCaption>
      <ProjectFiles />
    </MonoWide>
  );
}

/** The byte names as a table: bytes, lossy text, and each pattern's verdict. */
function BytesTable() {
  return (
    <table className="mono-table fk-bytes">
      <thead>
        <tr>
          <th scope="col">File name</th>
          <th scope="col">Bytes on disk</th>
          <th scope="col">As lossy text</th>
          {bytes.patterns.map((entry) => (
            <th scope="col" key={entry.pattern}>
              <code>{entry.pattern}</code>
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {bytes.names.map((name, index) => (
          <tr key={name.escaped}>
            <th scope="row">
              <code>{name.escaped}</code>
              <small>{name.encoding}</small>
            </th>
            <td>
              <code>{name.hex}</code>
            </td>
            <td>
              <code>{name.lossy}</code>
            </td>
            {bytes.patterns.map((entry) => (
              <td key={entry.pattern}>
                {entry.matches[index] === true ? "selected" : <span>not selected</span>}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Three names that differ in one letter, as bytes, as lossy text and as matched. */
export function BytesSpecimen() {
  return (
    <MonoWide>
      <div
        className="fk-scroll"
        role="region"
        aria-label="Three file names matched as bytes"
        tabIndex={0}
      >
        <BytesTable />
      </div>
      <MonoCaption>
        Real output of ferralk-glob {renderedWith}, matching the names as bytes in memory.{" "}
        <code>\xE9</code> is one byte that is not valid UTF-8. The lossy column is what a program
        sees after Rust’s <code>String::from_utf8_lossy</code>: two different files, one name.
      </MonoCaption>
    </MonoWide>
  );
}
