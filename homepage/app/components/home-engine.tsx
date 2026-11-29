import { ArdoLink as Link } from "ardo/runtime";
import {
  MonoCredit,
  MonoPassage,
  MonoProofs,
  MonoSection,
  MonoTerms,
  MonoWide,
} from "ferramenta-family/monografie";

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
    <MonoSection
      id="policy"
      title="Explicit policy. Zero hidden magic."
      standfirst="Build tools, linters and indexers need file lists they can explain. Every default is documented and every behavior switch is opt-in."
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
        <Link to="/guide/usage/">Every default and the switch that changes it</Link>
      </MonoCredit>
    </MonoSection>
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

export function Speed() {
  return (
    <MonoSection
      id="speed"
      title="Less walking shows up in the clock."
      standfirst="The fastest pure-Rust glob matcher and parallel walker in these benchmarks — ahead of ignore, jwalk, walkdir and every Node.js library measured, and ahead of Zig’s zlob 1.8 on the Linux kernel whether folders are named or every folder is read."
    >
      <MonoPassage
        note={{
          figure: measured.repository.files.toLocaleString("en-US"),
          children: `files in the ${measured.repository.label} ${measured.repository.tag}, searched by every walker`,
        }}
      >
        <p>
          Every arm below found the exact same files on the same checkout of the{" "}
          {measured.repository.label}. Switch between named folders, every folder, and single-path
          matching.
        </p>
      </MonoPassage>
      <MonoWide>
        <SpeedComparison
          after={
            <p>
              The full comparison also covers React, Home Assistant, jwalk, walkdir, fast-glob, glob
              and the native directory readers.{" "}
              <Link to="/evidence/benchmarks/">Every arm, its command and its limits</Link>
            </p>
          }
          conditions={<Conditions />}
        />
      </MonoWide>
    </MonoSection>
  );
}

export function Verification() {
  const note = registryNote("Keep the reference, replace the runtime");
  return (
    <MonoSection
      id="verification"
      title="Held to a frozen reference."
      standfirst={`Independent pure Rust — no C ABI, no Zig runtime — replayed on every pull request against ${corpus.cases.toLocaleString("en-US")} checked-in cases.`}
    >
      <MonoPassage note={{ term: note.title, children: note.body }}>
        <p>
          Every promised behavior is locked down across {corpus.topics} topics, frozen from zlob{" "}
          {corpus.zlobVersion} and pinned Git releases. {corpus.decided} deliberate divergences each
          name the decision record that explains them.
        </p>
      </MonoPassage>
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
        <Link to="/evidence/verification/">How the verification works</Link>
      </MonoCredit>
    </MonoSection>
  );
}

/** Where Ferralk fits, and what it leaves out. */
const FIT_TERMS = [
  {
    term: "Search the disk",
    description: (
      <>
        Add <code>cargo add ferralk</code> for the parallel walker and matcher together.
      </>
    ),
  },
  {
    term: "Match paths in memory",
    description: (
      <>
        Add <code>cargo add ferralk-glob</code> when you already hold the paths and want minimal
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
    <MonoSection
      id="fit"
      title="Two crates. Take only what you need."
      standfirst="Drop in the parallel walker for disk discovery, or the zero-unsafe matcher on its own."
    >
      <MonoWide>
        <MonoTerms prose items={FIT_TERMS} />
      </MonoWide>
      <MonoCredit>
        <Link to="/guide/migration/">Coming from zlob, ignore or walkdir?</Link>
      </MonoCredit>
    </MonoSection>
  );
}
