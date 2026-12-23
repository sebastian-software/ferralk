// cspell:words ferrolink
import type { MonoSourceLine } from "ferramenta-family/monografie";

import { family } from "ferramenta-family/registry";

import homeCode from "../data/home-code.json";
import homeSamples from "../data/home-samples.json";

/* Everything the homepage shows is generated, never edited by hand: the
   specimens and speed figures in app/data/home-samples.json
   (scripts/render-home-samples.mjs), the corpus counts in app/data/corpus.json
   and the highlighted Rust in app/data/home-code.json
   (scripts/write-site-data.mjs, at build time). */
export const samples = homeSamples;
export { default as corpus } from "../data/corpus.json";

type CodeSet = "bytes" | "matcher" | "scopes" | "walk";
/** The highlighted source of a specimen's query or pattern. */
export function codeFor(set: CodeSet, id: string): MonoSourceLine[] {
  const lines = (homeCode[set] as Record<string, MonoSourceLine[]>)[id];
  if (!lines) throw new Error(`Missing highlighted Rust for ${set}/${id}.`);
  return lines;
}
export const firstProgram: MonoSourceLine[] = homeCode.first;

/** The crate version that rendered the specimens. */
export const renderedWith = samples.renderedWith.ferralk;

export type SpeedTask = (typeof samples.speed.tasks)[number];
export function speedTask(id: string): SpeedTask {
  const found = samples.speed.tasks.find((entry) => entry.id === id);
  if (!found) throw new Error(`The speed data has no ${id} task.`);
  return found;
}
/** One library's published time; `column` is the project, or match before non-match. */
export function published(task: SpeedTask, id: string, column = 0) {
  const value = task.rows.find((row) => row.id === id)?.values[column];
  if (value == null) throw new Error(`No published ${task.id} time for ${id}.`);
  return value;
}
/** The C files the kernel search of the named folders finds. */
export const kernelMatches = matchesIn("linux");
function matchesIn(id: string) {
  const project = samples.speed.measured.repositories.find((entry) => entry.id === id);
  if (!project) throw new Error(`The speed data has no ${id} project.`);
  return project.named.matches;
}
export const formatTime = (value: number, unit: string) =>
  `${value.toLocaleString("en-US", { maximumFractionDigits: 2 })}\u00A0${unit}`;

const member = family.find((entry) => entry.name === "ferralk");
if (!member) throw new Error("Ferralk is missing from the family registry.");
export const ferralk = member;

const engine = family.find((entry) => entry.name === "ferrolink");
if (!engine?.uses?.includes("ferralk")) {
  throw new Error("The registry no longer says that Ferrolink uses Ferralk.");
}
export const ferrolink = engine;

const NUMBERS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
/** Small counts in words, as the reading text writes them. */
export const spelled = (count: number) => NUMBERS[count] ?? count.toLocaleString("en-US");
/** A counted noun at the start of a line: "Three files found". */
export function countOf(count: number, noun: string) {
  const words = `${spelled(count)} ${noun}${count === 1 ? "" : "s"}`;
  return `${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}
