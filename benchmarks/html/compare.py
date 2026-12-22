"""macOS loopback smoke benchmark. Run from Tai project root."""
from pathlib import Path
import csv, re, select, socket, statistics, subprocess, sys, tempfile, time

tai=Path(sys.argv[1]).resolve()
root=Path(__file__).resolve().parent
count=1000
def measure(cmd):
    with subprocess.Popen(['/usr/bin/time','-l',*cmd],stderr=subprocess.PIPE,text=True,start_new_session=True) as p:
        try:
            assert select.select([p.stderr],[],[],10)[0]
            line=p.stderr.readline()
            assert line.startswith('Tai listening'),line
            port=int(line.strip().split(':')[-1])
            request=f'POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 17\r\nConnection: close\r\n\r\nnumbers=3%2C1%2C2'.encode()
            samples=[]
            for i in range(count+50):
                if i==50:
                    start=time.perf_counter()
                t=time.perf_counter_ns()
                with socket.socket() as s:
                    s.settimeout(4)
                    s.connect(('127.0.0.1',port))
                    s.sendall(request)
                    data=b''
                    while chunk:=s.recv(2048):
                        data+=chunk
                elapsed=(time.perf_counter_ns()-t)/1000
                assert data.startswith(b'HTTP/1.1 200 ') and b'Content-Type: text/html' in data
                assert re.findall(rb'<strong>([^<]+)</strong>',data)==[b'2',b'2',b'3',b'1.5',b'2.5',b'1']
                if i>=50:
                    samples.append(elapsed)
            rate=count/(time.perf_counter()-start)
            assert p.wait(timeout=5)==0
            peak=int(re.search(r'(\d+)\s+maximum resident set size',p.stderr.read())[1])/2**20
            return [round(x,3) for x in (rate,statistics.median(samples),sorted(samples)[949],peak)]
        finally:
            if p.poll() is None:
                import os, signal
                os.killpg(p.pid,signal.SIGTERM)

with tempfile.TemporaryDirectory() as d:
    src=Path(d)/'api.tai'
    exe=Path(d)/'api'
    src.write_text((root.parents[1]/'examples/dashboard.tai').read_text().replace('serve(8082, dashboard)',f'serve_n(0, {count+50}, dashboard)'))
    subprocess.run([tai,'build',src,'--native', '--release','-o',exe],check=True)
    cmds={'native':[exe], 'run':[tai,'run',src]}
    rows=[]
    for i in range(6):
        for mode in list(cmds)[::(-1)**i]:
            rows.append([mode,i,*measure(cmds[mode])])
    with (root/'raw.csv').open('w',newline='') as f:
        csv.writer(f).writerows([['mode','round','requests_per_s','median_us','p95_us','peak_MiB'],*rows])
    for mode in cmds:
        print(mode,*[statistics.median(r[j] for r in rows if r[0]==mode) for j in range(2,6)])
