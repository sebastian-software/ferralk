import type { ReactNode } from "ardo/react";

import { useState } from "ardo/react";
import {
  MonoRaceChart,
  type MonoRaceRow,
  MonoSegmented,
  MonoTableViewport,
} from "ferramenta-family/monografie";

import { EvidenceDialog } from "./evidence-dialog";
import { formatTime, published, samples, type SpeedTask, speedTask } from "./home-data";

/* Time for the same work, relative to Ferralk, from the published tables in
   docs/benchmark-evidence.md via app/data/home-samples.json. */

const { repositories } = samples.speed.measured;

/** The bars of each task. The dialog lists every published library. */
const TASKS = [
  {
    id: "roots",
    label: "Search named folders",
    bars: ["zlob", "ignore-pruned", "tinyglobby", "fast-glob-node", "glob", "jwalk"],
  },
  {
    id: "tree",
    label: "Search every folder",
    bars: ["zlob", "ignore", "tinyglobby", "fast-glob-node", "glob", "jwalk"],
  },
  {
    id: "match",
    label: "Match one path",
    bars: ["zlob", "wax", "globset", "picomatch", "fast-glob", "glob"],
  },
] as const;
type Task = (typeof TASKS)[number];

const kindOf = ({ kind }: { kind: string }) => (kind === "own" ? "Rust" : kind);
const subOf = (row: SpeedTask["rows"][number]) =>
  row.note === undefined ? kindOf(row) : `${kindOf(row)}, ${row.note}`;

/** Ferralk first, then the others from fastest to slowest. A library that wasn't timed has no bar. */
function rowsFor(task: Task, column: number): MonoRaceRow[] {
  const data = speedTask(task.id);
  const own = published(data, "ferralk", column);
  const bars: readonly string[] = task.bars;
  const others = data.rows.flatMap((row) => {
    const value = row.values[column];
    if (!bars.includes(row.id) || value == null) return [];
    return [
      {
        id: row.id,
        label: row.label,
        sub: `${subOf(row)} · ${formatTime(value, data.unit)}`,
        value: value / own,
      },
    ];
  });
  others.sort((a, b) => a.value - b.value);
  return [
    {
      id: "ferralk",
      label: "Ferralk",
      sub: `Rust · ${formatTime(own, data.unit)}`,
      value: 1,
      own: true,
    },
    ...others,
  ];
}

/** Every published time of one task. */
function Figures({ task, columns }: { task: SpeedTask; columns: readonly string[] }) {
  return (
    <MonoTableViewport aria-label={`Published times, ${task.id}`}>
      <table className="mono-table fk-figures">
        <thead>
          <tr>
            <th scope="col">Library</th>
            {columns.map((column) => (
              <th key={column} scope="col" className="mono-num">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {task.rows.map((row) => (
            <tr key={row.id}>
              <th scope="row">
                {row.label} <small>{subOf(row)}</small>
              </th>
              {columns.map((column, index) => {
                const value = row.values[index];
                return (
                  <td key={column} className="mono-num">
                    {value == null ? "not timed" : formatTime(value, task.unit)}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </MonoTableViewport>
  );
}

function EveryFigure() {
  const projects = repositories.map(({ label }) => label);
  return (
    <>
      <h4 className="fk-heading">Search named folders</h4>
      <Figures task={speedTask("roots")} columns={projects} />
      <h4 className="fk-heading">Search every folder</h4>
      <Figures task={speedTask("tree")} columns={projects} />
      <h4 className="fk-heading">Match one path</h4>
      <Figures task={speedTask("match")} columns={["Match", "Non-match"]} />
    </>
  );
}

export type SpeedComparisonProps = {
  /** The measuring conditions, shown in their own dialog. */
  conditions: ReactNode;
  /** The way to the full report. */
  report: ReactNode;
};

/** The two dialogs behind the chart: every figure, and how they were measured. */
function Evidence({ conditions }: Pick<SpeedComparisonProps, "conditions">) {
  return (
    <>
      <EvidenceDialog
        action="Every figure"
        title="Every published time"
        subtitle="Lower is better. All walkers that run in parallel used four threads."
      >
        <EveryFigure />
      </EvidenceDialog>
      <EvidenceDialog
        action="How we measured"
        title="How we measured"
        subtitle="One Linux runner, a warm cache and the median of three jobs."
      >
        {conditions}
      </EvidenceDialog>
    </>
  );
}

/** One bar per library for the chosen task and project, on a scale that fits the slowest. */
export function SpeedComparison({ conditions, report }: SpeedComparisonProps) {
  const [taskId, setTaskId] = useState<string>(TASKS[0].id);
  const [project, setProject] = useState(repositories[0]?.id ?? "");
  const task = TASKS.find((entry) => entry.id === taskId) ?? TASKS[0];
  const matching = task.id === "match";
  const column = matching ? 0 : repositories.findIndex((entry) => entry.id === project);
  const where = matching ? "" : ` in ${repositories[column]?.label ?? ""}`;
  return (
    <div className="fk-race">
      <MonoRaceChart
        title="Time for the same work"
        description={
          matching
            ? "Ferralk is 1×, and a shorter bar took less time. Each library compiled the pattern in advance, except fast-glob, which reads it on every call."
            : "Ferralk is 1×, and a shorter bar took less time. Every library had to find the same files before we timed it."
        }
        ariaLabel={`Time relative to Ferralk, ${task.label.toLowerCase()}${where}`}
        rows={rowsFor(task, column)}
        controls={
          <>
            <MonoSegmented
              label="Task"
              value={task.id}
              options={TASKS.map(({ id, label }) => ({ value: id, label }))}
              onChange={setTaskId}
            />
            {!matching && (
              <MonoSegmented
                label="Project"
                value={project}
                options={repositories.map(({ id, label }) => ({ value: id, label }))}
                onChange={setProject}
              />
            )}
          </>
        }
        actions={<Evidence conditions={conditions} />}
        reportLink={report}
      />
    </div>
  );
}
