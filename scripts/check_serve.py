#!/usr/bin/env python3
"""Send the same random HTTP requests, most of them wrong, to a server of the Rust core and to one made by Tai.

usage: TAI_MAKER=MAKER check_serve.py TAI [FIRST_SEED [SEEDS]]    with the same TAI_CPU and TAI_GUARD as check_lower.py
"""
import os
import pathlib
import random
import re
import socket
import subprocess as sp
import sys
import tempfile
import threading

import check_lower

home = pathlib.Path(__file__).resolve().parents[1]
tai, maker = (pathlib.Path(x).resolve() for x in (sys.argv[1], os.environ["TAI_MAKER"]))
first, count = (int(x) for x in (sys.argv[2:4] + ["1", "20"][len(sys.argv) - 2:])[:2])
cpu = os.environ.get("TAI_CPU") or "arm64"
guard = "-guard" if os.environ.get("TAI_GUARD") else ""
REQUESTS = 60

API = '''struct Page { status: Int, json: Bool, body: String, format: String }
struct Odd { status: String, json: Bool, body: String }
fn deep(n: Int) -> Int {
    if n == 0 { return parse_int("x") }
    return deep(n - 1) + 1
}
fn api(REQ {
    p = req.path
    if p == "/echo" { return json_response(200, req) }
    if p == "/text" { return text_response(201, req.method + req.query + req.body) }
    if p == "/code" { return text_response(parse_int(req.query), "ผล") }
    if p == "/html" { return html_response(200, html_page("ก", [element("p", {}, req.body)])) }
    if p == "/css" { return css_response(200, "p { color: red }") }
    if p == "/none" { return {"status": 200} }
    if p == "/odd" { return {"status": 200, "json": 1, "body": ""} }
    if p == "/own" { return {"status": 299, "json": true, "body": "{}", "format": 5} }
    if p == "/low" { return {"status": 199, "json": true, "body": "{}"} }
    if p == "/div" { return json_response(200, 1 / len(req.query)) }
    if p == "/deep" { return json_response(200, deep(5)) }
    if p == "/json" { return json_response(200, json_decode(req.body)) }
    if p == "/head" { return text_response(200, req.headers["x-one"]) }
    if p == "/try" { return json_response(200, attempt(deep(2)).error) }
    if p == "/say" {
        print("said", len(req.body))
        return text_response(204, "x")
    }
MORE    return text_response(404, p)
}
print("start")
serve_n(0, COUNT, api)
print("end")
'''
MORE = '''    if p == "/page" { return Page(203, false, "x", "html") }
    if p == "/bad" { return Odd("a", false, "x") }
    if p == "/number" { return 5 }
    if p == "/nothing" { return na() }
    if p == "/words" { return "x" }
'''
PATHS = ["/echo"] * 6 + ["/text", "/html", "/css", "/none", "/odd", "/own", "/low", "/div", "/deep", "/json",
         "/head", "/try", "/say", "/page", "/bad", "/number", "/nothing", "/words", "/", "/a'b\"c\\d", "/%20"]


def request(r):
    """Bytes with PORT where the port goes."""
    method = r.choice(["GET"] * 5 + ["POST"] * 5 + ["HEAD", "PUT", "PATCH", "DELETE", "OPTIONS"])
    path = r.choice(PATHS)
    query = r.choice(["", "", "?", "?a=1&b=2", "?a?b", "?%E0%B8%81"])
    if r.random() < 0.06:
        path, query = "/code", "?%d" % r.choice([200, 204, 205, 304, 404, 500, 599, 199, 600, 418])
    body = r.choice([b"", b"abc", "ไทย".encode(), b'{"a":[1,2.5,null],"b":"\\u0e01"}', b"{", b"x" * r.randrange(3000),
                     "ก".encode() * r.randrange(9000), b"\xff\xfe", b"a\0b", b"\r\n\r\n", bytes(r.randrange(256) for _ in range(20))])
    lines = [b"Host: " + r.choice([b"127.0.0.1:PORT"] * 9 + [b"localhost:PORT", b"LocalHost:PORT", b"\t 127.0.0.1:PORT  "])]
    if body or method in ("POST", "PUT", "PATCH") or r.random() < 0.1:
        lines.append(b"Content-Length: %d" % len(body))
    for _ in range(r.randrange(4)):
        lines.append(r.choice([b"X-One: 1", b"x_two:\t b \t", b"Accept: */*", "X-Thai: \u00a0ไทย\u3000".encode(),
                               b"Origin: http://127.0.0.1:PORT", b"Origin: http://localhost:PORT", b"X-Empty:", b"A:b:c"]))
    top = f"{method} {path}{query} HTTP/1.1".encode()
    if r.random() < 0.4:
        k = r.randrange(18)
        if k == 0:
            top = r.choice([b"", b"GET", b"GET /", b"GET / HTTP/1.0", b"GET  / HTTP/1.1", b"GET / HTTP/1.1 ", b"get / HTTP/1.1",
                            b"TRACE / HTTP/1.1", b"GET x HTTP/1.1", b"GET /#a HTTP/1.1", "GET /ก HTTP/1.1".encode(), b"GET /\t HTTP/1.1",
                            b"GET /\x7f HTTP/1.1", b" GET / HTTP/1.1"])
        elif k == 1:
            lines[0] = r.choice([b"Host: other", b"Host: 127.0.0.1", b"Host:", b"X: 1", b"Host: 127.0.0.1:PORT0", b"Host: localhost.:PORT"])
        elif k == 2:
            lines.append(r.choice([b"Origin: http://example.org", b"Origin: null", b"Origin: HTTP://localhost:PORT", b"origin:"]))
        elif k == 3:
            lines.append(r.choice([b"Transfer-Encoding: chunked", b"Expect: 100-continue", b"EXPECT:", b"transfer-encoding:"]))
        elif k == 4:
            lines.append(b"Content-Length: " + r.choice([b"", b"-1", b"+3", b"3 3", b"1048577", b"99999999999999999999999", b"0x3",
                                                        b"00000000000000000000000000000000000000000000002", "๓".encode()]))
            if r.random() < 0.8:
                lines = [x for i, x in enumerate(lines) if i == len(lines) - 1 or not x.startswith(b"Content-L")]
        elif k == 5:
            lines.append(r.choice([b"no colon", b": x", b"A B: c", "ก: x".encode(), b"X: a\x01b", b"X: a\x7f", b"X: a\nb", b"X: a\rb", b" X: folded", b"X\t: 1"]))
        elif k == 6:
            lines += [b"H%d: x" % i for i in range(r.choice([95, 97, 98, 99, 100, 101, 130]))]
        elif k == 7:
            lines.append(b"X-Long: " + b"a" * r.choice([15000, 16100, 16200, 16250, 16300, 16340, 16384, 20000]))
        elif k == 8:
            lines.append(lines[r.randrange(len(lines))])
        elif k == 9:
            return b"\r\n".join([top] + lines)
        elif k == 10:
            body = body[:-1]
        elif k == 11:
            body += b"more"
        elif k == 12:
            lines.append(b"X: \xff\xfe")
        elif k == 13:
            return bytes(r.randrange(256) for _ in range(r.randrange(200))) + b"\r\n\r\n"
        else:
            raw = bytearray(b"\r\n".join([top] + lines) + b"\r\n\r\n" + body)
            for _ in range(r.randrange(1, 4)):
                raw[r.randrange(len(raw))] = r.choice([32, 58, 13, 10, 0, 65, 255, r.randrange(256)])
            return bytes(raw)
    return b"\r\n".join([top] + lines) + b"\r\n\r\n" + body


def exchange(port, raw, cuts):
    raw = raw.replace(b"PORT", str(port).encode())
    out = b""
    with socket.create_connection(("127.0.0.1", port), timeout=20) as s:
        s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        try:
            at = 0
            for c in sorted(int(x * len(raw)) for x in cuts) + [len(raw)]:
                s.sendall(raw[at:c])
                at = c
            s.shutdown(socket.SHUT_WR)
        except OSError:
            pass
        try:
            while True:
                more = s.recv(65536)
                if not more:
                    break
                out += more
        except OSError:
            # The server closed with bytes that it had not read. What came before is still compared.
            out += b"<reset>"
    return out.replace(str(port).encode(), b"PORT")


def serve(command, folder, requests):
    p = sp.Popen(command, cwd=folder, stdout=sp.PIPE, stderr=sp.PIPE)
    limit = threading.Timer(120, p.kill)
    limit.start()
    try:
        line = p.stderr.readline()
        if not line.startswith(b"Tai listening "):
            return line + p.stderr.read(), []
        port = int(line.strip().split(b":")[-1])
        said = []
        reader = threading.Thread(target=lambda: said.append(p.stderr.read()))
        reader.start()
        answers = [exchange(port, raw, cuts) for raw, cuts in requests]
        printed = p.stdout.read()
        reader.join()
        return printed + b"\n--\n" + said[0].replace(str(port).encode(), b"PORT") + b"\n%d" % p.wait(), answers
    finally:
        limit.cancel()
        if p.poll() is None:
            p.kill()
        p.wait()


kinds, wrong, resets = {}, 0, 0
with tempfile.TemporaryDirectory() as folder:
    folder = pathlib.Path(folder).resolve()
    begin = check_lower.starts(folder)
    for seed in range(first, first + count):
        r = random.Random(seed)
        typed = r.random() < 0.5
        text = API.replace("REQ", "req: Dict) -> Dict" if typed else "req)").replace("MORE", "" if typed else MORE)
        (folder / "a.tai").write_bytes(text.replace("COUNT", str(REQUESTS)).encode())
        made = sp.run([maker, home / "run", cpu + guard, "a.tai", "a.out"], cwd=folder, capture_output=True, text=True)
        if made.returncode:
            sys.exit(f"seed {seed}: {made.stdout}{made.stderr}")
        (folder / "a.out").chmod(0o755)
        requests = [(request(r), [r.random() for _ in range(r.choice([0, 0, 0, 1, 3]))]) for _ in range(REQUESTS)]
        a, b = (serve(c, folder, requests) for c in ([tai, "run", "a.tai"], begin + [str(folder / "a.out")]))
        bad = a[0] != b[0] or len(a[1]) != len(b[1])
        if bad:
            print(f"seed {seed}: output differs\n{a[0][-1500:].decode(errors='replace')}\n=====\n{b[0][-1500:].decode(errors='replace')}")
        for (raw, _), x, y in zip(requests, a[1], b[1]):
            code = re.match(rb"HTTP/1.1 (\d+)", x)
            code = code[1].decode() if code else "none"
            kinds[code] = kinds.get(code, 0) + 1
            if b"<reset>" in x or b"<reset>" in y:
                resets += 1
                # The system may throw away what came just before the reset, so the start is compared.
                cut = [z.endswith(b"<reset>") for z in (x, y)]
                x, y = (z.replace(b"<reset>", b"") for z in (x, y))
                if x == y or cut[0] and y.startswith(x) or cut[1] and x.startswith(y):
                    continue
            if x != y:
                bad = True
                print(f"seed {seed}: {raw[:300]}\n  core {x[:400]}\n  tai  {y[:400]}")
        wrong += bad
print(count, "programs,", ", ".join(f"{k}: {v}" for k, v in sorted(kinds.items())), f"({resets} cut off), {wrong} wrong")
sys.exit(wrong > 0)
