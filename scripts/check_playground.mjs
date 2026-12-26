// Runs the small programs of tests/cases, and the examples that need no file, in the WebAssembly of the page, and compares what they
// print with what is recorded. node scripts/check_playground.mjs [target/playground]
import { readFileSync, readdirSync } from "node:fs";
import { run } from "../playground/tai.js";

const root = new URL("../", import.meta.url);
const out = process.argv[2] ? `${process.argv[2]}/tai.wasm` : new URL("target/playground/tai.wasm", root);
const module = await WebAssembly.compile(readFileSync(out));
const count = { same: 0, away: 0, wrong: 0 };
const list = (path) => readdirSync(new URL(path, root));
const programs = ["ok", "whole", "bad"].flatMap((kind) =>
  list(`tests/cases/${kind}/`)
    .filter((f) => f.endsWith(".tai"))
    .map((f) => [`tests/cases/${kind}/${f}`, `tests/cases/${kind}/${f.replace(".tai", ".txt")}`]),
);
for (const f of list("tests/golden/")) {
  programs.push([`examples/${f.replace(".txt", ".tai")}`, `tests/golden/${f}`]);
}
// The last digits after many steps may differ, as between processors. Clocks always do.
const number = /-?\d+\.?\d*(?:e[+-]?\d+)?/g;
const near = (a, b) => {
  if (a === b) return true;
  const [xs, ys] = [a.match(number) ?? [], b.match(number) ?? []];
  if (a.replace(number, "") !== b.replace(number, "") || xs.length !== ys.length) return false;
  return xs.every((x, i) => Math.abs(x - ys[i]) <= 1e-5 + 1e-4 * Math.abs(ys[i]));
};
const lines = (text) => text.trim().split("\n").filter((x) => !x.startsWith("elapsed ms"));
for (const [file, answer] of programs) {
  const [source, wanted] = [file, answer].map((f) => readFileSync(new URL(f, root), "utf8"));
  let text = "";
  const error = await run(module, source, false, (x) => (text += x));
  // Files and databases are not here, and a program is one file.
  if (/does not work on this page/.test(error)) {
    count.away += 1;
    continue;
  }
  const got = file.includes("/bad/") ? error : text.replace(/^note: .*\n/gm, "") + error;
  const [x, y] = [lines(got), lines(wanted)];
  const same = file.startsWith("examples/")
    ? x.length === y.length && x.every((line, i) => near(line, y[i]))
    : got.trim() === wanted.trim();
  if (same) count.same += 1;
  else {
    count.wrong += 1;
    console.log(`${file}\n--- wanted\n${wanted}--- got\n${got}\n`);
  }
}
// Errors in Thai, and a program that calls itself without end,
// which the browser may stop first.
const thai = await run(module, "print(x)", true, () => {});
const deep = await run(module, "fn f(n) = f(n + 1) + 1\nprint(f(1))", false, () => {});
for (const [got, wanted] of [[thai, "บรรทัด 1: ไม่รู้จักชื่อ 'x'"], [deep.replace("functions call each other too deeply", "call depth exceeded"), "call depth exceeded"]]) {
  if (!got.includes(wanted)) {
    count.wrong += 1;
    console.log(`wanted ${wanted}, got ${got}`);
  }
}
console.log(count);
process.exit(count.wrong ? 1 : 0);
