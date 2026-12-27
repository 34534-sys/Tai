"""Exercise real loopback requests against the interpreter and a native executable."""
import http.client as http
import json
import os
import pathlib
import select
import socket
import subprocess as sp
import sys
import tempfile
import time

tai = pathlib.Path(sys.argv[1]).resolve()
source = (pathlib.Path(__file__).resolve().parents[1] / "examples/api.tai").read_text()
extra = '''
    if req.path == "/test" {
        return text_response(201, req.method + req.query + req.headers["x-test"] + req.body)
    }
    if req.path == "/empty" { return text_response(204, "ignored") }
    if req.path == "/error" { return json_response(200, fail("private")) }
'''
def verify(cmd):
    p = sp.Popen(cmd, stderr=sp.PIPE, text=True)
    try:
        assert select.select([p.stderr], [], [], 10)[0]
        line = p.stderr.readline()
        assert line.startswith("Tai listening "), line
        port = int(line.strip().split(":")[-1])
        def call(method, path, status, body=None, headers=None):
            c = http.HTTPConnection("127.0.0.1", port, timeout=5)
            c.request(method,path,body,headers or {})
            r = c.getresponse()
            data = r.read()
            c.close()
            assert r.status == status, (path,r.status,data)
            if method != "HEAD" and status != 204:
                assert int(r.getheader("Content-Length")) == len(data)
            return data
        ok = call("GET","/health",200)
        assert json.loads(ok) == {"ok":True}
        assert not call("HEAD","/health",200)
        assert not call("GET","/empty",204)
        assert json.loads(call("GET","/missing",404))["error"] == "not found"
        v = {"ไทย":["สวัสดี", 22, True]}
        assert json.loads(call("POST","/echo",200,json.dumps(v,ensure_ascii=False).encode())) == v
        call("POST","/echo",400,b"{")
        for method in ("PUT","PATCH","DELETE","OPTIONS"):
            assert call(method,"/test?a=b",201,b"body",{"X-Test":"hi"}) == (method+"a=bhibody").encode()
        assert b"private" not in call("GET","/error",500)
        call("GET","/health",403,headers={"Origin":"https://example.org"})
        call("GET","/health",400,headers={"Host":"other"})
        call("POST","/echo",413,headers={"Content-Length":"1048577"})
        call("OTHER","/health",405)
        for tail,code in [(b"Content-Length: 1\r\nContent-Length: 2",400),
                          (b"Transfer-Encoding: chunked",400),(b"Content-Length: 1\r\n\r\n\xff",400),
                          (b"X: "+b"a"*16400,431)]:
            with socket.create_connection(("127.0.0.1",port),timeout=5) as s:
                s.sendall(f"POST /echo HTTP/1.1\r\nHost: localhost:{port}\r\n".encode()+tail+b"\r\n\r\n")
                assert int(s.recv(1024).split()[1]) == code
        raw=json.dumps({"msg":"สวัสดี"*11000},ensure_ascii=False).encode()
        with socket.create_connection(("127.0.0.1",port),timeout=6) as s:
            pieces=[b"POST /echo HTTP/1.1\r\nHo",
                    f"st: localhost:{port}\r\nContent-Length: {len(raw)}\r\n\r".encode(),
                    b"\n"+raw[:100],raw[100:]]
            for piece in pieces:
                s.sendall(piece)
                time.sleep(.01)
            with s.makefile("rb") as stream:
                reply=stream.read()
            assert json.loads(reply.split(b"\r\n\r\n")[1])==json.loads(raw)
        with socket.create_connection(("127.0.0.1",port),timeout=6) as s:
            s.sendall(b"GET /")
            assert s.recv(512).startswith(b"HTTP/1.1 408 ")
        assert call("GET","/health",200) == ok
        assert p.wait(timeout=5)==0
        print("22 HTTP checks passed",cmd)
    finally:
        if p.poll() is None:
            p.kill()
        p.wait()
with tempfile.TemporaryDirectory() as d:
    src = pathlib.Path(d)/"check.tai"
    exe = pathlib.Path(d)/"check"
    src.write_text(source.replace("serve(8080, api)","serve_n(0, 22, api)").replace("    if req.path",extra+"    if req.path",1))
    verify([tai,"run",src])
    sp.run([tai,"build",src,"--native", "--release","-o",exe],check=True)
    verify([exe])
    if "TAI_MAKER" in os.environ:
        for cpu in ("arm64", "arm64-guard", "x86_64"):
            made = pathlib.Path(d)/cpu
            sp.run([os.environ["TAI_MAKER"],pathlib.Path(__file__).resolve().parents[1]/"run",cpu,src,made],check=True)
            made.chmod(0o755)
            verify([made])
    for expr in ("serve(0, missing)", "serve(0, 42)", "fn bad(a: Int) -> Int { return a }\nserve(0, bad)"):
        src.write_text(expr)
        for action in ("check","run"):
            assert sp.run([tai,action,src],capture_output=True,timeout=4).returncode!=0
