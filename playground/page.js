const examples = {
  "สวัสดี": 'ชื่อ = "ไทย"\nprint(f"สวัสดี {ชื่อ}")\nfor i in 1..4 { print(i, i * i) }\n',
  "ราคาและส่วนลด":
    'fn total(price: Float64, count: Int) -> Float64 {\n    sum = price * f64(count)\n    if sum >= 1000.0 { return sum * 0.9 }\n    return sum\n}\nfor count in [1, 5, 20] {\n    print(count, "ชิ้น", fixed(total(99.5, count), 2), "บาท")\n}\n',
  "รูปทรง (enum และ match)":
    'enum Shape { Circle(r: Float64), Rect(w: Float64, h: Float64), Empty }\nfn area(s: Shape) -> Float64 {\n    match s {\n        Circle(r) { return 3.14159 * r * r }\n        Rect(w, h) { return w * h }\n        Empty { return 0.0 }\n    }\n}\nfor s in [Circle(2.0), Rect(3.0, 4.5), Empty] { print(s, "พื้นที่", area(s)) }\n',
  "นับคำ":
    'text = "แมว หมา แมว นก หมา แมว"\nvar count = {}\nfor word in split(text, " ") {\n    if has(count, word) { count[word] += 1 } else { count[word] = 1 }\n}\nfor word, n in count { print(word, n) }\n',
  "จำนวนเฉพาะ":
    "fn is_prime(n: Int) -> Bool {\n    var i = 2\n    while i * i <= n {\n        if n % i == 0 { return false }\n        i += 1\n    }\n    return n > 1\n}\nprint(filter([2, 9, 11, 15, 97, 100], is_prime))\n",
};
const find = (id) => document.getElementById(id);
const [source, output, runs, stops, state, pick, language] = [
  "source", "output", "run", "stop", "state", "pick", "language",
].map(find);
let worker;
let timer;
const MOST = 200_000;

for (const name of Object.keys(examples)) pick.add(new Option(name, name));
source.value = examples[pick.value];
pick.onchange = () => {
  source.value = examples[pick.value];
  output.textContent = "";
  state.textContent = "";
};
const end = (text) => {
  worker?.terminate();
  worker = undefined;
  clearTimeout(timer);
  runs.disabled = false;
  stops.disabled = true;
  state.textContent = text;
};
const show = (text, wrong) => {
  const part = document.createElement(wrong ? "strong" : "span");
  part.textContent = text;
  output.append(part);
  output.scrollTop = output.scrollHeight;
};
const start = () => {
  if (worker) return;
  output.textContent = "";
  let shown = 0;
  runs.disabled = true;
  stops.disabled = false;
  state.textContent = "กำลังเตรียม";
  worker = new Worker("./worker.js", { type: "module" });
  worker.onerror = () => end("เปิดตัวรันไม่ได้ ลองโหลดหน้านี้ใหม่");
  worker.onmessage = ({ data }) => {
    if (data.started) {
      state.textContent = "กำลังรัน";
      timer = setTimeout(() => (state.textContent = "ยังรันอยู่ กดหยุดได้"), 3000);
    }
    if (data.text) {
      shown += data.text.length;
      show(data.text);
      if (shown > MOST) return end("หยุดแล้ว เพราะพิมพ์มากเกินกว่าที่หน้านี้แสดงได้");
    }
    if (data.done) {
      if (data.error) show(data.error, true);
      end(data.error ? "มีข้อผิดพลาด" : "จบแล้ว");
    }
  };
  worker.postMessage({ source: source.value, thai: language.value === "th" });
};
runs.onclick = start;
stops.onclick = () => end("หยุดแล้ว");
source.onkeydown = (e) => {
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    start();
  }
};
