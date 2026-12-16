import type { ArdoMetaFunction } from "ardo/runtime";

import { MonoActions, MonoProductPage } from "ferramenta-family/monografie";
import { opening } from "ferramenta-family/photography/ferralk";
import { displayName, WORKSHOP } from "ferramenta-family/registry";

import { ferralk, samples } from "../components/home-data";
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
const ignoreRoots = rootsTask?.rows.find((row) => row.id === "ignore");
if (!rootsTask || !ignoreRoots) throw new Error("Missing named folder benchmark.");
const speedup = ignoreRoots.ratio.toFixed(1);
const rootsTime = `${rootsTask.ferralk.toLocaleString("en-US", { maximumFractionDigits: 2 })} ${rootsTask.unit}`;

const install = {
  label: "08 / Installation",
  title: <span id="start">Start with a file list.</span>,
  lead: (
    <>
      Both crates use pure Rust and require Rust {rustVersion} or newer. Choose the walker to search
      a project or the matcher to filter paths you already have.
    </>
  ),
  commands: [
    {
      value: "walker",
      label: "Search folders",
      command: "cargo add ferralk",
      note: "Includes the pattern matcher.",
    },
    {
      value: "matcher",
      label: "Match paths",
      command: "cargo add ferralk-glob",
      note: "Match in memory without touching disk.",
    },
  ],
};
export default function HomePage() {
  return (
    <MonoProductPage
      hero={{
        product: "ferralk",
        photo: opening,
        instrumentLabel: opening.alt,
        kicker: `${ferralk.what} · ${releaseLine} · Rust`,
        title: displayName(ferralk),
        subtitle: "Give your build a head start.",
        pitch: (
          <>
            Looking for source files? Ferralk starts in the folders your glob names and searches
            them in parallel. On our Linux kernel checkout, it found the C files under{" "}
            <code>fs</code> and <code>net</code> {speedup}× as fast as the <code>ignore</code>{" "}
            crate. <a href="#example">See which folders it skips&nbsp;↓</a>
          </>
        ),
      }}
      guide="/guide/getting-started/"
      install={install}
      links={
        <MonoActions>
          <a href="/guide/getting-started/">Rust guide&nbsp;→</a>
          <a href="/guide/usage/#match-paths-deliberately">Matcher guide&nbsp;→</a>
          <a href="https://docs.rs/ferralk">API reference&nbsp;↗</a>
          <a href={ferralk.repo}>GitHub&nbsp;↗</a>
          <a href={WORKSHOP.consulting}>Integration and support&nbsp;↗</a>
        </MonoActions>
      }
    >
      <Pruning />
      <Speed
        summary={
          <>
            On a {measured.repository.files.toLocaleString("en-US")}-file{" "}
            {measured.repository.label} checkout, Ferralk found the C sources under <code>fs</code>{" "}
            and <code>net</code> in {rootsTime}. That’s {speedup}× as fast as the{" "}
            <code>ignore</code> crate in this run.
          </>
        }
      />
      <Explainer />
      <Policy />
      <Names />
      <Verification />
      <Fit />
    </MonoProductPage>
  );
}
