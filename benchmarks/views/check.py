"""Check view boundaries in both execution modes against a Python list."""
from pathlib import Path
import subprocess as sp
import tempfile, sys

cli = Path(sys.argv[1]).resolve()
lines = ['fn idx(i:Int) -> Int = i', 'fn key(i:Int) -> Int = i % 7',
         'd = dataframe({"id":parallel_map(0,262211,idx),"k":parallel_map(0,262211,key)})']
cases = 0
for lo, size in [(0,0),(1,1),(63,64),(64,65),(65,4095),(64,4096),(63,4097),
                 (131071,131073),(3,262208),(0,262211)]:
    upper = lo + size
    base = f'd |> filter(id >= {lo}) |> filter(id < {upper})'
    rows = list(range(lo,upper))
    for suffix, result in [
        ('',rows),(' |> head(17)',rows[:17]),
        (' |> filter(k != 3)',[i for i in rows if i%7!=3]),
        (' |> arrange(k) |> head(19)',sorted(rows,key=lambda i:i%7)[:19]),
        (' |> filter(k == 2) |> head(3)',[i for i in rows if i%7==2][:3])
    ]:
        name = f'view{cases}'
        lines += [f'{name} = {base}{suffix}', f'assert_eq(nrow({name}),{len(result)})']
        if result:
            lines += [f'assert_eq(sum({name}.id),{sum(result)}.0)',
                      f'assert_eq(mean({name}["id"]),{sum(result)}.0 / {len(result)}.0)',
                      f'assert_eq(({name} |> head(10)).id,{result[:10]})',
                      f'assert_eq({name}.id[{len(result)-1}],{result[-1]})']
        cases += 1
lines.append('print(nrow(d))')
with tempfile.TemporaryDirectory() as folder:
    source = Path(folder)/'views.tai'
    native = Path(folder)/'views'
    source.write_text('\n'.join(lines)+'\n')
    assert sp.check_output([cli,'run',source],text=True).strip()=='262211'
    sp.run([cli,'build',source,'--native', '--release','-o',native],check=True)
    assert sp.check_output([native],text=True).strip()=='262211'
print(cases, 'view checks passed in both modes')
