"""Exercise Tai CSV/JSON interoperability against Python's standard library."""
import csv, json, random, subprocess, sys, tempfile
from pathlib import Path
cli=Path(sys.argv[1]).resolve()
rng=random.Random(700)
def word():
    return ''.join(rng.choices('กขคำabcé😀 ,\n\r"\t\\\0',k=rng.randrange(36)))
with tempfile.TemporaryDirectory() as tmp:
    folder=Path(tmp)
    rows=[[word().replace(chr(0),'') for _ in range(3)] for _ in range(1000)]
    records=[{'i':i,'v':[word(),None,rng.uniform(-1e6,1e6),i%2==0]} for i in range(1000)]
    with (folder/'input.csv').open('w',newline='',encoding='utf-8') as f:
        csv.writer(f).writerows(rows)
    (folder/'input.json').write_text(json.dumps(records,ensure_ascii=True))
    src=folder/'verify.tai'
    src.write_text('''a = csv_decode(read_text("input.csv"))
var n = 0
for fields in csv_decode(read_text("input.csv")) { n += 1 }
if n != len(a) { fail("inline decode mismatch") }
b = json_decode(read_text("input.json"))
write_text("output.csv", csv_encode(a))
write_text("output.json", json_encode(b))
var i = 0
for row in csv_rows("input.csv") {
    if row != a[i] { fail("stream mismatch") }
    i += 1
}
if i != len(a) { fail("row count mismatch") }
''')
    app=folder/'verify'
    subprocess.run([cli,'build',src,'--native', '--release','-o',app],check=True)
    for cmd in [[cli,'run',src],[app]]:
        subprocess.run(cmd,cwd=tmp,check=True)
        with (folder/'output.csv').open(newline='',encoding='utf-8') as f:
            if list(csv.reader(f))!=rows: raise ValueError('CSV mismatch')
        if json.loads((folder/'output.json').read_text())!=records: raise ValueError('JSON mismatch')
        for ext in ['csv','json']: (folder/('output.'+ext)).unlink()
        print('passed 1000 CSV rows + 1000 JSON objects',cmd[0])
