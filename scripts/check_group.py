"""Cross-check CSV dictionaries, chunk boundaries and parallel group order."""
import csv
import subprocess
import sys
import tempfile
from pathlib import Path

tai = Path(sys.argv[1]).resolve()
source = '''data = read_csv("data.csv")
small = read_csv("small.csv")
lookup = read_csv("lookup.csv")
joined = small |> inner_join(lookup, label)
assert_eq(joined.code, [9,7,8])
assert_eq((small |> arrange(label)).label, ["a","b","c"])
wide = read_csv("wide.csv")
assert_eq(wide.label[4096],"tag4096")
assert_eq(wide.label[4097],"tag1")
assert_eq(len(wide.label[4098]),70000)
assert_eq(nrow(wide),4099)
assert_eq(nrow(data |> group_by(id) |> summarize(n=count())),nrow(data))
set_workers(1)
ref = data |> group_by(label) |> summarize(n=count(),total=sum(x),avg=mean(x),lo=min(x),hi=max(x))
set_workers(0)
auto = data |> group_by(label) |> summarize(n=count(),total=sum(x),avg=mean(x),lo=min(x),hi=max(x))
assert_eq(ref,auto)
scan = scan_csv("data.csv") |> group_by(label) |> summarize(n=count(),total=sum(x),avg=mean(x),lo=min(x),hi=max(x))
assert_eq(ref,scan)
auto |> write_csv("groups.csv")
selected = data |> filter(x > 0) |> group_by(bucket) |> summarize(n=count(),total=sum(x))
selected |> write_csv("filtered.csv")
ints = data |> group_by(bucket) |> summarize(n=count(),total=sum(x))
ints |> write_csv("ints.csv")
'''
with tempfile.TemporaryDirectory() as tmp:
    d = Path(tmp)
    (d/'small.csv').write_text('label\nc\na\nb')
    (d/'lookup.csv').write_text('label,code\na,7\nb,8\nc,9\n')
    (d/'wide.csv').write_text('label\n'+''.join(f'tag{i}\n' for i in range(4097))+'tag1\n"'+('ก'*70000)+'"')
    groups, selected, ints = {}, {}, {}
    with (d/'data.csv').open('w',newline='',encoding='utf-8-sig') as f:
        writer = csv.writer(f)
        writer.writerow(['id','label','x','bucket'])
        for i in range(262145):
            label = 'ไทย,"a"\nต่อ' if i%17011==0 else f'K{(i*17)%29}'
            bucket = (i*7)%41
            x = i%321-160
            writer.writerow([i,label,x,bucket])
            groups.setdefault(label,[]).append(x)
            ints.setdefault(bucket,[]).append(x)
            if x>0:
                selected.setdefault(bucket,[]).append(x)
    script=d/'check.tai'
    script.write_text(source)
    exe=d/'check'
    subprocess.run([tai,'build',script,'--native', '--release','-o',exe],check=True)
    for cmd in [[exe],[tai,'run',script]]:
        subprocess.run(cmd,cwd=d,check=True)
        for name,table in [('groups',groups),('filtered',selected),('ints',ints)]:
            p=d/(name+'.csv')
            with p.open(newline='') as f:
                records=list(csv.reader(f))[1:]
                assert len(records)==len(table)
                for row,(k,v) in zip(records,table.items()):
                    assert row[:3]==[str(k),str(len(v)),str(sum(v))],(name,row,k)
                    if name=='groups':
                        assert list(map(float,row[3:]))==[sum(v)/len(v),min(v),max(v)]
            p.unlink()
    print('CSV and group validation passed for both backends')
