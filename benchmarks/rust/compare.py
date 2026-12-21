from pathlib import Path
import csv,statistics,subprocess,re,time,sys
root=Path(__file__).resolve().parent
native=sys.argv[1]
def measure(cmd,expected,warm=False):
    t=time.perf_counter_ns()
    p=subprocess.run(cmd if warm else ['/usr/bin/time','-l']+cmd,text=True,capture_output=True,check=True)
    ms=(time.perf_counter_ns()-t)/1e6
    if p.stdout.split()!=[expected]*(10 if warm else 1):
        raise ValueError(p.stdout)
    if warm:
        return float(re.search(r'median ([0-9.]+)',p.stderr)[1])
    return ms,int(re.search(r'(\d+)\s+maximum resident set size',p.stderr)[1])
with (root/'raw.csv').open('w') as raw,(root/'summary.csv').open('w') as report:
    w,s=csv.writer(raw),csv.writer(report)
    w.writerow(['case','engine','round','wall_ms','rss_bytes'])
    s.writerow(['case','engine','wall_ms','peak_MiB','warm_ms'])
    for case,expected in zip(['sum','fib','index','matrix'],['499999500000','196418','2500000','402653184']):
        commands={'Tai':['tai','run',str(root.parent/(case+'.tai'))],'Rust':[native,case]}
        if case=='matrix':
            commands['Rust_plain']=[native,'plain']
        names=list(commands)
        data={k:[] for k in names}
        for i in range(12):
            j=i%len(names)
            for k in names[j:]+names[:j]:
                result=measure(commands[k],expected)
                if i:
                    data[k].append(result)
                    w.writerow([case,k,i,*result])
        for k,cmd in commands.items():
            warm=measure(['tai','bench',cmd[2]] if k=='Tai' else cmd+['bench'],expected,True)
            t,m=zip(*data[k])
            row=[case,k,round(statistics.median(t),4),statistics.median(m)/1048576,warm]
            print(*row,flush=True)
            s.writerow(row)
