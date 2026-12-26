// Runs one program. The page does it in a worker, and the test in Node.
export async function run(module, source, thai, print) {
  let memory;
  const text = new TextDecoder();
  const env = {
    tai_print: (at, length) =>
      print(text.decode(new Uint8Array(memory.buffer, at, length), { stream: true })),
    tai_now: () => performance.now(),
    // The browser gives no more than this at once.
    tai_random: (at, length) => {
      for (let i = 0; i < length; i += 65536) {
        const room = new Uint8Array(memory.buffer, at + i, Math.min(65536, length - i));
        crypto.getRandomValues(room);
      }
    },
  };
  // What is left of databases is never called.
  for (const { module: from, name } of WebAssembly.Module.imports(module)) {
    if (from === "env" && !(name in env)) {
      env[name] = () => {
        throw new Error(`${name} is not here`);
      };
    }
  }
  const { exports } = await WebAssembly.instantiate(module, { env });
  memory = exports.memory;
  const bytes = new TextEncoder().encode(source);
  const room = exports.tai_room(bytes.length);
  new Uint8Array(memory.buffer, room, bytes.length).set(bytes);
  let at;
  try {
    at = exports.tai_run(room, bytes.length, thai);
  } catch (e) {
    const deep = e instanceof RangeError;
    if (thai) return deep ? "ฟังก์ชันเรียกกันซ้อนลึกเกินไป" : "โปรแกรมใช้หน่วยความจำมากเกินไป";
    return deep ? "functions call each other too deeply" : "the program needs too much memory";
  }
  if (!at) return "";
  const all = new Uint8Array(memory.buffer, at);
  return new TextDecoder().decode(all.subarray(0, all.indexOf(0)));
}
