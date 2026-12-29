#!/usr/bin/env python3
"""Random ONNX files, right, strange and damaged, read without Rust and by the core.

usage: check_onnx_files.py TAI [FIRST_SEED [SEEDS]]    each seed is 150 files; TAI_CPU, TAI_GUARD and
TAI_MAKER as for check_lower.py
"""
import os
import pathlib
import random
import shutil
import struct
import subprocess
import sys
import tempfile

import check_lower

r = random.Random(0)
CPU, GUARD = check_lower.CPU, "-guard" if os.environ.get("TAI_GUARD") else ""


def vi(x):
    x &= (1 << 64) - 1; o = b''
    while True:
        b = x & 127; x >>= 7
        o += bytes([b | (128 if x else 0)])
        if not x: return o
def num(n, x): return vi(n << 3) + vi(x)
def part(n, b):
    if isinstance(b, str): b = b.encode()
    return vi(n << 3 | 2) + vi(len(b)) + b
def real(n, x): return vi(n << 3 | 5) + struct.pack('<f', x)
def prod(s):
    n = 1
    for x in s: n *= x
    return n
def dims(shape):
    if r.random() < .5: return b''.join(num(1, x) for x in shape)
    return part(1, b''.join(vi(x) for x in shape)) if shape else b''
def floats(shape, name='', lo=-2, hi=2):
    v = [r.choice([0., 1., -1., r.uniform(lo, hi)]) if lo < 0 else r.uniform(lo, hi) for _ in range(prod(shape))]
    k = r.random()
    if k < .6: body = part(9, struct.pack(f'<{len(v)}f', *v))
    elif k < .8: body = part(4, struct.pack(f'<{len(v)}f', *v))
    else: body = b''.join(real(4, x) for x in v)
    return dims(shape) + num(2, 1) + body + (part(8, name) if name else b'')
def ints(v, name='', scalar=False):
    kind = r.choice([6, 7])
    f = 5 if kind == 6 else 7
    k = r.random()
    if k < .5: body = part(9, struct.pack(f'<{len(v)}{"i" if kind == 6 else "q"}', *[max(-2**31, min(2**31 - 1, x)) if kind == 6 else x for x in v]))
    elif k < .8: body = part(f, b''.join(vi(x) for x in v))
    else: body = b''.join(num(f, x) for x in v)
    return dims([] if scalar else [len(v)]) + num(2, kind) + body + (part(8, name) if name else b'')
def attr(name, x):
    b = part(1, name)
    if isinstance(x, bytes): return b + part(5, x)
    if isinstance(x, float): return b + real(2, x)
    if isinstance(x, int): return b + num(3, x)
    if isinstance(x, str): return b + part(4, x)
    if r.random() < .5: return b + b''.join(num(8, y) for y in x)
    return b + part(8, b''.join(vi(y) for y in x))
class Model:
    def __init__(self):
        self.nodes, self.consts, self.n, self.version = [], [], 0, r.choice([7, 11, 12, 13, 13, 17, 21, 25])
    def new(self): self.n += 1; return f'v{self.n}'
    def const(self, data_of):
        name = self.new(); self.consts.append(data_of(name)); return name
    def node(self, op, takes, _name=None, _domain=None, **options):
        y = self.new()
        b = b''.join(part(1, t) for t in takes) + part(2, y)
        if r.random() < .1: b += part(2, self.new())
        b += part(3, _name or f'{op}_{self.n}') + part(4, op) + b''.join(part(5, attr(k, v)) for k, v in options.items())
        if _domain is not None: b += part(7, _domain)
        self.nodes.append(b); return y
    def file(self, shape, y):
        side = lambda x: part(1, num(1, x)) if x and r.random() < .8 else part(1, part(2, 'n'))
        about = lambda n, s: part(1, n) + part(2, part(1, num(1, 1) + part(2, b''.join(map(side, s)))))
        g = [part(1, n) for n in self.nodes]
        init = [part(5, c) for c in self.consts]
        g = init + g if r.random() < .5 else g + init
        g += [part(11, about('x', shape)), part(12, about(y, []))]
        if r.random() < .2 and self.consts and shape:
            pass
        return num(1, 8) + part(7, b''.join(g)) + part(8, (part(1, r.choice(['', 'ai.onnx'])) if r.random() < .5 else b'') + num(2, self.version)) + (part(8, part(1, 'com.other') + num(2, 1)) if r.random() < .2 else b'')
def some_shape(rank): return [r.randint(1, 5) for _ in range(rank)]
def spread(s):
    t = [1 if r.random() < .3 else x for x in s][r.randint(0, len(s)):]
    if r.random() < .05 and t: t[0] += 1
    return t
def grow(m, x, s):
    """One operation after x of shape s: name and shape, or None when the shape is not known."""
    k = r.randint(0, 21); rank = len(s)
    if k == 0: return m.node('Relu', [x]), s
    if k == 1: return m.node(r.choice(['Sigmoid', 'Tanh']), [x]), s
    if k == 2: return m.node('Softmax', [x], **({'axis': r.choice([-1, rank - 1, 0, 1, 9])} if r.random() < .7 else {})), s
    if k in (3, 4):
        t = spread(s); c = m.const(lambda n: floats(t, n, *((.5, 2) if r.random() < .8 else (-1, 1))))
        out = s if len(t) <= rank and all(a == b or a == 1 for a, b in zip(t[::-1], s[::-1])) else None
        a = [x, c] if r.random() < .7 else [c, x]
        return m.node(r.choice(['Add', 'Sub', 'Mul', 'Div']) if a[0] == x else r.choice(['Add', 'Sub', 'Mul']), a), out
    if k == 5 and rank == 2:
        o = r.randint(1, 5); tb = r.random() < .5
        c = m.const(lambda n: floats([o, s[1]] if tb else [s[1], o], n)); a = [x, c]
        if r.random() < .6: a.append(m.const(lambda n: floats([o], n)))
        opts = {'transB': 1} if tb else {}
        if r.random() < .1: opts['alpha'] = r.choice([1., 2.])
        if r.random() < .05: opts['transA'] = 1
        return m.node('Gemm', a, **opts), [s[0], o]
    if k == 6 and rank:
        o = r.randint(1, 5); c = m.const(lambda n: floats([s[-1] + (r.random() < .05), o], n)); return m.node('MatMul', [x, c]), s[:-1] + [o]
    if k in (7, 8) and rank == 4:
        size = r.randint(1, 3); o = r.randint(1, 3); pad = r.randint(0, size - 1); st = r.randint(1, 2)
        c = m.const(lambda n: floats([o, s[1], size, size], n)); a = [x, c]
        if r.random() < .6: a.append(m.const(lambda n: floats([o], n)))
        opts = {'strides': [st, st], 'pads': [pad] * 4, 'kernel_shape': [size, size]}
        if r.random() < .1: opts[r.choice(['group', 'auto_pad', 'dilations', 'strides'])] = r.choice([2, 'SAME_UPPER', 'VALID', [1, 1], [2, 2], [1, 2]])
        out = [s[0], o] + [(q + 2 * pad - size) // st + 1 for q in s[2:]]
        return m.node('Conv', a, **{k: v for k, v in opts.items() if not isinstance(v, str) or k == 'auto_pad'}), out if min(out) > 0 else None
    if k in (9, 10) and rank == 4:
        size = r.randint(1, 3); pad = r.randint(0, size - 1) if r.random() < .6 else 0; st = r.randint(1, 3)
        out = s[:2] + [(q + 2 * pad - size) // st + 1 for q in s[2:]]
        opts = {'strides': [st, st], 'pads': [pad] * 4, 'kernel_shape': [size, size]}
        if r.random() < .05: opts['ceil_mode'] = 1
        if r.random() < .05: del opts['kernel_shape']
        return m.node('MaxPool', [x], **opts), out if min(out) > 0 else None
    if k == 11 and rank == 4: return m.node('GlobalAveragePool', [x]), s[:2] + [1, 1]
    if k == 12 and rank in (2, 4):
        c = [m.const(lambda n, i=i: floats([s[1]], n, *((.1, 2) if i == 3 else (-2, 2)))) for i in range(4)]
        return m.node('BatchNormalization', [x] + c, **({'epsilon': r.choice([.001, .01])} if r.random() < .5 else {})), s
    if k == 13:
        at = r.randint(0, rank); return m.node('Flatten', [x], axis=at if r.random() < .5 else at - rank if at < rank else at), [prod(s[:at]), prod(s[at:])]
    if k == 14:
        t = s[:]; r.shuffle(t); w = t[:]
        if t and r.random() < .6: w[r.randrange(len(t))] = -1
        if r.random() < .3: w, t = [0] * rank, s
        if r.random() < .05: w.append(r.choice([-1, 2, 0, -3]))
        if not w: w = [1]; t = [1]
        c = m.const(lambda n: ints(w, n)); return m.node('Reshape', [x, c]), t
    if k == 15:
        p = list(range(rank)); r.shuffle(p)
        if r.random() < .3: return m.node('Transpose', [x]), s[::-1]
        if r.random() < .05 and p: p[0] = r.choice([-1, 7, p[-1]])
        return m.node('Transpose', [x], perm=p), [s[i] if 0 <= i < rank else 1 for i in p]
    if k == 16 and rank:
        at = r.randrange(rank); t = s[:]; t[at] = r.randint(1, 4)
        if r.random() < .05: t.append(1)
        c = m.const(lambda n: floats(t, n)); o = s[:]; o[at] = 2 * s[at] + t[at] if len(t) == rank else 1
        return m.node('Concat', [x, c, x], axis=at if r.random() < .5 else at - rank), o
    if k == 17: return m.node(r.choice(['Identity', 'Dropout']), [x]), s
    if k == 18 and rank:
        axes = r.sample(range(rank), r.randint(1, rank)); a, b, o = [], [], s[:]
        for i in axes:
            lo = r.randint(0, s[i] - 1); hi = r.randint(lo + 1, s[i]); o[i] = hi - lo
            a.append(lo - s[i] if r.random() < .3 else lo); b.append(r.choice([hi, hi - s[i]]) if hi < s[i] else r.choice([hi, 2**31 - 1, 2**62]))
        if r.random() < .06: b[0] = a[0]
        t = [m.const(lambda n, v=v: ints(v, n)) for v in [a, b, [i - rank if r.random() < .3 else i for i in axes]]]
        if r.random() < .3: t.append(m.const(lambda n: ints([1] * len(axes), n)))
        return m.node('Slice', [x] + t), o
    if k == 19 and rank:
        q = m.node('Shape', [x]); lo = r.randint(0, rank - 1); hi = r.randint(lo + 1, rank)
        a, b = m.const(lambda n: ints([lo], n)), m.const(lambda n: ints([hi], n))
        w = m.node('Slice', [q, a, b]); one = m.const(lambda n: ints([-1], n))
        z = m.node('Concat', [w, one], axis=0)
        return m.node('Reshape', [x, z]), s[lo:hi] + [prod(s) // prod(s[lo:hi])]
    if k == 20:
        c = m.node('Constant', [], value=floats([1])); return m.node('Mul', [x, c]), s or [1]
    if k == 21 and r.random() < .15:
        return m.node(r.choice(['Einsum', 'Gelu', 'Erf']), [x]), s
    if k == 21 and r.random() < .1: return m.node('Relu', [x], _domain='com.x'), s
    return m.node('Add', [x, x]), s
def program(d, count):
    """Writes the files to d. The program reads them all."""
    lines = ['fn told(r) { if r.ok { return r.value }\n    return r.error }']
    files = []
    for i in range(count):
        m = Model(); s = shape = some_shape(r.choice([1, 2, 2, 3, 4, 4, 4]))
        if len(s) == 4: s = shape = s[:2] + [r.randint(2, 9), r.randint(2, 9)]
        x = 'x'
        for _ in range(r.randint(1, 7)):
            x, t = grow(m, x, s)
            if t is None: break
            s = t
        if x == 'x': continue
        body = m.file(shape, x)
        files.append(body)
        if r.random() < .5:
            b = bytearray(r.choice(files))
            for _ in range(r.choice([1, 1, 2, 5])):
                k = r.randrange(len(b)); q = r.random()
                if q < .5: b[k] = r.randrange(256)
                elif q < .7: b[k] ^= 1 << r.randrange(8)
                elif q < .8: del b[k:]; b += b'\0'
                elif q < .9: del b[k:k + r.randint(1, 4)]; b += b'\0'
                else: b[k:k] = bytes(r.randrange(256) for _ in range(r.randint(1, 3)))
            body = bytes(b)
        open(f'{d}/{i}.onnx', 'wb').write(body)
        v = [r.choice([0., 1., -1., round(r.uniform(-3, 3), 3)]) for _ in range(prod(shape))]
        lines += [f'x{i} = reshape(tensor({v}), {shape})', f'm{i} = attempt(load_onnx("{i}.onnx"))', f'print({i}, told(m{i}))',
                  f'if m{i}.ok {{ y = attempt(predict(m{i}.value, x{i}))\n    if y.ok {{ print(shape(y.value), flatten(y.value)) }} else {{ print(y.error) }} }}']
    return '\n'.join(lines) + '\n'


def main():
    global r
    tai = os.path.abspath(sys.argv[1])
    first = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    seeds = int(sys.argv[3]) if len(sys.argv) > 3 else 3
    env = dict(os.environ, TAI_JIT="off", TAI_FUSED="off" if CPU.endswith("x86_64") and sys.platform == "darwin" and not os.environ.get("ROSETTA_ADVERTISE_AVX") else "")
    wrong = lines = used = 0
    here = check_lower.HERE
    with tempfile.TemporaryDirectory() as t:
        where = pathlib.Path(t)
        maker = where / "maker"
        maker.mkdir()
        for f in [*(here / "front").glob("*.tai"), *(here / "code").glob("*.tai"), here / "scripts" / "build_with_tai.tai"]:
            shutil.copy(f, maker)
        begin = check_lower.starts(where)
        for seed in range(first, first + seeds):
            r = random.Random(seed)
            (where / "all.tai").write_text(program(where, 150))
            (where / "all").unlink(missing_ok=True)
            o = subprocess.run(check_lower.MAKE(tai) + [str(here / "run"), CPU + GUARD, "all.tai", "all"], cwd=where, capture_output=True, text=True, env=env)
            if not (where / "all").exists():
                sys.exit(o.stdout + o.stderr)
            (where / "all").chmod(0o755)
            known, own = (subprocess.run(c, cwd=where, env=env, capture_output=True, text=True) for c in ([tai, "run", "all.tai"], begin + [str(where / "all")]))
            a, b = known.stdout.splitlines(), own.stdout.splitlines()
            lines += len(a)
            used += sum(x.startswith("[") for x in a)
            for x, y in [(x, y) for x, y in zip(a, b) if x != y][:4]:
                print(f"seed {seed}\n  {x[:300]}\n  {y[:300]}")
            if known.stdout != own.stdout or known.stderr != own.stderr:
                wrong += 1
                print(f"seed {seed}: {known.stderr[-300:]}{own.stderr[-300:]}")
    print(f"{lines} lines, {used} models used, {wrong} seeds wrong")
    sys.exit(wrong > 0)


if __name__ == "__main__":
    main()
