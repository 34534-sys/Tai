import { run } from "./tai.js";

// The first lines go at once, because a program without end sends nothing later. Many lines go
// together, or they would keep the page busy.
const ALONE = 64;
let lines = 0;
let waiting = "";
let last = 0;
const send = () => {
  if (waiting) postMessage({ text: waiting });
  waiting = "";
  last = performance.now();
};
onmessage = async ({ data }) => {
  const module = await WebAssembly.compileStreaming(fetch("./tai.wasm"));
  postMessage({ started: true });
  const error = await run(module, data.source, data.thai, (text) => {
    waiting += text;
    if (lines++ < ALONE || performance.now() - last > 50 || waiting.length > 1 << 16) send();
  });
  send();
  postMessage({ done: true, error });
};
