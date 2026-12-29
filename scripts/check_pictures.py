#!/usr/bin/env python3
"""Random pictures, right, strange and damaged, read, written and resized without Rust and by the core.

usage: check_pictures.py TAI [FIRST_SEED [SEEDS]]    each seed is 400 files; TAI_CPU, TAI_GUARD and
TAI_MAKER as for check_lower.py. Needs numpy and Pillow.

Now and then the decoder of JPEG in the core stops the whole program (an assertion of zune-jpeg). Such a
file is counted, and the other way only has to stay alive.
"""
import io
import os
import pathlib
import random
import shutil
import struct
import subprocess
import sys
import tempfile
import warnings
import zlib

import numpy as np
from PIL import Image

import check_lower

warnings.filterwarnings("ignore")
r, rng = random.Random(0), np.random.default_rng(0)
CPU, GUARD = check_lower.CPU, "-guard" if os.environ.get("TAI_GUARD") else ""
READ = '''fn seen(path: String) {
    r = attempt(read_image(path))
    if !r.ok { print(path, r.error) } else {
        x = r.value
        print(path, shape(x), tensor_sum(x))
        if len(flatten_all(x)) <= 200 { print(x) }
        overwrite_image(path + ".out.png", x)
    }
}
fn flatten_all(x) = json_decode(json_encode(flatten(x)))
fn flush_all() { }
fn number_of(p: String) -> Int {
    if p == "" { return 0 - 1 }
    n: Int = json_decode(split(split(p, "/")[1], ".")[0])
    return n
}
for p in list_files("p") { if !contains(p, ".out") && number_of(p) > number_of(args()[0]) {
    print("== " + p)
    flush_all()
    seen(p)
} }
'''


def chunk(kind, data, bad=False):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) ^ bad)
def sides(most=40):
    return r.choice([1, 2, 3, 7, 8, 9, r.randint(1, most)]), r.choice([1, 2, 5, 8, 16, 17, r.randint(1, most)])
def noise(n):
    k = r.randrange(4)
    if k == 0: return rng.integers(0, 256, n, dtype=np.uint8).tobytes()
    if k == 1: return bytes(n)
    if k == 2: return ((np.arange(n) * r.randint(1, 5) // r.randint(1, 9)) % 256).astype(np.uint8).tobytes()
    return rng.choice([0, 0, 0, 255, 3], n).astype(np.uint8).tobytes()
def exif(turn, big, many=1):
    e = '>' if big else '<'
    out = (b'MM\0*' if big else b'II*\0') + struct.pack(e + 'I', 8) + struct.pack(e + 'H', many)
    for i in range(many - 1): out += struct.pack(e + 'HHI', 0x100 + i, 4, 1) + struct.pack(e + 'I', 5)
    return out + struct.pack(e + 'HHI', 0x112, r.choice([3, 3, 3, 3, 4]), r.choice([1, 1, 1, 2])) + struct.pack(e + 'HH', turn, 0)
def png():
    color = r.choice([0, 2, 3, 4, 6]); depth = r.choice({0: [1, 2, 4, 8, 16], 3: [1, 2, 4, 8]}.get(color, [8, 16]))
    parts = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color]; h, w = sides(); lace = r.random() < .35
    each = parts * depth
    passes = [(8, 0, 8, 0), (8, 4, 8, 0), (4, 0, 8, 4), (4, 2, 4, 0), (2, 0, 4, 2), (2, 1, 2, 0), (1, 0, 2, 1)] if lace else [(1, 0, 1, 0)]
    raw = b''; only = r.choice([None, None, 0, 1, 2, 3, 4])
    for sx, ox, sy, oy in passes:
        pw, ph = max(0, -((ox - w) // sx)), max(0, -((oy - h) // sy))
        if pw == 0: continue
        n = (pw * each + 7) // 8; data = noise(n * ph)
        for y in range(ph): raw += bytes([r.randrange(5) if only is None else only]) + data[y * n:y * n + n]
    if r.random() < .03 and raw: raw = bytes([r.choice([5, 200])]) + raw[1:]
    if r.random() < .05: raw = raw[:-r.randint(1, 3)]
    if r.random() < .05: raw += bytes(r.randint(1, 9))
    c = zlib.compressobj(r.randint(0, 9), 8, r.choice([15, 15, 9, 12]), r.randint(1, 9), r.choice([0, 1, 2, 3, 4]))
    z = b''; at = 0
    while at < len(raw):
        n = r.choice([len(raw), 50, 1000]); z += c.compress(raw[at:at + n]); at += n
        if r.random() < .1: z += c.flush(r.choice([zlib.Z_SYNC_FLUSH, zlib.Z_FULL_FLUSH]))
    z += c.flush()
    if r.random() < .25 and z:
        z = bytearray(z)
        for _ in range(r.choice([1, 1, 3])): z[r.randrange(len(z))] ^= 1 << r.randrange(8)
        z = bytes(z)
    if r.random() < .05: z = z[:r.randint(0, len(z))]
    all_ = [chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, depth, color, 0, 0, lace))]
    extra = []
    if color == 3 or color in (2, 6) and r.random() < .1:
        extra.append(chunk(b'PLTE', noise(3 * r.choice([256, 1 << depth, r.randint(1, 256)]) )[:768]))
    if color == 3 and r.random() < .02: extra = []
    def often(p, k, d):
        if r.random() < p: extra.insert(r.randint(0, len(extra)), chunk(k, d, r.random() < .15))
    often(.2, b'tRNS', noise(r.choice([1, 2, 6, 256, 300])))
    often(.1, b'bKGD', noise(r.choice([1, 2, 6, 7])))
    often(.2, b'eXIf', exif(r.randint(0, 9), r.random() < .5, r.randint(1, 3)))
    often(.05, b'eXIf', exif(r.randint(0, 9), r.random() < .5))
    often(.05, b'cICP', bytes([1, 13, r.choice([0, 0, 1]), r.choice([0, 1, 2])]))
    often(.08, b'acTL', struct.pack('>II', 1, 0))
    often(.05, b'fcTL', struct.pack('>IIIIIHHBB', r.choice([0, 0, 0, 1]), w, r.choice([h, h, h + 1]), 0, 0, 1, 1, r.choice([0, 1, 2, 3]), r.choice([0, 1, 1, 2])))
    often(.1, b'tEXt', b'Comment\0hi'); often(.1, b'gAMA', struct.pack('>I', 45455)); often(.05, b'iCCP', noise(30)); often(.05, b'pHYs', bytes(9)); often(.05, b'sRGB', b'\1')
    often(.02, b'PLTE', noise(30)); often(.02, b'ABCD', b'x'); often(.03, b'zzzz', b'x'); often(.01, b'fdAT', b'xxxxx'); often(.01, b'IEND', b'')
    all_ += extra
    at = 0
    while True:
        n = r.choice([len(z), len(z), 0, 1, 5, 100]); n = max(n, 0)
        all_.append(chunk(b'IDAT', z[at:at + n], r.random() < .01)); at += n
        if at >= len(z): break
        if r.random() < .004: all_.append(chunk(b'tEXt', b'a\0b'))
    if r.random() < .97: all_.append(chunk(b'IEND', b''))
    out = b'\x89PNG\r\n\x1a\n' + b''.join(all_)
    return out
ZZ = sorted(range(64), key=lambda k: (k // 8 + k % 8, (k // 8 if (k // 8 + k % 8) % 2 else k % 8)))
def std_tables():
    b = io.BytesIO(); Image.fromarray(np.zeros((8, 8, 3), np.uint8)).save(b, 'jpeg', quality=90); b = b.getvalue(); t = {}; at = 2
    while b[at + 1] != 0xda:
        n = b[at + 2] * 256 + b[at + 3]
        if b[at + 1] == 0xc4:
            d = b[at + 4:at + 2 + n]
            while d:
                k, cs = d[0], d[1:17]; m = sum(cs); t[k] = (cs, d[17:17 + m]); d = d[17 + m:]
        at += 2 + n
    return t
STD = std_tables()
def codes(t):
    out, code, at = {}, 0, 0
    for l in range(1, 17):
        for _ in range(t[0][l - 1]): out[t[1][at]] = (code, l); code += 1; at += 1
        code *= 2
    return out
CODES = {k: codes(v) for k, v in STD.items()}
class Bits:
    def __init__(s): s.t = ''
    def put(s, x, n): s.t += format(x & ((1 << n) - 1), f'0{n}b') if n else ''
    def out(s):
        t = s.t + '1' * (-len(s.t) % 8); b = bytes(int(t[i:i + 8], 2) for i in range(0, len(t), 8)); return b.replace(b'\xff', b'\xff\0')
def value(b, x):
    n = abs(x).bit_length(); return n, (x if x >= 0 else x + (1 << n) - 1)
def seg(m, d): return bytes([0xff, m]) + struct.pack('>H', len(d) + 2) + d
def own_jpeg():
    """Random coefficients with any sampling and any order of scans."""
    n = r.choice([1, 3, 3, 3, 3, 4, 2]); h, w = sides(50)
    if r.random() < .6: samp = {1: [(1, 1)], 2: [(1, 1)] * 2, 3: r.choice([[(1, 1)] * 3, [(2, 1), (1, 1), (1, 1)], [(2, 2), (1, 1), (1, 1)], [(1, 2), (1, 1), (1, 1)], [(4, 1), (1, 1), (1, 1)], [(2, 2), (2, 1), (2, 1)], [(4, 2), (1, 1), (1, 1)], [(4, 2), (2, 1), (2, 1)]]), 4: r.choice([[(1, 1)] * 4, [(2, 2), (1, 1), (1, 1), (2, 2)], [(2, 1), (1, 1), (1, 1), (2, 1)]])}[n]
    else: samp = [(r.choice([1, 1, 2, 4]), r.choice([1, 1, 2, 3, 4])) for _ in range(n)]
    hm, vm = max(a for a, _ in samp), max(b for _, b in samp)
    mx, my = -(-w // (8 * hm)), -(-h // (8 * vm))
    prog = r.random() < .5; ids = r.choice([[1, 2, 3, 4], [1, 2, 3, 4], [82, 71, 66, 75], [0, 1, 2, 3]])[:n]
    out = b'\xff\xd8'
    if r.random() < .3: out += seg(0xe0, b'JFIF\0\1\1\0\0\1\0\1\0\0')
    adobe = seg(0xee, b'Adobe\0\x64\0\0\0\0' + bytes([r.choice([0, 1, 2, 2, 3]) if n == 4 or r.random() < .2 else 1])) if r.random() < .3 else b''
    late = r.random() < .1
    if not late: out += adobe
    if r.random() < .2: out += seg(0xe1, b'Exif\0\0' + exif(r.randint(0, 9), r.random() < .5, 2))
    q = [np.minimum(rng.integers(1, 40, 64), 255) for _ in range(2)]
    for i in range(2):
        if r.random() < .2: out += seg(0xdb, bytes([16 + i]) + b''.join(struct.pack('>H', int(x) * r.choice([1, 1, 9])) for x in q[i]))
        else: out += seg(0xdb, bytes([i]) + bytes(q[i].astype(np.uint8)))
    usual = r.random() < .15
    if usual: out += seg(0xe0, b'AVI1\0' + bytes(5))
    else:
        for k, (a, b) in STD.items(): out += seg(0xc4, bytes([k]) + a + b)
    every = r.choice([0, 0, 1, 2, 5]);
    if every: out += seg(0xdd, struct.pack('>H', every))
    out += seg(0xc2 if prog else r.choice([0xc0, 0xc0, 0xc1]), struct.pack('>BHHB', 8, h, w, n) + b''.join(bytes([ids[i], samp[i][0] * 16 + samp[i][1], min(i, 1)]) for i in range(n)))
    if late: out += adobe
    coef = []
    dense = r.choice([.02, .1, .4])
    for a, b in samp:
        c = np.where(rng.random((my * b, mx * a, 64)) < dense, rng.integers(-60, 61, (my * b, mx * a, 64)), 0); c[..., 0] = rng.integers(-300, 300, c.shape[:2]) // r.choice([1, 3, 8]); coef.append(c)
    order = list(range(n)); scans = []
    if not prog:
        if r.random() < .6: scans = [(order, 0, 63)]
        else:
            r.shuffle(order)
            while order: k = r.choice([1, 1, 2]); scans.append((order[:k], 0, 63)); order = order[k:]
    else:
        if r.random() < .7: scans = [(order, 0, 0)]
        else: scans = [([i], 0, 0) for i in order]
        for i in range(n):
            cut = r.choice([5, 20, 63]); scans.append(([i], 1, cut))
            if cut < 63: scans.append(([i], cut + 1, 63))
        if r.random() < .1: scans = scans[:-1]
    for which, ss, se in scans:
        out += seg(0xda, bytes([len(which)]) + b''.join(bytes([ids[i], min(i, 1) * 17]) for i in which) + bytes([ss, se, 0]))
        units = []
        if len(which) > 1:
            for y in range(my):
                for x in range(mx): units.append([(i, y * samp[i][1] + v, x * samp[i][0] + u) for i in which for v in range(samp[i][1]) for u in range(samp[i][0])])
        else:
            i = which[0]; a, b = samp[i]
            for y in range(-(-h * b // (8 * vm))):
                for x in range(-(-w * a // (8 * hm))): units.append([(i, y, x)])
        bits, pred, rst = Bits(), [0] * 4, 0
        for at, unit in enumerate(units):
            if every and at and at % every == 0:
                out += bits.out() + bytes([0xff, 0xd0 + rst]); rst = (rst + 1) % 8; bits, pred = Bits(), [0] * 4
            for i, y, x in unit:
                c = coef[i][y, x]; t = min(i, 1)
                if ss == 0:
                    size, v = value(bits, int(c[0]) - pred[i]); pred[i] = int(c[0]); e = CODES[t][size]; bits.put(*e); bits.put(v, size)
                if se > 0:
                    run = 0; AC = CODES[16 + t]
                    for k in range(max(ss, 1), se + 1):
                        if c[k] == 0: run += 1; continue
                        while run > 15: bits.put(*AC[0xf0]); run -= 16
                        size, v = value(bits, int(c[k])); bits.put(*AC[run * 16 + size]); bits.put(v, size); run = 0
                    if run: bits.put(*AC[0])
        out += bits.out()
        if r.random() < .05: out += seg(0xfe, b'note')
    if r.random() < .95: out += b'\xff\xd9'
    if r.random() < .2: out += bytes(r.randint(1, 40))
    return out
def pil_jpeg():
    h, w = sides(60); kind = r.choice(['L', 'RGB', 'RGB', 'RGB', 'CMYK'])
    d = {'L': (h, w), 'RGB': (h, w, 3), 'CMYK': (h, w, 4)}[kind]
    a = np.frombuffer(noise(int(np.prod(d))), np.uint8).reshape(d); b = io.BytesIO()
    if r.random() < .6: a = (np.add.outer(np.arange(h) * r.randint(0, 9), np.arange(w) * r.randint(0, 9)) % 256).astype(np.uint8); a = a if kind == 'L' else np.stack([a, 255 - a, a // 2, a][:d[2]], -1)
    o = dict(quality=r.choice([1, 20, 75, 95, 100]), progressive=r.random() < .5, optimize=r.random() < .4)
    if kind != 'L': o['subsampling'] = r.randrange(3)
    k = r.randrange(4)
    if k == 0: o['restart_marker_blocks'] = r.randint(1, 9)
    if k == 1: o['restart_marker_rows'] = 1
    if r.random() < .3: o['exif'] = b'Exif\0\0' + exif(r.randint(0, 9), r.random() < .5)
    if r.random() < .1: o['icc_profile'] = noise(50)
    Image.fromarray(a, kind).save(b, 'jpeg', **o); return b.getvalue()
def damage(x):
    k = r.randrange(5); x = bytearray(x)
    if k == 0: return bytes(x[:r.randint(0, len(x))])
    if k == 1: at = r.randrange(len(x)); return bytes(x[:at] + x[at + r.randint(1, 5):])
    if k == 2: at = r.randrange(len(x)); return bytes(x[:at] + rng.integers(0, 256, r.randint(1, 5), dtype=np.uint8).tobytes() + x[at:])
    if k == 3:
        at = r.randrange(len(x)); return bytes(x[:at] + bytes([0xff, r.choice([0xd9, 0xda, 0xc4, 0xdb, 0xdd, 0xfe, 0xd0, 0xd3, 0xe1, 0xe5, 0xcc, 0xd8, 0xff, 0])]) + x[at:])
    for _ in range(r.choice([1, 1, 2, 8])): x[r.randrange(len(x))] = r.choice([0, 255, r.randrange(256)])
    return bytes(x)


def files(folder, count):
    folder.mkdir(parents=True)
    for i in range(1000, 1000 + count):
        kind = r.randrange(5)
        x = png() if kind < 2 else own_jpeg() if kind < 4 else pil_jpeg()
        if r.random() < (.1 if kind < 2 else .35): x = damage(x)
        (folder / f'{i}.{"png" if kind < 2 else "jpg"}').write_bytes(x)


def writing(count):
    """A program that writes and resizes."""
    L = ['fn say(n: String, r) {', '    if r.ok { print(n, "fine") } else { print(n, r.error) }', '}',
     'fn made(kind: Int, c: Int, h: Int, w: Int, k: Int) {', '    var all = [0.0]', '    all = []', '    for i in 0..c * h * w {',
     '        x = i % w', '        y = i / w', '        v = [f64(i * k % 256) / 255.0, f64((x * k + y * 3) % 256) / 255.0, f64(k % 7) / 6.0, sin(f64(x * y + k) * 0.1) * 0.8 + 0.4, f64(i * i % 1009) / 1008.0, f64(x / 5 % 2)][kind]',
     '        all = push(all, v)', '    }', '    return reshape(tensor(all), [c, h, w])', '}']
    for i in range(count):
        c = r.choice([1, 3, 3, 3, 1, 2]); side = lambda: r.choice([1, 2, 7, 8, 9, 16, 17, r.randint(1, 90)])
        h, w = side(), side(); e = r.choice(['png', 'png', 'jpg', 'jpeg', 'JPG', 'Png', 'gif' if r.random() < .2 else 'png'])
        L.append(f'x{i} = made({r.randrange(6)}, {c}, {h}, {w}, {r.randint(1, 99)})')
        L.append(f'say("{i}", attempt(write_image("w{i}.{e}", x{i})))')
        if c != 2 and e != 'gif': L.append(f'print(read_image("w{i}.{e}"))')
        if r.random() < .7:
            H, W = r.choice([0, h, 2 * h, side(), side(), side()]), r.choice([w, side(), side(), 16385 if r.random() < .05 else 5])
            L.append(f'y{i} = attempt(resize_image(x{i}, {H}, {W}))'); L.append(f'say("r{i}", y{i})')
            L.append(f'if y{i}.ok {{'); L.append(f'    print(y{i}.value, tensor_sum(y{i}.value))'); L.append(f'    say("s", attempt(overwrite_image("r{i}.png", y{i}.value)))'); L.append('}')
    L += ['inf = 1e200 * 1e200', 'bad = tensor([[[1.0, inf - inf]]])', 'say("nan", attempt(write_image("n.png", bad)))', 'big = tensor([[[inf, 0.0 - inf, 2, -1, 0.49999, 0.50001, 0.001960784, 0.00196079]]])', 'write_image("n.png", big)', 'print(read_image("n.png"), resize_image(big, 1, 3), resize_image(bad, 2, 2))',
     'say("a", attempt(write_image("n.png", big)))', 'say("b", attempt(write_image("no/n.png", big)))', 'say("c", attempt(overwrite_image("no/n.png", big)))', 'say("d", attempt(write_image("png", big)))',
     'say("e", attempt(write_image("long.png", tensor_fill([1, 1, 16385], 0))))', 'say("f", attempt(resize_image(tensor([1, 2]), 0, 1)))', 'say("g", attempt(write_image("x", tensor([1, 2]))))', 'say("h", attempt(write_image("", big)))',
     'say("i", attempt(resize_image(tensor_fill([3, 1, 1], 1), 16384, 16384)))', 'say("j", attempt(read_image("no.png")))', 'make_dir("dir.png")', 'say("k", attempt(read_image("dir.png")))', 'say("l", attempt(overwrite_image("dir.png", big)))', 'say("m", attempt(read_image("")))',
     'q = parameter([[[0.5, 0.25]]])', 'overwrite_image("q.png", q)', 'print(read_image("q.png"), resize_image(q, 2, 2))', 'write_image("wide.jpg", tensor_fill([3, 1, 16384], 0.3))', 'write_image("tall.png", tensor_fill([1, 16384, 1], 0.3))', 'print(read_image("wide.jpg"), read_image("tall.png"))']
    return '\n'.join(L) + '\n'


def made(tai, where, name, text):
    (where / f'{name}.tai').write_text(text)
    o = subprocess.run(check_lower.MAKE(tai) + [str(check_lower.HERE / 'run'), CPU + GUARD, f'{name}.tai', name], cwd=where, capture_output=True, text=True, env=dict(os.environ, TAI_JIT='off'))
    if not (where / name).exists(): sys.exit(o.stdout + o.stderr)
    (where / name).chmod(0o755)


def told(command, place):
    """What is said about each file, and the files that stopped the program."""
    out, last, bad = {}, '', []
    env = dict(os.environ, TAI_JIT='off', TAI_FUSED='off' if CPU.endswith('x86_64') and sys.platform == 'darwin' and not os.environ.get('ROSETTA_ADVERTISE_AVX') else '')
    while True:
        p = subprocess.run(command + [last], cwd=place, env=env, capture_output=True, text=True, errors='replace')
        for part in p.stdout.split('== ')[1:]:
            name, _, rest = part.partition('\n'); out[name] = rest; last = name
        if p.returncode == 0: return out, bad
        if bad and bad[-1] == last: sys.exit(p.stdout[-500:] + p.stderr)
        bad.append(last)


def main():
    global r, rng
    tai = os.path.abspath(sys.argv[1])
    first = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    seeds = int(sys.argv[3]) if len(sys.argv) > 3 else 3
    wrong = total = damaged = stopped = 0
    with tempfile.TemporaryDirectory() as t:
        where = pathlib.Path(t)
        maker = where / 'maker'
        maker.mkdir()
        here = check_lower.HERE
        for f in [*(here / 'front').glob('*.tai'), *(here / 'code').glob('*.tai'), here / 'scripts' / 'build_with_tai.tai']: shutil.copy(f, maker)
        made(tai, where, 'read', READ)
        begin = check_lower.starts(where)
        for seed in range(first, first + seeds):
            r, rng = random.Random(seed), np.random.default_rng(seed)
            a, b = where / 'a', where / 'b'
            for x in (a, b): shutil.rmtree(x, True)
            files(a / 'p', 400)
            shutil.copytree(a, b)
            known, crashed = told([tai, 'run', str(where / 'read.tai')], a)
            own, alive = told(begin + [str(where / 'read')], b)
            for n in alive: print(f'seed {seed} {n}: stopped')
            wrong += len(alive); total += len(known) - len(crashed); stopped += len(crashed)
            damaged += sum('damaged or' in x for x in known.values())
            for n in known:
                if n in crashed: continue
                x, y = (place / f'{n}.out.png' for place in (a, b))
                same = known[n] == own.get(n) and x.exists() == y.exists() and (not x.exists() or x.read_bytes() == y.read_bytes())
                if not same:
                    wrong += 1
                    print(f'seed {seed} {n}\n  {known[n][:200]}\n  {own.get(n, "nothing")[:200]}')
            for x in (a, b): shutil.rmtree(x); x.mkdir()
            (where / 'write').unlink(missing_ok=True)
            made(tai, where, 'write', writing(40))
            env = dict(os.environ, TAI_JIT='off', TAI_FUSED='off' if CPU.endswith('x86_64') and sys.platform == 'darwin' and not os.environ.get('ROSETTA_ADVERTISE_AVX') else '')
            shutil.copy(where / 'write.tai', a); shutil.copy(where / 'write.tai', b)
            o = [subprocess.run(c, cwd=x, env=env, capture_output=True, text=True) for x, c in ((a, [tai, 'run', 'write.tai']), (b, begin + [str(where / 'write')]))]
            same = o[0].stdout == o[1].stdout and o[0].stderr == o[1].stderr
            left = subprocess.run(['diff', '-rq', str(a), str(b)], capture_output=True, text=True).stdout
            if not same or left:
                wrong += 1
                both = list(zip(*(x.stdout.splitlines() for x in o)))
                print(f'seed {seed} writing\n{left[:500]}', *[f'{x[:200]}\n{y[:200]}' for x, y in both if x != y][:3], o[0].stderr[-300:], o[1].stderr[-300:], sep='\n')
    print(f'{total} pictures read ({damaged} damaged), {seeds} programs that write, {stopped} files stop the core, {wrong} wrong')
    sys.exit(wrong > 0)


if __name__ == '__main__':
    main()
