"""Cross-check every selected element against independent scalar arithmetic."""
import csv
import random
import subprocess
import sys
import tempfile
from pathlib import Path

tai = Path(sys.argv[1]).resolve()
source = '''set_workers(0)
t = read_csv("input.csv")
out = t
    |> mutate(add = x + y)
    |> mutate(sub = x - y)
    |> mutate(mul = x * y)
    |> mutate(div = x / y)
    |> mutate(rem = x % y)
    |> mutate(real = x / 4.0)
    |> mutate(wide = real + y)
    |> mutate(prod = x * real)
    |> mutate(rest = wide % 2.0)
    |> filter(x >= -300)
out |> write_csv("out.csv")
'''
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    script = root/'columns.tai'
    script.write_text(source)
    app = root/'columns'
    subprocess.run([tai,'build',script,'--native', '--release','-o',app],check=True)
    rng = random.Random(20261220)
    for n in [4095,4096,4097,65535,65536,65537,131071,131072,131073]:
        with (root/'input.csv').open('w') as f:
            f.write('x,y\n')
            for _ in range(n):
                f.write(f'{rng.randint(-1000,1000)},{rng.choice([-13,-5,3,7])}\n')
        for command in [[app],[tai,'run',script]]:
            subprocess.run(command,cwd=root,check=True)
            with (root/'input.csv').open() as inp, (root/'out.csv').open() as out:
                rows = csv.reader(out)
                assert next(rows)==['x','y','add','sub','mul','div','rem','real','wide','prod','rest']
                next(inp)
                for i, line in enumerate(inp):
                    x,y=map(int,line.split(','))
                    if x < -300:
                        continue
                    q=int(x/y)
                    a=x/4
                    b=a+y
                    expected=[x,y,x+y,x-y,x*y,q,x-q*y,a,b,x*a,b-int(b/2)*2]
                    got=list(map(float,next(rows)))
                    if got!=expected:
                        raise ValueError((n,i,command,expected,got))
                assert next(rows,None) is None
            (root/'out.csv').unlink()
        print('verified', n, flush=True)
