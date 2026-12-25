"""python3 run.py OLD NEW : times of two builds of Tai next to Python, taking turns.
Every number is the median of N rounds (11) after one round that does not count."""
import csv, os, random, statistics as st, subprocess, sys, tempfile, time
from pathlib import Path

here = Path(__file__).resolve().parent
old, new = (str(Path(p).resolve()) for p in sys.argv[1:3])
N = int(os.environ.get("N", "11"))
parts = os.environ.get("PARTS", "beginner,tables,training,start").split(",")
work = Path(tempfile.mkdtemp())


def turns(names, once, rounds=N):
    """{name: results of the rounds}, each round in another order."""
    got = {n: [] for n in names}
    for i in range(rounds + 1):
        k = i % len(names)
        for n in names[k:] + names[:k]:
            r = once(n)
            if i:
                got[n].append(r)
    return got


def whole(cmd, cwd):
    t = time.perf_counter()
    p = subprocess.run(cmd, cwd=cwd, capture_output=True)
    d = (time.perf_counter() - t) * 1e3
    assert p.returncode == 0, (cmd, p.stderr.decode()[-500:])
    return d


def inside(cmd, cwd):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    assert p.returncode == 0, (cmd, p.stderr[-500:])
    return {l.rsplit(" ", 1)[0]: float(l.rsplit(" ", 1)[1]) for l in p.stdout.splitlines()}


def line(name, *times):
    print(f"{name:26}" + "".join(f"{t:10.1f}" for t in times), flush=True)


print(f"{'ms':26}{'old':>10}{'new':>10}{'Python':>10}")
if "start" in parts:
    (work / "hello.tai").write_text('print("hello")\n')
    (work / "hello.py").write_text('print("hello")\n')
    cmds = {"old": [old, "run", "hello.tai"], "new": [new, "run", "hello.tai"], "py": [sys.executable, "hello.py"]}
    g = turns(list(cmds), lambda n: whole(cmds[n], work), 41)
    line("start of a program", *(st.median(g[n]) for n in cmds))
if "beginner" in parts:
    for f in sorted((here / "beginner").glob("*.tai")):
        cmds = {"old": [old, "run", f.name], "new": [new, "run", f.name], "py": [sys.executable, f.stem + ".py"]}
        g = turns(list(cmds), lambda n: whole(cmds[n], here / "beginner"))
        line(f.stem, *(st.median(g[n]) for n in cmds))

CITIES = ["กรุงเทพ", "ขอนแก่น, เมือง", 'ร้าน "ดี"', "สอง\nบรรทัด", "Chiang Mai", ""]
STEPS = {
    "read": ('read_csv_as("q.csv", s)', 'pd.read_csv("q.csv",keep_default_na=False,na_values={k:[""] for k in["shop","qty","price"]})'),
    "filter": ("d |> filter(price > 50)", "d[d.price>50]"),
    "mutate": ("d |> mutate(tax = price * 0.07)", "d.assign(t=d.price*.07)"),
    "arrange": ("d |> arrange(city, desc(price), qty)", 'd.sort_values(["city","price","qty"],ascending=[True,False,True])'),
    "group": ("k |> group_by(city, shop) |> summarize(n = count(), total = sum(price), avg = mean(price), low = min(price))", 'k.groupby(["city","shop"],sort=False).price.agg(["count","sum","mean","min"])'),
    "join": ("d |> left_join(h, shop)", 'd.merge(h,on="shop",how="left")'),
    "write": ('write_csv(d, "out.csv")', 'd.to_csv("out.csv",index=False)'),
    "scan": ('scan_csv_as("q.csv", s) |> drop_na(price) |> group_by(city) |> summarize(n = count(), t = sum(price))', None),
}
if "tables" in parts:
    r = random.Random(7)
    with open(work / "q.csv", "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["id", "shop", "qty", "price", "city"])
        for i in range(500_000):
            w.writerow([i, r.randrange(60) if r.random() > .05 else "", r.randint(-5, 9) if r.random() > .1 else "",
                        round(r.random() * 100, 2) if r.random() > .05 else "", r.choice(CITIES)])
    tai = 's = {"id":"Int", "shop":"Int?", "qty":"Int?", "price":"Float64?", "city":"String"}\nd = read_csv_as("q.csv", s)\nk = d |> drop_na(price) |> drop_na(shop)\nh = k |> group_by(shop) |> summarize(area = min(id))\n'
    py = 'import time,warnings\nwarnings.filterwarnings("ignore")\nimport pandas as pd\nd=' + STEPS["read"][1] + '\nk=d.dropna(subset=["price","shop"])\nh=k.groupby("shop").id.min().reset_index()\n'
    for i, (n, (a, b)) in enumerate(STEPS.items()):
        tai += f't{i} = clock_ms()\nx{i} = {a}\nprint("{n}", clock_ms() - t{i})\n'
        if b:
            py += f't=time.perf_counter();x={b};print("{n}",(time.perf_counter()-t)*1e3)\n'
    (work / "t.tai").write_text(tai, encoding="utf-8")
    (work / "t.py").write_text(py, encoding="utf-8")

    def step(n):
        if (work / "out.csv").exists():
            (work / "out.csv").unlink()
        return inside({"old": [old, "t.tai"], "new": [new, "t.tai"], "py": [sys.executable, "t.py"]}[n], work)

    g = turns(["old", "new", "py"], step, max(N // 2, 5))
    for n in STEPS:
        line("table " + n, *(st.median(x[n] for x in g[k]) for k in g if n in g[k][0]))

TRAIN = '''
seed(3)
x = reshape(tensor(parallel_map(0, {n} * {k}, noise)), [{n}, {k}])
y = reshape(tensor(parallel_map(0, {n}, noise)), [{n}, 1])
m = sequential([dense({k}, {h}), {f}(), dense({h}, {h}), {f}(), dense({h}, 1)])
train(m, x, y, epochs = 1, batch_size = {b}, device = "cpu")
a = clock_ms()
train(m, x, y, epochs = {e}, batch_size = {b}, device = "cpu")
print("train", clock_ms() - a)
fn noise(i: Int) -> Int = (i * 7919) % 5 - 2
'''
NUMPY = '''
import numpy as np,time
n,k,h,b,e={n},{k},{h},{b},{e}
f=lambda i:(i*7919)%5-2
x=f(np.arange(n*k)).reshape(n,k).astype('f');y=f(np.arange(n)).reshape(n,1).astype('f')
r=np.random.default_rng(0);P=[]
for i,o in((k,h),(h,h),(h,1)):
    s=(6/(i+o))**.5;P+=[r.uniform(-s,s,(i,o)).astype('f'),np.zeros(o,'f')]
M=[np.zeros_like(p) for p in P];V=[np.zeros_like(p) for p in P];t=0
if '{f}'=='tanh': act=np.tanh;back=lambda a:1-a*a
else: act=lambda z:np.maximum(z,0);back=lambda a:a>0
def run(e):
    global t
    for _ in range(e):
        o=r.permutation(n)
        for s in range(0,n,b):
            i=o[s:s+b];a0=x[i];a1=act(a0@P[0]+P[1]);a2=act(a1@P[2]+P[3]);p=a2@P[4]+P[5]
            d=2*(p-y[i])/len(i);G=[None]*6
            G[4]=a2.T@d;G[5]=d.sum(0);d=(d@P[4].T)*back(a2);G[2]=a1.T@d;G[3]=d.sum(0);d=(d@P[2].T)*back(a1);G[0]=a0.T@d;G[1]=d.sum(0)
            t+=1;c1=1-.9**t;c2=1-.999**t
            for j in range(6):
                M[j]=np.float32(.9)*M[j]+np.float32(.1)*G[j];V[j]=np.float32(.999)*V[j]+np.float32(.001)*G[j]*G[j]
                P[j]=P[j]-np.float32(.01)*(M[j]/np.float32(c1))/(np.sqrt(V[j]/np.float32(c2))+np.float32(1e-8))
run(1);a=time.perf_counter();run(e);print("train",(time.perf_counter()-a)*1e3)
'''
if "training" in parts:
    for f, n, k, h, b, e in [("relu", 2000, 8, 16, 32, 10), ("relu", 10000, 16, 64, 32, 2), ("relu", 10000, 64, 256, 256, 2),
                             ("relu", 8192, 256, 1024, 1024, 1), ("tanh", 10000, 16, 64, 32, 2), ("tanh", 10000, 64, 256, 256, 2)]:
        v = dict(f=f, n=n, k=k, h=h, b=b, e=e)
        (work / "n.tai").write_text(TRAIN.format(**v))
        (work / "n.py").write_text(NUMPY.format(**v))
        cmds = {"old": [old, "n.tai"], "new": [new, "n.tai"], "py": [sys.executable, "n.py"]}
        g = turns(list(cmds), lambda c: inside(cmds[c], work)["train"], 5)
        line(f"training {f} h{h} b{b}", *(st.median(g[c]) for c in cmds))
