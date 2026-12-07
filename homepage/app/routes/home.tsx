import type { ArdoMetaFunction } from "ardo/runtime";

import { Fragment } from "ardo/react";
import { ArdoLink as Link } from "ardo/runtime";
import {
  MonoAction,
  MonoClosing,
  MonoColophon,
  MonoEngraving,
  MonoOpening,
} from "ferramenta-family/monografie";
import { WORKSHOP } from "ferramenta-family/registry";

import { corpus, ferralk, lowerFirst, samples } from "../components/home-data";
import { Fit, Policy, Speed, Verification } from "../components/home-engine";
import { Explainer, Names, Pruning } from "../components/home-reading";
import { rustVersion, version } from "../data/site.json";

// oxlint-disable-next-line react/only-export-components -- Ardo reads route metadata.
export const meta: ArdoMetaFunction = () => [
  { title: "Ferralk — Find files. Skip whole folders." },
  {
    name: "description",
    content:
      "Pure-Rust glob matcher and parallel file walker. Prune folders from your pattern before opening them, preserve native byte filenames and outpace ignore, walkdir and zlob.",
  },
];
// oxlint-disable-next-line react/only-export-components -- Ardo reads the route layout.
export const handle = { layout: "bare" };

const releaseLine = version.split(".").slice(0, 2).join(".");
const { measured, tasks } = samples.speed;
const rootsTask = tasks.find((task) => task.id === "roots");
const matchTask = tasks.find((task) => task.id === "match");
const ignoreRoots = rootsTask?.rows.find((row) => row.id === "ignore");
if (!rootsTask || !matchTask || !ignoreRoots) {
  throw new Error("Homepage speed highlights are missing from home-samples.json.");
}
const kernelFiles = measured.repository.files.toLocaleString("en-US");
const rootsTime = `${rootsTask.ferralk.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${rootsTask.unit}`;
const matchTime = `${matchTask.ferralk.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${matchTask.unit}`;
const ignoreSpeedup = `${ignoreRoots.ratio.toFixed(1)}×`;

function Actions() {
  return (
    <>
      <MonoAction href="/guide/getting-started/" primary detail="cargo add ferralk">
        Start with Rust
      </MonoAction>
      <MonoAction href="/guide/usage/#match-paths-deliberately" detail="cargo add ferralk-glob">
        Match paths only
      </MonoAction>
    </>
  );
}

function Opening() {
  return (
    <MonoOpening
      product="ferralk"
      instrumentLabel="Ferralk's instrument: a steel rail with an engraved scale that forks into three branches, each ending at a tabbed file leaf. A rust-brown arm pivots from the fork toward one branch, and a dark block stops the lower branch halfway."
      kicker={`Ferralk ${releaseLine}, ${lowerFirst(ferralk.what)} for Rust`}
      title="Find files. Skip whole folders."
      subtitle="Parallel glob walking in pure Rust, pruned before a folder opens."
      standfirst={`Ferralk reads your glob pattern first, skips every folder that cannot match, and walks the rest in parallel. In a ${kernelFiles}-file ${measured.repository.label} checkout, a query limited to fs and net took ${rootsTime}, ${ignoreSpeedup} as fast as ignore. Ferralk preserves native byte paths and has no C or Zig dependencies.`}
      actions={<Actions />}
      facts={[
        {
          value: <em>{rootsTime}</em>,
          label: "search limited to the Linux kernel's fs and net folders",
        },
        {
          value: <em>{matchTime}</em>,
          label: "per path match in pure Rust, zero unsafe code in the matcher",
        },
        {
          value: <em>{corpus.cases.toLocaleString("en-US")}</em>,
          label: "checked-in conformance cases against zlob, Git and fast-glob",
        },
        {
          value: `Rust ${rustVersion}+`,
          label: "2 crates, raw byte paths, MIT or Apache-2.0",
        },
      ]}
    />
  );
}

// Keys are written out: minified builds do not keep function names.
const chapters = [
  { key: "pruning", Chapter: Pruning },
  { key: "speed", Chapter: Speed },
  { key: "explainer", Chapter: Explainer },
  { key: "policy", Chapter: Policy },
  { key: "names", Chapter: Names },
  { key: "verification", Chapter: Verification },
  { key: "fit", Chapter: Fit },
];

/** Where Ferralk comes from, and who makes it. */
function Origin() {
  return (
    <section aria-label="Origin">
      <div className="mono-axis">
        <MonoColophon>
          {ferralk.proof} It is one of the Ferramenta engines, made by {WORKSHOP.name} in{" "}
          {WORKSHOP.place}.
        </MonoColophon>
      </div>
    </section>
  );
}

export default function HomePage() {
  return (
    <>
      <Opening />
      {chapters.map(({ key, Chapter }, index) => (
        <Fragment key={key}>
          <MonoEngraving seed={index + 1} />
          <Chapter />
        </Fragment>
      ))}
      <MonoEngraving seed={chapters.length + 1} />
      <Origin />
      <div id="start">
        <MonoClosing
          title="Start with a faster file list."
          standfirst="Add ferralk for parallel disk search, or ferralk-glob for standalone path matching. Familiar glob syntax, pure Rust, zero C toolchain."
          actions={<Actions />}
          links={
            <>
              <a href="https://github.com/sebastian-software/ferralk">GitHub repository</a>
              <Link to="/guide/getting-started/">Documentation</Link>
              <a href="https://docs.rs/ferralk">API reference</a>
              <a href={WORKSHOP.consulting}>Integration and support</a>
            </>
          }
        />
      </div>
    </>
  );
}
