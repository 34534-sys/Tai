"""Compare predictions of ONNX models in Tai with ONNX Runtime, and look at damaged files."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import warnings

import numpy as np
import onnx
from onnx import helper, numpy_helper, TensorProto
import onnxruntime
import torch
from torch import nn

warnings.filterwarnings('ignore')
cli = Path(sys.argv[1]).resolve()
torch.manual_seed(3)
rng = np.random.default_rng(3)


class Residual(nn.Module):
    """Branches that meet again, as in models that find objects."""
    def __init__(self):
        super().__init__()
        self.a = nn.Sequential(nn.Conv2d(3, 8, 3, 2, 1, bias=False), nn.BatchNorm2d(8, eps=.001), nn.SiLU())
        self.b = nn.Conv2d(8, 8, 3, 1, 1)
        self.pool = nn.MaxPool2d(5, 1, 2)
        self.last = nn.Conv2d(24, 6, 1)

    def forward(self, x):
        a = self.a(x)
        b = a + self.b(a)
        p = self.pool(b)
        out = self.last(torch.cat([a, b, p], 1))
        return out.flatten(2).transpose(1, 2).softmax(-1)


nets = {
    'rows': (nn.Sequential(nn.Linear(4, 8), nn.Tanh(), nn.Linear(8, 3), nn.Softmax(-1)), (5, 4)),
    'digits': (nn.Sequential(nn.Conv2d(1, 4, 5), nn.ReLU(), nn.MaxPool2d(2), nn.Conv2d(4, 8, 3, padding=1), nn.BatchNorm2d(8),
                             nn.Sigmoid(), nn.MaxPool2d(2), nn.Flatten(), nn.Dropout(), nn.Linear(288, 10)), (2, 1, 28, 28)),
    'small': (nn.Sequential(nn.Conv2d(3, 8, 3, 2), nn.ReLU(), nn.AdaptiveAvgPool2d(1), nn.Flatten(), nn.Linear(8, 2)), (3, 3, 17, 20)),
    'branches': (Residual(), (1, 3, 32, 24)),
}


def single(op, inputs, shape, initial=(), version=13, **options):
    names = ['x'] + [f'c{i}' for i in range(len(initial))]
    node = helper.make_node(op, inputs or names, ['y'], name='only', **options)
    graph = helper.make_graph([node], 'g', [helper.make_tensor_value_info('x', TensorProto.FLOAT, shape)],
                              [helper.make_tensor_value_info('y', TensorProto.FLOAT, None)],
                              [numpy_helper.from_array(c, n) for c, n in zip(initial, names[1:])])
    return helper.make_model(graph, opset_imports=[helper.make_opsetid('', version)], ir_version=8)


def floats(*shape):
    return rng.normal(size=shape).astype(np.float32)


singles = {
    'transpose': (single('Transpose', None, [2, 3, 4], perm=[2, 0, 1]), (2, 3, 4)),
    'turn': (single('Transpose', None, [2, 3, 4]), (2, 3, 4)),
    'reshape': (single('Reshape', None, [2, 3, 4], [np.array([0, -1, 2])]), (2, 3, 4)),
    'concat': (single('Concat', ['x', 'c0', 'x'], [2, 3], [floats(2, 1)], axis=-1), (2, 3)),
    'divide': (single('Div', ['c0', 'x'], [2, 3], [floats(1, 3)]), (2, 3)),
    'less': (single('Sub', ['c0', 'x'], [2, 3], [floats(2, 1)]), (2, 3)),
    'gemm': (single('Gemm', None, [2, 3], [floats(3, 4)]), (2, 3)),
    'many': (single('MatMul', None, [2, 5, 3], [floats(3, 4)]), (2, 5, 3)),
    'old softmax': (single('Softmax', None, [2, 5], version=11), (2, 5)),
    'norm': (single('BatchNormalization', None, [2, 3, 4, 5], [floats(3), floats(3), floats(3), np.abs(floats(3))], epsilon=.01), (2, 3, 4, 5)),
    'part': (single('Slice', None, [4, 5, 6], [np.array([1, -4]), np.array([99, -1]), np.array([0, 2])]), (4, 5, 6)),
    'flat': (single('Flatten', None, [2, 3, 4], axis=2), (2, 3, 4)),
}
wrong = {
    'dilated': (single('Conv', None, [1, 1, 9, 9], [floats(1, 1, 3, 3)], dilations=[2, 2]), (1, 1, 9, 9), 'dilations'),
    'groups': (single('Conv', None, [1, 2, 9, 9], [floats(2, 1, 3, 3)], group=2), (1, 2, 9, 9), 'one group'),
    'unknown': (single('Einsum', None, [2, 2], equation='ii->i'), (2, 2), 'the model needs Einsum, which Tai cannot do yet'),
    'sides': (singles['flat'][0], (2, 3, 5), 'cannot take a Tensor of [2, 3, 5]'),
}


def tai(folder, source, mode='off'):
    (folder / 'm.tai').write_text(source)
    return subprocess.run([cli, 'run', 'm.tai'], cwd=folder, text=True, capture_output=True, env={**os.environ, 'TAI_JIT': mode})


def program(x, name):
    return (f'x = reshape(tensor({x.ravel().tolist()}), {list(x.shape)})\nmodel = load_onnx("{name}")\ny = predict(model, x)\n'
            'print(json_encode(shape(y)))\nprint(json_encode(flatten(y)))\n')


with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    for name, (net, size) in nets.items():
        torch.onnx.export(net.eval(), torch.zeros(size), folder / f'{name}.onnx', dynamo=False, opset_version=17,
                          input_names=['x'], dynamic_axes={'x': {0: 'n'}})
        singles[name] = (onnx.load(folder / f'{name}.onnx'), size)
    for name, (model, size) in singles.items():
        onnx.save(model, folder / 'a.onnx')
        x = floats(*size)
        [want] = onnxruntime.InferenceSession(folder / 'a.onnx', providers=['CPUExecutionProvider']).run(None, {'x': x})
        for mode in ['off', 'always']:
            out = tai(folder, program(x, 'a.onnx'), mode)
            assert out.returncode == 0, f'{name}: {out.stderr[-900:]}'
            shape, got = map(json.loads, out.stdout.splitlines())
            assert shape == list(want.shape), f'{name}: {shape} is not {want.shape}'
            np.testing.assert_allclose(got, want.ravel(), rtol=1e-4, atol=1e-5, err_msg=name)
    print(len(singles), 'models same as ONNX Runtime')
    for name, (model, size, reason) in wrong.items():
        onnx.save(model, folder / 'a.onnx')
        out = tai(folder, program(floats(*size), 'a.onnx'))
        assert out.returncode == 1 and reason in out.stderr, f'{name}: {out.stderr}'
    print(len(wrong), 'models refused with the reason')
