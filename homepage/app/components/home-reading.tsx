import { ArdoLink as Link } from "ardo/runtime";
import { MonoChapter, MonoCredit } from "ferramenta-family/monografie";
import { names, pattern, roots } from "ferramenta-family/photography/ferralk";

import { BytesSpecimen, MatcherSpecimen, WalkSpecimen } from "./walk-specimens";

export function Pruning() {
  return (
    <MonoChapter
      id="example"
      label="01 / Search scope"
      tone="sheet"
      title="Which folders can stay closed?"
      photo={{ ...roots, position: "right" }}
      lead={
        <>
          <p>
            Ask for TypeScript files in <code>src</code> and <code>packages</code>. Ferralk can
            start there because the pattern names both folders. A locked database directory
            elsewhere in the project never gets in the way.
          </p>
          <p>
            Switch to the whole project. You’ll find one more file and get a permission error. Turn
            off ignore rules to see what the vendor folder adds.
          </p>
        </>
      }
    >
      <WalkSpecimen />
      <MonoCredit>
        <Link to="/guide/usage/">Matching, defaults and error handling&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}

export function Explainer() {
  return (
    <MonoChapter
      id="overview"
      label="03 / Glob patterns"
      title="How far does a star reach?"
      photo={{ ...pattern, position: "right" }}
      lead={
        <>
          <p>
            A glob is a short way to describe a set of paths. <code>*.ts</code> matches a TypeScript
            file in the current folder. Add <code>**/</code> and the same search reaches into
            subfolders too.
          </p>
          <p>
            Try braces to include two extensions, or exclude test files with <code>!(…)</code>. The
            walker enables these features by default. This standalone matcher uses{" "}
            <code>PatternOptions::walker()</code> for the same behavior.
          </p>
        </>
      }
    >
      <MatcherSpecimen />
      <MonoCredit>
        <Link to="/guide/usage/#match-paths-deliberately">
          Match paths you already hold with ferralk-glob&nbsp;→
        </Link>
      </MonoCredit>
    </MonoChapter>
  );
}

export function Names() {
  return (
    <MonoChapter
      id="names"
      label="05 / Native paths"
      title="Two files. One misleading name."
      photo={{ ...names, position: "left" }}
      lead={
        <>
          <p>
            The last byte on these cards differs. Decode both as UTF-8 and replace invalid bytes
            with the same symbol, and the difference disappears.
          </p>
          <p>
            Ferralk matches raw bytes on Unix and a lossless encoding on Windows. The path you get
            back still identifies the file you found. Compare the two Latin-1 names below.
          </p>
        </>
      }
    >
      <BytesSpecimen />
      <MonoCredit>
        <Link to="/reference/patterns/">How Ferralk handles paths&nbsp;→</Link>
      </MonoCredit>
    </MonoChapter>
  );
}
