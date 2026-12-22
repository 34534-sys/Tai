"""Check static HTML and server-rendered components with the CLI and native code."""
from pathlib import Path
import http.client
import re
import select
import subprocess as sp
import sys
import tempfile
import urllib.parse

tai = Path(sys.argv[1]).resolve()
root = Path(__file__).resolve().parents[1]

def verify(cmd):
    p = sp.Popen(cmd, stderr=sp.PIPE,text=True)
    try:
        assert select.select([p.stderr],[],[],10)[0]
        line=p.stderr.readline()
        assert line.startswith("Tai listening "),line
        port=int(line.strip().split(":")[-1])
        def fetch(path, status=200, data=None):
            c=http.client.HTTPConnection("127.0.0.1",port,timeout=6)
            c.request("POST" if data is not None else "GET",path,data,{"Content-Type":"application/x-www-form-urlencoded"})
            r=c.getresponse()
            raw=r.read()
            c.close()
            assert r.status==status and len(raw)==int(r.getheader("Content-Length"))
            if status==200:
                assert r.getheader("Content-Type").startswith("text/css" if path.endswith(".css") else "text/html")
                if path=="/":
                    assert "form-action 'self'" in r.getheader("Content-Security-Policy")
            return raw.decode()
        page=fetch("/")
        assert page.count('<template shadowrootmode="open">')==6
        assert "สรุปสถิติ" in page and "viewport" in page
        assert "@media" in fetch("/style.css")
        assert re.findall("<strong>(.*?)</strong>",fetch("/",data="numbers=3%2C1%2C2"))==["2","2","3","1.5","2.5","1"]
        error=fetch("/",data=urllib.parse.urlencode({"numbers":'ไทย "<b>&'}))
        assert 'role="alert"' in error and 'ไทย &quot;&lt;b&gt;&amp;' in error
        fetch("/",400,"numbers=%xx")
        fetch("/",400,"numbers=2&numbers=4")
        fetch("/",413,"numbers="+"5"*4097)
        fetch("/missing",404)
        assert p.wait(timeout=5)==0
    finally:
        if p.poll() is None:
            p.kill()
        p.wait()

with tempfile.TemporaryDirectory() as tmp:
    src=Path(tmp)/"page.tai"
    exe=Path(tmp)/"page"
    src.write_text((root/"examples/dashboard.tai").read_text().replace("serve(8082, dashboard)","serve_n(0, 8, dashboard)"))
    verify([tai,"run",src])
    sp.run([tai,"build",src,"--native", "--release","-o",exe],check=True)
    verify([exe])
    src.write_text('print(html_page("Tai", element("h1", "1 < 2")))\n')
    static=Path(tmp)/"static"
    sp.run([tai,"build",src,"--native", "--release","-o",static],check=True)
    output=sp.check_output([static])
    assert b"<h1>1 &lt; 2</h1>" in output and output==sp.check_output([tai,"run",src])
    print("HTML and CSS verified, 8 requests and static rendering in both modes")
