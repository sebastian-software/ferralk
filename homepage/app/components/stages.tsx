import type { ReactNode } from "ardo/react";

import { useState } from "ardo/react";
import {
  MonoFileTree,
  MonoSourceLines,
  MonoStagePair,
  MonoSubBar,
} from "ferramenta-family/monografie";

import { codeFor, countOf, firstProgram, renderedWith, samples } from "./home-data";
import "./home.css";

/* The homepage's specimens: every path, verdict and error here is real output
   of the published crates, from app/data/home-samples.json. */

const { walk, scopes, matcher, ignores, bytes, first } = samples;

type Option = { id: string; label: string };
type StageProps<T extends { id: string }> = {
  /** What the choices are, for assistive technology. */
  label: string;
  options: readonly Option[];
  entries: readonly T[];
  link?: { href: string; label: string };
  children: (entry: T) => ReactNode;
};

/** One row of choices over their stages. Every stage stays in the static page. */
function Stage<T extends { id: string }>({
  label,
  options,
  entries,
  link,
  children,
}: StageProps<T>) {
  const [selected, setSelected] = useState(options[0]?.id ?? "");
  return (
    <div className="fk-stage">
      <MonoSubBar
        label={label}
        options={options}
        value={selected}
        onChange={setSelected}
        {...(link !== undefined && { link })}
      />
      {options.map((option) => {
        const entry = entries.find((candidate) => candidate.id === option.id);
        if (!entry) throw new Error(`The samples have no ${option.id} entry.`);
        return (
          <div key={option.id} hidden={option.id !== selected}>
            {children(entry)}
          </div>
        );
      })}
    </div>
  );
}

const folderOf = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), 0));

type Walked = { opened: string[]; paths: string[]; errors?: Array<{ error: string }> };
/** What a walk did with one file: found it, passed it over or never got to its folder. */
function fate(path: string, { opened, paths, errors = [] }: Walked) {
  if (paths.includes(path)) return "Found";
  const folder = folderOf(path);
  if (errors.some((entry) => entry.error.endsWith(`/${folder}`))) return "Unreadable";
  return folder === "" || opened.includes(folder) ? "No match" : "Folder not opened";
}

function WalkedTree({ files, result }: { files: readonly string[]; result: Walked }) {
  return (
    <MonoFileTree
      label="Project files"
      files={files.map((path) => {
        const status = fate(path, result);
        return { path, status, selected: status === "Found" };
      })}
    />
  );
}

const WALK_OPTIONS = [
  { id: "scoped", label: "Named folders" },
  { id: "unscoped", label: "Whole project" },
  { id: "unignored", label: "Without ignore rules" },
];
const WALK_NOTES: Record<string, string> = {
  scoped:
    "The glob starts with src and packages, so the search does too. It never needs pgdata, so the folder’s permissions don’t matter.",
  unscoped:
    "Without folder names, Ferralk starts at the top. It finds one more file and reports the folder it couldn’t read.",
  unignored:
    "The vendor folder is open now, and its file is in the list. The file in .cache still stays out, because wildcards skip names that start with a dot.",
};

/** One project searched three ways, with the folders each search opened. */
export function WalkStage() {
  return (
    <Stage
      label="Search"
      options={WALK_OPTIONS}
      entries={walk.queries}
      link={{ href: "/guide/usage/", label: "Every walker option →" }}
    >
      {(query) => (
        <MonoStagePair
          leftTitle="The search"
          leftMeta="Walker"
          leftBody={
            <>
              <MonoSourceLines lines={codeFor("walk", query.id)} />
              {query.errors.map((error) => (
                <p key={error.error} className="fk-error">
                  <code>{error.error}</code>
                  {error.cause}
                </p>
              ))}
            </>
          }
          rightTitle={`${countOf(query.paths.length, "file")} found`}
          rightMeta={`of ${String(walk.files.length)}`}
          rightBody={<WalkedTree files={walk.files} result={query} />}
          caption={WALK_NOTES[query.id]}
        />
      )}
    </Stage>
  );
}

const SCOPE_OPTIONS = [
  { id: "named", label: "Folders by name" },
  { id: "star", label: "A star in the path" },
  { id: "exclude", label: "Star and exclude" },
];
const SCOPE_NOTES: Record<string, string> = {
  named:
    "Both package folders are named in full. The api package, its dependencies and the docs stay closed.",
  star: "A star can stand for any package, so Ferralk looks inside each one. That includes the api package’s node_modules.",
  exclude: "The exclude covers everything below node_modules. Ferralk leaves the folder closed.",
};

/** Which folders of a monorepo a glob keeps closed. */
export function ScopeStage() {
  return (
    <Stage
      label="Glob"
      options={SCOPE_OPTIONS}
      entries={scopes.queries}
      link={{
        href: "/guide/usage/#walk-filesystems-with-explicit-policy",
        label: "Includes and excludes →",
      }}
    >
      {(query) => (
        <MonoStagePair
          leftTitle="The glob"
          leftMeta="Walker"
          leftBody={<MonoSourceLines lines={codeFor("scopes", query.id)} />}
          rightTitle={`${countOf(query.paths.length, "file")} found`}
          rightMeta="monorepo"
          rightBody={<WalkedTree files={scopes.files} result={query} />}
          caption={SCOPE_NOTES[query.id]}
        />
      )}
    </Stage>
  );
}

const PATTERN_NOTES: Record<string, string> = {
  star: "A single star stays inside one folder, so only the file at the top matches.",
  globstar: "Two stars stand for any number of folders, including none.",
  braces: "Braces list alternatives: a name ending in .ts or .tsx, anywhere below src.",
  extglob: "The !(…) group takes any name except the one inside, so the test file drops out.",
};

/** Five paths and the patterns that select them. */
export function PatternStage() {
  return (
    <Stage
      label="Pattern"
      options={["globstar", "star", "braces", "extglob"].map((id) => ({
        id,
        label: matcher.patterns.find((entry) => entry.id === id)?.pattern ?? id,
      }))}
      entries={matcher.patterns}
      link={{ href: "/guide/usage/#match-paths-deliberately", label: "Pattern syntax →" }}
    >
      {({ id, matches }) => (
        <MonoStagePair
          leftTitle="The pattern"
          leftMeta="ferralk-glob"
          leftBody={<MonoSourceLines lines={codeFor("matcher", id)} />}
          rightTitle={`${countOf(matches.filter(Boolean).length, "path")} selected`}
          rightMeta={`of ${String(matcher.paths.length)}`}
          rightBody={
            <MonoFileTree
              label="Paths checked against the pattern"
              files={matcher.paths.map((path, index) => {
                const selected = matches[index] === true;
                return { path, selected, status: selected ? "Selected" : "No match" };
              })}
            />
          }
          caption={PATTERN_NOTES[id]}
        />
      )}
    </Stage>
  );
}

const IGNORE_OPTIONS = [
  { id: "nested", label: "The closest file wins" },
  { id: "parent", label: "Ignored folders stay ignored" },
];
const IGNORE_NOTES: Record<string, string> = {
  nested:
    "The rules in fixtures bring one log back. /target/ is tied to the top folder, so tools/target is kept.",
  parent:
    "build/ ignores the folder itself, and Git doesn’t look inside for exceptions. cache/* ignores only the contents, so the exception works.",
};

const plainLines = (text: string) =>
  text
    .trimEnd()
    .split("\n")
    .map((line) => ({ tokens: [{ text: line }] }));

/** Ignore files and the verdicts Ferralk and Git agree on. */
export function IgnoreStage() {
  return (
    <Stage
      label="Rules"
      options={IGNORE_OPTIONS}
      entries={ignores}
      link={{ href: "/evidence/verification/", label: "How Git checks this →" }}
    >
      {(sample) => (
        <MonoStagePair
          leftTitle="The rules"
          leftMeta="respect_git_ignore(true)"
          leftBody={sample.rules.map(({ file, text }) => (
            <div key={file} className="fk-file">
              <p>{file}</p>
              <MonoSourceLines lines={plainLines(text)} />
            </div>
          ))}
          rightTitle={`${countOf(sample.paths.length, "file")} kept`}
          rightMeta="same as git check-ignore"
          rightBody={
            <MonoFileTree
              label="Project files"
              files={sample.files.map((path) => {
                const selected = sample.paths.includes(path);
                return { path, selected, status: selected ? "Kept" : "Ignored" };
              })}
            />
          }
          caption={IGNORE_NOTES[sample.id]}
        />
      )}
    </Stage>
  );
}

const BYTE_NOTES: Record<string, string> = {
  "latin-1":
    "\\xE9 is the Latin-1 é, one byte that isn’t valid UTF-8. The pattern names that byte and gets that file.",
  utf8: "In UTF-8, é takes two bytes. The pattern selects the name spelled the same way.",
  star: "A wildcard doesn’t care about the encoding. All three names match.",
};

/** File names that aren't all UTF-8, matched byte for byte. */
export function ByteStage() {
  return (
    <Stage
      label="Pattern"
      options={bytes.patterns.map(({ id, pattern }) => ({ id, label: pattern }))}
      entries={bytes.patterns}
      link={{ href: "/reference/patterns/", label: "The pattern contract →" }}
    >
      {({ id, matches }) => (
        <MonoStagePair
          leftTitle="The pattern"
          leftMeta="ferralk-glob"
          leftBody={<MonoSourceLines lines={codeFor("bytes", id)} />}
          rightTitle={`${countOf(matches.filter(Boolean).length, "name")} selected`}
          rightMeta={`of ${String(bytes.names.length)}`}
          rightBody={
            <MonoFileTree
              label="File names checked against the pattern"
              files={bytes.names.map(({ escaped }, index) => {
                const selected = matches[index] === true;
                return { path: escaped, selected, status: selected ? "Selected" : "No match" };
              })}
            />
          }
          caption={BYTE_NOTES[id]}
        />
      )}
    </Stage>
  );
}

/** The first program and what it prints. */
export function FirstProgram() {
  return (
    <div className="fk-stage">
      <MonoStagePair
        leftTitle="Your first search"
        leftMeta="main.rs"
        leftBody={<MonoSourceLines lines={firstProgram} />}
        rightTitle="What it prints"
        rightMeta="stdout"
        rightBody={<MonoSourceLines lines={plainLines(first.output)} />}
        caption={`Run in this website’s own sample crate with Ferralk ${renderedWith}.`}
      />
    </div>
  );
}
