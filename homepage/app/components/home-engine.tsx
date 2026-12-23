// cspell:words Miri
import { ArdoLink as Link } from "ardo/runtime";
import {
  MonoChapter,
  MonoCredit,
  monoGhostButton,
  MonoLayerStack,
  MonoProofs,
  MonoTerms,
  MonoWide,
} from "ferramenta-family/monografie";
import { proof } from "ferramenta-family/photography/ferralk";

import {
  corpus,
  formatTime,
  kernelMatches,
  published,
  samples,
  speedTask,
  spelled,
} from "./home-data";
import { SpeedComparison } from "./speed-comparison";

/* The homepage's engine chapters: speed, verification, architecture and policy. */

const { measured } = samples.speed;
const named = speedTask("roots");
const measuredOn = new Date(`${measured.date}T00:00:00Z`).toLocaleDateString("en-US", {
  year: "numeric",
  month: "long",
  day: "numeric",
  timeZone: "UTC",
});

/** How the speed figures were measured, from the published evidence. */
function Conditions() {
  return (
    <div className="fk-method">
      <p>
        {measuredOn}, on a {measured.machine}, with Ferralk {measured.ferralk} at revision{" "}
        {measured.revision}. Each time is the median of three independent jobs. Every parallel
        walker used {spelled(measured.threads)} threads.
      </p>
      {measured.repositories.map(({ id, label, tag, files, named: some, every }) => (
        <p key={id}>
          <b>
            {label} {tag}
          </b>
          , {files.toLocaleString("en-US")} files. <code>{some.pattern}</code> finds{" "}
          {some.matches.toLocaleString("en-US")}, <code>{every.pattern}</code> finds{" "}
          {every.matches.toLocaleString("en-US")}.
        </p>
      ))}
      <p>
        The Ferralk bar is <code>collect_batch()</code> with new threads for each search. With a
        reused <code>WalkPool</code> it is faster still; the full table lists both.
      </p>
      <p>
        We didn’t time tinyglobby on every folder of React, because it returned 13 more files than
        the other libraries.
      </p>
      <p>
        The matcher checks <code>{measured.matcher.path}</code> against{" "}
        <code>{measured.matcher.pattern}</code>, compiled in advance.
      </p>
      <p>
        One machine and a warm cache can’t predict your project. The benchmarks are in the
        repository, so you can run them on yours.
      </p>
    </div>
  );
}

export function Speed() {
  return (
    <MonoChapter
      id="speed"
      label="Performance"
      tone="steel"
      title="Ahead of every Rust and Node.js library we tested."
      lead={
        <>
          <p>
            The fastest folder to read is the one you skip. Ferralk found{" "}
            {kernelMatches.toLocaleString("en-US")} C files under <code>fs</code> and{" "}
            <code>net</code> in {formatTime(published(named, "ferralk"), named.unit)}. The{" "}
            <code>ignore</code> crate took{" "}
            {formatTime(published(named, "ignore-pruned"), named.unit)}, with its pruning written by
            hand.
          </p>
          <p>
            The closest rival is zlob, written in Zig. When every folder has to be read, it is
            nearly level on two projects and faster than Ferralk on React.
          </p>
        </>
      }
    >
      <SpeedComparison
        conditions={<Conditions />}
        report={<Link to="/evidence/benchmarks/">Commands, versions and limits&nbsp;→</Link>}
      />
    </MonoChapter>
  );
}

export function Verification() {
  return (
    <MonoChapter
      id="verification"
      label="Verification"
      title="Git decides what .gitignore means."
      photo={{ ...proof, position: "right" }}
      lead={
        <>
          <p>
            Ignore rules are full of corner cases, so we ask Git. Every pull request replays{" "}
            {corpus.git} cases against <code>git check-ignore</code>, on Linux and on Windows.
          </p>
          <p>
            Glob behavior is compared with recorded results from zlob {corpus.zlobVersion}. Where
            Ferralk differs on purpose, the case links to the decision.
          </p>
        </>
      }
    >
      <MonoProofs
        items={[
          { label: "Answered by git check-ignore", value: corpus.git },
          { label: `Recorded from zlob ${corpus.zlobVersion}`, value: corpus.zlob },
          { label: "Shared with fast-glob, where the syntax overlaps", value: corpus.fastGlob },
          { label: "Written by hand for a policy or a past bug", value: corpus.handwritten },
        ]}
      />
      <MonoCredit>
        Fuzzing, Miri, AddressSanitizer and models of the thread scheduler look for what recorded
        cases miss. <Link to="/evidence/verification/">How the verification works&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}

const LAYERS = [
  {
    code: "L1",
    tone: "core",
    role: "Path model",
    title: "Native paths, compared as bytes",
    metric: "Bytes",
    status: "no text conversion",
    chips: ["Raw bytes on Unix", "WTF-8 on Windows", "Native paths returned"],
  },
  {
    code: "L2",
    tone: "standard",
    role: "ferralk-glob",
    title: "Glob compiler and matcher",
    metric: "0 unsafe",
    status: "forbidden in the crate",
    chips: ["Compile once, match often", "**, braces and extglobs", "Works without a disk"],
  },
  {
    code: "L3",
    tone: "optional",
    role: "ferralk",
    title: "Parallel walker and ignore rules",
    metric: "Parallel",
    status: "Git rules opt-in",
    chips: [
      "Starts in the named folders",
      "Work-stealing threads",
      "Nested .gitignore and .ignore",
      "Native directory reader on Linux",
    ],
  },
  {
    code: "L4",
    tone: "ecosystem",
    role: "Rust API",
    title: "Collect the files, visit them or stream them",
    metric: "1.x",
    status: "stable API",
    chips: ["collect()", "collect_batch()", "visit()", "stream()", "WalkPool"],
  },
] as const;

export function Architecture() {
  return (
    <MonoChapter
      id="architecture"
      label="Architecture"
      title={<span id="fit">Two crates. Take only what you need.</span>}
      lead="The walker brings the matcher along. If your program already has the paths, use the matcher on its own."
    >
      <MonoLayerStack
        label="How Ferralk is built, from paths to API"
        layers={LAYERS}
        footerText="Ferralk is a Rust library. There is no npm package, command-line tool or C ABI, and it doesn’t read file contents or watch for changes."
        footerActions={
          <Link to="/architecture/decisions/" className={monoGhostButton}>
            Design decisions
          </Link>
        }
      />
    </MonoChapter>
  );
}

const POLICY_TERMS = [
  {
    term: "Errors next to the files",
    description: (
      <>
        <code>Collect</code> is the default: you get the files and a list of what went wrong. Use{" "}
        <code>Skip</code> to ignore unreadable folders or <code>Abort</code> to stop at the first.
      </>
    ),
  },
  {
    term: "Off until you ask",
    description:
      "Git ignore rules, following symlinks, metadata and sorting are separate switches. None of them is on by default.",
  },
  {
    term: "Stop when you have enough",
    description:
      "Take files one at a time from a stream, end a visit early, or cancel a running search from another thread.",
  },
  {
    term: "Search again without the setup",
    description: (
      <>
        An editor or a watch mode searches all day. A <code>WalkPool</code> keeps its threads
        between searches.
      </>
    ),
  },
];

export function Policy() {
  return (
    <MonoChapter
      id="policy"
      label="Walker options"
      title="What should your build do with an error?"
      lead="A code index can work with the folders it could read. A release build should probably stop. Ferralk tells you what it couldn’t read and leaves the choice to you."
    >
      <MonoWide>
        <MonoTerms prose columns={2} items={POLICY_TERMS} />
      </MonoWide>
      <MonoCredit>
        <Link to="/guide/usage/">Every default and the switch that changes it&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}
