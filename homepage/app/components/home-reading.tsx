import { ArdoLink as Link } from "ardo/runtime";
import { MonoCredit, MonoPassage, MonoSection } from "ferramenta-family/monografie";

import { registryNote } from "./home-data";
import { BytesSpecimen, MatcherSpecimen, WalkSpecimen } from "./walk-specimens";

/* The homepage's specimen chapters: pruning in Rust, glob rules, byte names. */

export function Pruning() {
  return (
    <MonoSection
      id="example"
      title="Read the pattern first. Leave the rest closed."
      standfirst="Most walkers list every folder and filter afterward. Ferralk pulls fixed roots from your glob and skips subtrees that cannot match before touching disk."
    >
      <MonoPassage
        note={{
          side: "right",
          term: "Ignore rules",
          children:
            "Opt-in .gitignore and .ignore rules close ignored trees like node_modules before their contents are read.",
        }}
      >
        <p>
          A pattern like <code>{"{src,packages}/**/*.{ts,tsx}"}</code> already says where matches
          can live. Switch the query below to compare what Ferralk finds — and which unreadable
          folders it never even opens.
        </p>
      </MonoPassage>
      <WalkSpecimen />
      <MonoCredit>
        <Link to="/guide/usage/">Matching, defaults and error handling</Link>
      </MonoCredit>
    </MonoSection>
  );
}

export function Explainer() {
  return (
    <MonoSection
      id="overview"
      title="Shell semantics, zero surprises."
      standfirst="A single * stays inside one folder. The walker enables recursive **, brace alternatives and extglobs by default. Wildcards skip leading dots unless you enable hidden-name matching."
    >
      <MonoPassage
        note={{
          side: "right",
          term: "Path component",
          children:
            "One folder or file name between slashes. Single * never crosses /, so src/components/button.tsx takes **.",
        }}
      >
        <p>
          The standalone matcher requires you to enable recursive <code>**</code>, braces and
          extglobs. The specimen below uses <code>PatternOptions::walker()</code> to enable all
          three.
        </p>
      </MonoPassage>
      <MatcherSpecimen />
      <MonoCredit>
        <Link to="/guide/usage/#match-paths-deliberately">
          Match paths you already hold with ferralk-glob
        </Link>
      </MonoCredit>
    </MonoSection>
  );
}

export function Names() {
  const note = registryNote("A file name is not always a string");
  return (
    <MonoSection
      id="names"
      title="Raw bytes in. Real paths out."
      standfirst="Most file names are valid UTF-8. The ones that are not still belong to real files — and lossy text conversion merges them into one name."
    >
      <MonoPassage note={{ side: "right", term: note.title, children: note.body }}>
        <p>
          Ferralk matches raw bytes on Unix and a lossless encoding on Windows, never converting
          paths through UTF-8 first. Every path the walker returns can be opened back, and distinct
          files stay distinct.
        </p>
      </MonoPassage>
      <BytesSpecimen />
      <MonoCredit>
        <Link to="/reference/patterns/">The path contract</Link>
      </MonoCredit>
    </MonoSection>
  );
}
