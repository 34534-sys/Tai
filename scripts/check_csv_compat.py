from pathlib import Path
import subprocess,tempfile,sys
bins = [Path(p).resolve() for p in sys.argv[1:3]]
if len(bins)!=2: raise SystemExit("Usage: python3 scripts/check_csv_compat.py OLD_TAI NEW_TAI")
with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    script = root/'read.tai'
    script.write_text('a = attempt(read_csv("input.csv"))\nif a.ok { print("ok") } else { print(a.error) }\n')
    n=0
    for prefix in [b'',b'x,11\n'*4096,b'x,11\n'*13106,b'x,11\n'*13107]:
        for tail in [b'x,3,4\n',b'x\n',b'x,3\r\r\n',b'x,bad\n',b'"a\n',b'"a""z",5\n',b'a,2\r\n',b'\n',b'a,\xff\n',b'bad"quote,5\n',b'a,4',b'"x\ny",2\nb,1\n',b'x, -9223372036854775808\n']:
            (root/'input.csv').write_bytes(b'label,x\ny,1\n'+prefix+tail)
            values=[subprocess.check_output([exe,'run',script],cwd=root) for exe in bins]
            if tail==b'a,\xff\n':
                # Both refuse it, and newer versions also say which record and what to do.
                assert all(b'UTF-8' in v for v in values),(tail,values)
            else:
                assert values[0]==values[1],(tail,values)
            n+=1
    print(n,'boundary cases match previous CLI')
