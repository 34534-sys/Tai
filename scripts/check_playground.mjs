// Runs the small programs of tests/cases in the WebAssembly of the page, and compares what they
// print with what is recorded. node scripts/check_playground.mjs [dist/playground]
import { readFileSync, readdirSync } from "node:fs";
import { run } from "../playground/tai.js";

const root = new URL("../", import.meta.url);
const out = process.argv[2] ? `${process.argv[2]}/tai.wasm` : new URL("dist/playground/tai.wasm", root);
const module = await WebAssembly.compile(readFileSync(out));
const count = { same: 0, away: 0, wrong: 0 };
for (const kind of ["ok", "whole", "bad"]) {
  const dir = new URL(`tests/cases/${kind}/`, root);
  for (const file of readdirSync(dir).filter((f) => f.endsWith(".tai"))) {
    const source = readFileSync(new URL(file, dir), "utf8");
    const wanted = readFileSync(new URL(file.replace(".tai", ".txt"), dir), "utf8");
    let text = "";
    const error = await run(module, source, false, (x) => (text += x));
    // Files and databases are not here, and a program is one file.
    if (/does not work on this page/.test(error)) {
      count.away += 1;
      continue;
    }
    const got = kind === "bad" ? error : text.replace(/^note: .*\n/gm, "") + error;
    if (got.trim() === wanted.trim()) count.same += 1;
    else {
      count.wrong += 1;
      console.log(`${kind}/${file}\n--- wanted\n${wanted}--- got\n${got}\n`);
    }
  }
}
// Errors in Thai, and a program that calls itself without end.
const thai = await run(module, "print(x)", true, () => {});
const deep = await run(module, "fn f(n) = f(n + 1) + 1\nprint(f(1))", false, () => {});
for (const [got, wanted] of [[thai, "บรรทัด 1: ไม่รู้จักชื่อ 'x'"], [deep, "call depth exceeded"]]) {
  if (!got.includes(wanted)) {
    count.wrong += 1;
    console.log(`wanted ${wanted}, got ${got}`);
  }
}
console.log(count);
process.exit(count.wrong ? 1 : 0);
