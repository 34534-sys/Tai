"""macOS only. Check that `tai build` keeps the runtime's code intact in its output.

Usage: python3 scripts/check_embed.py ./target/release/tai
Embedding grows the Mach-O load commands, and code signing happens afterwards, so
`codesign --verify` cannot notice code they overwrote. Release and debug layouts differ;
run this on the binary that ships.
"""
from pathlib import Path
import struct, subprocess as sp, sys, tempfile

def layout(data):
    magic,_,_,_,count,size,_,_=struct.unpack_from("<8I",data,0)
    assert magic==0xfeedfacf,"not a 64-bit Mach-O file"
    at,text=32,None
    for _ in range(count):
        cmd,length=struct.unpack_from("<2I",data,at)
        if cmd==0x19:
            for i in range(struct.unpack_from("<I",data,at+64)[0]):
                name,_,_,n,offset=struct.unpack_from("<16s16sQQI",data,at+72+80*i)
                if name.rstrip(b"\0")==b"__text":
                    text=(offset,n)
        at+=length
    assert at==32+size and text,"unexpected Mach-O layout"
    return at,text

tai=Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="tai-embed-") as tmp:
    src,app=Path(tmp)/"app.tai",Path(tmp)/"app"
    src.write_text('print("ไทย", args())\n')
    sp.run([tai,"build",src,"-o",app],check=True,capture_output=True)
    before,after=tai.read_bytes(),app.read_bytes()
    (end0,(start0,size0)),(end,(start,size))=layout(before),layout(after)
    print(f"runtime: load commands end at {end0}, __text starts at {start0}")
    print(f"output:  load commands end at {end}, __text starts at {start}")
    if end>start:
        sys.exit(f"FAILED: load commands overwrite {end-start} bytes of __text")
    if before[start0:start0+size0]!=after[start:start+size]:
        sys.exit("FAILED: __text changed")
    sp.run(["codesign","--verify","--strict",app],check=True)
    assert sp.run([app,"build"],check=True,capture_output=True,text=True).stdout=="ไทย [build]\n"
    print(f"ok: {size} bytes of __text unchanged")
