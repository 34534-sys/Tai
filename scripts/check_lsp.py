import json, statistics, subprocess, sys, tempfile, time
from pathlib import Path

server = subprocess.Popen([sys.argv[1], 'lsp'], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
def send(method, params, request=False):
    msg = dict(jsonrpc='2.0', method=method, params=params)
    if request:
        msg['id'] = 1
    b = json.dumps(msg, ensure_ascii=False).encode()
    server.stdin.write(f'Content-Length: {len(b)}\r\n\r\n'.encode()+b)
    server.stdin.flush()
    if request:
        return recv()['result']

def recv():
    header = server.stdout.readline()
    assert header.startswith(b'Content-Length:')
    while server.stdout.readline().strip():
        pass
    return json.loads(server.stdout.read(int(header.split(b':')[1])))

def check(root):
    (root/'lib.tai').write_text('fn inc(x) = x + 1\n', encoding='utf-8')
    path = root/'main.tai'
    path.write_text('invalid = (')
    doc = dict(uri=path.as_uri())
    src = 'import lib\nfn double(x)=x*2\nscore=inc(3)\nprint("ไทย😀",socre)\nprint(double(score))\n'
    send('initialize', {}, True)
    send('initialized', {})
    send('textDocument/didOpen', dict(textDocument=dict(doc, version=1, languageId='tai', text=src)))
    d, = recv()['params']['diagnostics']
    assert d['code']=='T101', d
    start = len('print("ไทย😀",'.encode('utf-16-le'))//2
    assert d['range']==dict(start=dict(line=3,character=start),end=dict(line=3,character=start+5)), d
    def query(method, **kwargs):
        return send('textDocument/'+method, dict(textDocument=doc, **kwargs), True)
    fix, = query('codeAction', range=d['range'], context=dict(diagnostics=[d]))
    change, = fix['edit']['documentChanges']
    assert change['textDocument']==dict(doc,version=1)
    assert change['edits']==[dict(range=d['range'],newText='score')]
    pos = dict(line=4,character=8)
    assert query('definition',position=pos)['range']['start']==dict(line=1,character=3)
    assert query('hover',position=pos)
    assert 'double' in [x['label'] for x in query('completion',position=pos)]
    times = []
    for version in range(2,102):
        begin = time.perf_counter()
        send('textDocument/didChange',dict(textDocument=dict(doc,version=version),contentChanges=[dict(text=src.replace('socre','score').replace('inc(3)',f'inc({version})'))]))
        result = recv()['params']
        assert result['version']==version and not result['diagnostics'], result
        times.append((time.perf_counter()-begin)*1000)
    send('textDocument/didChange',dict(textDocument=dict(doc,version=1),contentChanges=[dict(text=src)]))
    assert 'score = inc(101)' in query('formatting',options=dict(tabSize=4,insertSpaces=True))[0]['newText']
    formatted = 'score = 2\n\tprint(f"สวัสดี😀 {socre}")'
    send('textDocument/didChange',dict(textDocument=dict(doc,version=102),contentChanges=[dict(text=formatted)]))
    issue, = recv()['params']['diagnostics']
    start = len(formatted.splitlines()[1].split('socre')[0].encode('utf-16-le'))//2
    assert issue['range']['start']==dict(line=1,character=start), issue
    fix, = query('codeAction',range=issue['range'],context=dict(diagnostics=[issue]))
    assert fix['edit']['documentChanges'][0]['edits'][0]['newText']=='score'
    thai = 'fn เพิ่ม(ที่) = ที่ + 1\nน้ำ = เพิ่ม(2)\nprint(น้ำ, น้า)\n'
    send('textDocument/didChange',dict(textDocument=dict(doc,version=103),contentChanges=[dict(text=thai)]))
    issue, = recv()['params']['diagnostics']
    assert issue['range']==dict(start=dict(line=2,character=11),end=dict(line=2,character=14)), issue
    fix, = query('codeAction',range=issue['range'],context=dict(diagnostics=[issue]))
    assert fix['edit']['documentChanges'][0]['edits'][0]['newText']=='น้ำ'
    use = dict(line=1,character=8)
    assert query('definition',position=use)['range']['start']==dict(line=0,character=3)
    assert 'เพิ่ม' in json.dumps(query('hover',position=use),ensure_ascii=False)
    send('textDocument/didClose',dict(textDocument=doc))
    assert not recv()['params']['diagnostics']
    send('shutdown',{},True)
    send('exit',{})
    assert server.wait(timeout=5)==0
    print(f'LSP 100 edits median {statistics.median(times):.3f} ms p95 {sorted(times)[94]:.3f} ms')

try:
    with tempfile.TemporaryDirectory(prefix='tai ไทย ') as tmp:
        check(Path(tmp))
finally:
    if server.poll() is None:
        server.kill()
        server.wait()
