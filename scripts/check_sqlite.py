"""Test persistence in both directions with real HTTP requests and an independent SQLite reader."""
import csv
import http.client
import io
from pathlib import Path
import select
import sqlite3
import subprocess as sp
import sys
import tempfile
import urllib.parse

tai = Path(sys.argv[1]).resolve()
root = Path(__file__).resolve().parents[1]

def serve(cmd, db, requests):
    p = sp.Popen([*cmd,db],stderr=sp.PIPE,text=True)
    try:
        assert select.select([p.stderr],[],[],10)[0]
        line=p.stderr.readline()
        assert line.startswith("Tai listening "),line
        port=int(line.strip().split(":")[-1])
        def fetch(path,fields=None,status=200):
            c=http.client.HTTPConnection("127.0.0.1",port,timeout=6)
            body=None if fields is None else urllib.parse.urlencode(fields)
            c.request("GET" if body is None else "POST",path,body,{"Content-Type":"application/x-www-form-urlencoded"})
            r=c.getresponse()
            data=r.read().decode()
            c.close()
            assert r.status==status,(path,r.status,data[:150])
            return data
        requests(fetch)
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=5)

def save(fetch):
    assert "บันทึกค่าเฉลี่ย" in fetch("/")
    assert "ค่าเฉลี่ย 2" in fetch("/",{"numbers":"3, 1, 2"})
    fetch("/",{"numbers":"ไทย"},422)
    fetch("/",{"numbers":"42, 58"})
    assert "42, 58" not in fetch("/?q=3")
    assert "3, 1, 2" in fetch("/?q=3")

def reopen(fetch):
    assert "42, 58" in fetch("/")
    rows=list(csv.reader(io.StringIO(fetch("/history.csv"))))
    assert rows[0]==["id","numbers","average"] and len(rows)==3,rows
    assert rows[2][1]=="3, 1, 2" and float(rows[2][2])==2
    assert "3, 1, 2" not in fetch("/delete",{"id":"1"})
    assert "42, 58" in fetch("/")
    fetch("/delete",{"id":"wrong"},400)

with tempfile.TemporaryDirectory() as tmp:
    d=Path(tmp)
    (d/"history_store.tai").write_bytes((root/"examples/history_store.tai").read_bytes())
    src=d/"history.tai"
    app=d/"history"
    src.write_text((root/"examples/history.tai").read_text().replace("serve(8083, history)","serve(0, history)"))
    sp.run([tai,"build",src,"--release","-o",app],check=True)
    cmds=[[tai,"run",src],[app]]
    for i in range(2):
        db=d/f"history-{i}.sqlite"
        serve(cmds[i],db,save)
        serve(cmds[1-i],db,reopen)
        conn=sqlite3.connect(db)
        assert conn.execute("SELECT id,numbers,avg FROM tai_history").fetchall()==[(2,"42, 58",50.0)]
        assert conn.execute("PRAGMA integrity_check").fetchone()==("ok",)
        conn.close()
    print("SQLite save, restart, search, CSV, delete and integrity verified in both directions")
