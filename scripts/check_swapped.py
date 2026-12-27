"""Runs the tests of the Rust core with another command `tai` in its place.

    CARGO_TARGET_DIR=... python3 scripts/check_swapped.py NEW [names of files in tests/]

Each test program holds the path of the command. A copy of it gets the path of NEW, of the same
length. Tests that ask for rustc, or for the parts that NEW does not have yet, fail."""
import json, os, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
S = tempfile.mkdtemp(prefix='tai-swapped-'); new = sys.argv[1]; names=sys.argv[2:]
T = os.path.abspath(os.environ.get('CARGO_TARGET_DIR', 'target'))
shutil.copy(new,T+'/debug/ta9'); os.chmod(T+'/debug/ta9',0o755)
args=['cargo','test','--no-run','-j6','--message-format=json']
for n in names: args+=['--test',n]
out=subprocess.run(args,capture_output=True,text=True)
exes={}
for l in out.stdout.splitlines():
    m=json.loads(l)
    if m.get('executable') and m['target']['kind']==['test']: exes[m['target']['name']]=m['executable']
if out.returncode: print(out.stderr[-3000:]); sys.exit(1)
old=(T+'/debug/tai').encode()
def one(n):
    data=open(exes[n],'rb').read(); c=data.count(old)
    if not c: return n,None
    data=data.replace(old,(T+'/debug/ta9').encode())
    assert old not in data
    p=f'{S}/{n}'; open(p,'wb').write(data); os.chmod(p,0o755)
    subprocess.run(['codesign','-f','-s','-',p],capture_output=True)
    try: r=subprocess.run([p,'--test-threads=3'],capture_output=True,text=True,errors='replace',timeout=240)
    except subprocess.TimeoutExpired: return n,'TIMEOUT'
    open(f'{S}/{n}.txt','w').write(r.stdout+r.stderr); return n,r.stdout
ok=bad=0
with ThreadPoolExecutor(5) as pool:
    for n,o in pool.map(one,names or sorted(exes)):
        if o is None: print(n,'- no command'); continue
        f=sorted(set(re.findall(r'^test (?!result)(\S+) .*FAILED',o,re.M))); k=len(re.findall(r'^test \S+ .*ok$',o,re.M))
        ok+=k; bad+=len(f); print(n,k,'ok','' if f==[] else 'FAILED '+' '.join(f), 'TIMEOUT' if o=='TIMEOUT' else '')
print(ok,'ok',bad,'failed')
print('what they said is in', S)
