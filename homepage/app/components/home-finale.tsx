// cspell:words Dmitriy Kovalenko Ferrolink
import { MonoEcosystemFinale, MonoPhotograph, MonoSpread } from "ferramenta-family/monografie";
import { opening } from "ferramenta-family/photography/ferralk";
import { toolHref } from "ferramenta-family/registry";

import { corpus, ferralk, ferrolink, formatTime, samples } from "./home-data";

const { palamedes } = samples;
const file = (path: string) => `${ferralk.repo}/blob/main/${path}`;

function Provenance() {
  return (
    <MonoSpread layout="balanced">
      <div>
        <h3>An independent project</h3>
        <p>
          Ferralk’s matcher and walker are inspired by{" "}
          <a href="https://github.com/dmtrKovalenko/zlob">zlob {corpus.zlobVersion}</a> by Dmitriy
          Kovalenko, which is available under the MIT license. Ferralk is not source compatible with
          it. We keep a <a href={file("docs/zlob-1.6.3-reference.md")}>frozen reference</a> and
          check Ferralk’s behavior against it. Full attribution is in the{" "}
          <a href={file("NOTICE")}>NOTICE file</a>.
        </p>
        <p>
          Ferralk itself is available under the <a href={file("LICENSE-MIT")}>MIT license</a> or the{" "}
          <a href={file("LICENSE-APACHE")}>Apache License 2.0</a>, whichever you prefer.
        </p>
        <p>
          Our link checker <a href={toolHref(ferrolink)}>Ferrolink</a> uses Ferralk to list the
          files of a finished website.
        </p>
      </div>
      <MonoPhotograph
        {...opening}
        placement="side"
        alt="The card file from the top of the page: one drawer open, the other closed."
      />
    </MonoSpread>
  );
}

/** The light closing band: where Ferralk comes from, who builds on it and who makes it. */
export function Finale() {
  return (
    <MonoEcosystemFinale
      id="work"
      product="ferralk"
      title="Inspired by zlob. Checked against Git."
      lead="zlob showed how fast a file search can be when it works on bytes. Ferralk brings that approach to Rust, without Zig or a C ABI."
      provenance={<Provenance />}
      applicationsTitle="In use at Palamedes"
      applicationsLead={`Finding the source files in its own repository took Palamedes ${formatTime(palamedes.before, "ms")} before the switch and ${formatTime(palamedes.ferralk, "ms")} with Ferralk. Most of that comes from leaving node_modules closed; the ignore crate, pruned by hand, needed ${formatTime(palamedes.prunedIgnore, "ms")}.`}
      enginesTitle="More engines from the Ferramenta family"
      enginesLead="Each one does a single job for developer tools, in Rust."
      workshopTitle="Who makes Ferralk"
      workshopLead="We build open-source developer tools, and we help teams put them to work."
    />
  );
}
