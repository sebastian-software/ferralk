import type { ArdoMetaFunction } from "ardo/runtime";

import {
  MonoActions,
  MonoHeroInstall,
  MonoInterlude,
  MonoProductPage,
} from "ferramenta-family/monografie";
import { opening, speed as trays } from "ferramenta-family/photography/ferralk";
import { displayName, WORKSHOP } from "ferramenta-family/registry";

import { corpus, ferralk, published, speedTask } from "../components/home-data";
import { Architecture, Policy, Speed, Verification } from "../components/home-engine";
import { Finale } from "../components/home-finale";
import { Capabilities, Names, Patterns, Pruning } from "../components/home-reading";
import { FirstProgram } from "../components/stages";
import { rustVersion } from "../data/site.json";

// oxlint-disable-next-line react/only-export-components -- Ardo reads route metadata.
export const meta: ArdoMetaFunction = () => [
  { title: "Ferralk — The fastest pure-Rust glob matcher and walker" },
  {
    name: "description",
    content:
      "Pure-Rust glob matching and parallel file walking. Ferralk starts in the folders your glob names, keeps file names as bytes and follows .gitignore the way Git does.",
  },
];
// oxlint-disable-next-line react/only-export-components -- Ardo reads the route layout.
export const handle = { layout: "bare" };

const named = speedTask("roots");
const speedup = (published(named, "ignore-pruned") / published(named, "ferralk")).toFixed(1);

const COMMANDS = [
  {
    value: "walker",
    label: "Search folders",
    command: "cargo add ferralk",
    note: "The walker, with the matcher included.",
  },
  {
    value: "matcher",
    label: "Match paths",
    command: "cargo add ferralk-glob",
    note: "The matcher alone, for paths you already have.",
  },
];

const hero = {
  product: "ferralk",
  photo: opening,
  instrumentLabel: opening.alt,
  title: displayName(ferralk),
  subtitle: (
    <>
      The fastest <span className="fk-keep">pure-Rust</span> glob matcher and walker.
    </>
  ),
  pitch: (
    <>
      <p>
        On the Linux kernel, React and Home Assistant, Ferralk beat every Rust and Node.js library
        we measured. It starts in the folders your glob names and leaves the rest closed.
      </p>
      <MonoHeroInstall
        commands={COMMANDS.map(({ value, label, command }) => ({ id: value, label, command }))}
      />
    </>
  ),
  figures: [
    {
      value: `${speedup}×`,
      label: "as fast as the ignore crate pruned by hand, finding C files in two kernel folders",
      href: "#speed",
    },
    {
      value: corpus.cases.toLocaleString("en-US"),
      label: `recorded cases replayed on every pull request, ${String(corpus.git)} of them answered by Git`,
      href: "#verification",
    },
    {
      value: "0 unsafe",
      label: "blocks in the matcher; the crate forbids them",
      href: "#architecture",
    },
    {
      value: `Rust ${rustVersion}`,
      label: "or newer is all you need: no Zig toolchain, no C ABI",
      href: "#install",
    },
  ],
} as const;

const install = {
  label: "Installation",
  title: <span id="start">Start with a file list.</span>,
  lead: `Add the walker to search a project, or the matcher to filter paths you already have. Both need Rust ${rustVersion} or newer.`,
  commands: COMMANDS,
  after: <FirstProgram />,
};

export default function HomePage() {
  return (
    <MonoProductPage
      hero={hero}
      guide="/guide/getting-started/"
      install={install}
      finale={<Finale />}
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
      <Capabilities />
      <MonoInterlude {...trays} />
      <Speed />
      <Verification />
      <Architecture />
      <Patterns />
      <Names />
      <Policy />
    </MonoProductPage>
  );
}
