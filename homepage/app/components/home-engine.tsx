import type { ReactNode } from "ardo/react";

import { ArdoLink as Link } from "ardo/runtime";
import {
  MonoChapter,
  MonoCredit,
  MonoProofs,
  MonoTerms,
  MonoWide,
} from "ferramenta-family/monografie";
import { proof, speed as trays } from "ferramenta-family/photography/ferralk";

import { corpus, lowerFirst, palamedes, registryNote, samples, spelled } from "./home-data";
import { SpeedComparison } from "./speed-comparison";

/* The homepage's engine chapters: speed, policy, verification and fit. */

const { speed } = samples;
const { measured } = speed;
const measuredOn = new Date(`${measured.date}T00:00:00Z`).toLocaleDateString("en-US", {
  year: "numeric",
  month: "long",
  day: "numeric",
  timeZone: "UTC",
});

export function Policy() {
  return (
    <MonoChapter
      id="policy"
      label="04 / Walker options"
      tone="sheet"
      title="What should the build do with an error?"
      lead="A code index can keep useful results from readable folders. A release build may need to stop at the first missing input. Choose how Ferralk reports errors and which paths it sees."
    >
      <MonoWide>
        <MonoTerms
          prose
          columns={2}
          items={[
            {
              term: "Git ignores, on demand",
              description:
                "Opt in to .gitignore and .ignore files. Nested rules and Git configuration are verified directly against Git’s own check-ignore.",
            },
            {
              term: "Parallel, batched, or pooled",
              description:
                "Collect owned entries, stream into a callback, or pair WalkPool with arena-backed collect_batch() for repeated walks at peak speed.",
            },
            {
              term: "Errors beside the result",
              description:
                "Unreadable folders are reported next to matched entries by default — or configure the walk to skip them or stop at the first error.",
            },
            {
              term: "Deliberate pattern features",
              description:
                "Single * stays inside one folder like a shell. Recursive **, braces and extglob groups are on in the walker and opt-in in the matcher.",
            },
          ]}
        />
      </MonoWide>
      <MonoCredit>
        <Link to="/guide/usage/">Every default and the switch that changes it&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}

/** How the speed figures were measured, from the published evidence. */
function Conditions() {
  const { repository } = measured;
  return (
    <>
      <h3>How this was measured</h3>
      <p>
        Recorded on {measuredOn} on a {measured.machine}, with Ferralk {measured.ferralk} at
        revision {measured.revision}, the median of three independent jobs. Every parallel walker
        used {spelled(measured.threads)} threads on a warm cache, and each had to find the same
        files before it was timed.
      </p>
      <p>
        The {repository.label} at {repository.tag}: {repository.files.toLocaleString("en-US")}{" "}
        files. <code>{repository.named.pattern}</code> finds{" "}
        {repository.named.matches.toLocaleString("en-US")} of them,{" "}
        <code>{repository.every.pattern}</code> finds{" "}
        {repository.every.matches.toLocaleString("en-US")}.
      </p>
      <p>
        The matcher figure checks <code>{measured.matcher.path}</code> against{" "}
        <code>{measured.matcher.pattern}</code>, compiled in advance.
      </p>
    </>
  );
}

export function Speed({ summary }: { summary: ReactNode }) {
  return (
    <MonoChapter
      id="speed"
      label="02 / Performance"
      tone="graphite"
      photo={{ ...trays, position: "left" }}
      title="Start closer to the files."
      lead={
        <>
          <p>{summary}</p>
          <p>
            Naming folders cuts the search down before the first directory read. Parallel workers
            share the remaining directories. Switch to a full scan to see how much the starting
            point matters.
          </p>
        </>
      }
    >
      <MonoWide>
        <SpeedComparison
          after={
            <p>
              The full comparison also covers React, Home Assistant, jwalk, walkdir, fast-glob, glob
              and the native directory readers.{" "}
              <Link to="/evidence/benchmarks/">Benchmark commands and limitations&nbsp;→</Link>
            </p>
          }
          conditions={<Conditions />}
        />
      </MonoWide>
    </MonoChapter>
  );
}

export function Verification() {
  const note = registryNote("Keep the reference, replace the runtime");
  return (
    <MonoChapter
      id="verification"
      label="06 / Verification"
      photo={{ ...proof, position: "right" }}
      tone="sheet"
      title="Will it find the same files?"
      lead={
        <>
          <p>
            Each pull request replays {corpus.cases.toLocaleString("en-US")} cases across{" "}
            {corpus.topics} topics. The tests record where Ferralk follows zlob {corpus.zlobVersion}{" "}
            and Git, and document {corpus.decided} deliberate differences.
          </p>
          <p>{note.body}</p>
        </>
      }
    >
      <MonoProofs
        className="fk-proofs"
        items={[
          { label: `Recorded from zlob ${corpus.zlobVersion}`, value: corpus.zlob },
          { label: "Checked by Git’s own check-ignore", value: corpus.git },
          { label: "Shared with fast-glob, where the syntax overlaps", value: corpus.fastGlob },
          { label: "Written by hand for a policy or a past bug", value: corpus.handwritten },
        ]}
      />
      <MonoCredit>
        Counted from the corpus folder of the repository.{" "}
        <Link to="/evidence/verification/">How the verification works&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}

/** Where Ferralk fits, and what it leaves out. */
const FIT_TERMS = [
  {
    term: "Search the disk",
    description: (
      <>
        Run <code>cargo add ferralk</code> for the parallel walker and matcher together.
      </>
    ),
  },
  {
    term: "Match paths in memory",
    description: (
      <>
        Run <code>cargo add ferralk-glob</code> when you already hold the paths and want minimal
        dependencies.
      </>
    ),
  },
  {
    term: "TypeScript applications",
    description: (
      <>
        <a href={palamedes.docs}>Palamedes</a>, {lowerFirst(palamedes.what)}, runs on Ferralk. There
        is no npm package of Ferralk itself.
      </>
    ),
  },
  {
    term: "Deliberately out of scope",
    description:
      "File reading, filesystem watching, or a CLI. Ferralk hands your tool the file list fast and stays out of the way.",
  },
];

export function Fit() {
  return (
    <MonoChapter
      id="fit"
      label="07 / Integration"
      title="Two crates. Take only what you need."
      lead="Drop in the parallel walker for disk discovery, or the zero-unsafe matcher on its own."
    >
      <MonoWide>
        <MonoTerms prose items={FIT_TERMS} />
      </MonoWide>
      <MonoCredit>
        <Link to="/guide/migration/">Coming from zlob, ignore or walkdir?&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}
