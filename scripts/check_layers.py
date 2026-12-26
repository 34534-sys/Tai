"""Compare layers for pictures with PyTorch: predictions, gradients and running statistics.

The script writes a model file with weights of its own. One step of plain gradient descent
over the whole table shows the gradient as the difference between two model files."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

import numpy as np
import torch
from torch import nn

cli = Path(sys.argv[1]).resolve()
torch.manual_seed(4)
rng = np.random.default_rng(4)


def bits(x):
    return struct.unpack('<I', struct.pack('<f', x))[0]


def record(m):
    if isinstance(m, nn.Linear):
        return 0, m.in_features, m.out_features, 0, 0, 0
    if isinstance(m, nn.Conv2d):
        return 5, m.in_channels, m.out_channels, m.kernel_size[0], m.stride[0], m.padding[0]
    if isinstance(m, nn.MaxPool2d):
        return 6, m.kernel_size, m.stride, 0, 0, 0
    if isinstance(m, (nn.BatchNorm1d, nn.BatchNorm2d)):
        return 7, m.num_features, 0, 0, 0, 0
    if isinstance(m, nn.Dropout):
        return 8, bits(m.p), 0, 0, 0, 0
    return {nn.ReLU: 1, nn.Sigmoid: 2, nn.Tanh: 3, nn.Softmax: 4, nn.Flatten: 9}[type(m)], 0, 0, 0, 0, 0


def parts(m):
    """The numbers of a layer in the order of the file."""
    if isinstance(m, nn.Linear):
        return [m.weight.T, m.bias]
    if isinstance(m, nn.Conv2d):
        return [m.weight, m.bias]
    if isinstance(m, (nn.BatchNorm1d, nn.BatchNorm2d)):
        return [m.weight, m.bias, m.running_mean, m.running_var]
    return []


def numbers(net):
    all = [p.detach().numpy().ravel() for m in net for p in parts(m)]
    return np.concatenate(all).astype('<f4')


def write(net, path):
    head = b'TAI-NN\0\x02' + struct.pack('<I', len(net))
    layers = b''.join(struct.pack('<B5I', *record(m)) for m in net)
    path.write_bytes(head + layers + numbers(net).tobytes())
    return len(head + layers)


def literal(x):
    return f'reshape(tensor({x.ravel().tolist()}), {list(x.shape)})'


def close(got, want, what):
    np.testing.assert_allclose(got, want, rtol=RTOL, atol=ATOL, err_msg=what)


# Chosen before the first run, see the design of 1.4. A gradient here is the difference of two
# Float32 weights, so it cannot be closer than those are.
RTOL, ATOL = 1e-5, 1e-6
GRADIENT = 2e-6

nets = {
    'plain': ([nn.Conv2d(2, 3, 3), nn.Flatten(), nn.Linear(3 * 4 * 5, 2)], (4, 2, 6, 7)),
    'stride': ([nn.Conv2d(3, 4, 3, 2, 1), nn.Tanh(), nn.Flatten(), nn.Linear(4 * 4 * 3, 3)], (3, 3, 7, 5)),
    'wide': ([nn.Conv2d(1, 2, 5, 3, 4), nn.Flatten(), nn.Linear(2 * 4 * 4, 1)], (2, 1, 6, 6)),
    'one': ([nn.Conv2d(4, 2, 1), nn.Flatten(), nn.Linear(2 * 3 * 3, 2)], (3, 4, 3, 3)),
    'pool': ([nn.Conv2d(1, 3, 3, 1, 1), nn.ReLU(), nn.MaxPool2d(2, 2), nn.Flatten(), nn.Linear(27, 2)], (5, 1, 7, 6)),
    'overlap': ([nn.Conv2d(1, 2, 3), nn.MaxPool2d(3, 1), nn.Flatten(), nn.Linear(2 * 3 * 2, 2)], (3, 1, 7, 6)),
    'norm': ([nn.Conv2d(2, 3, 3, 1, 1), nn.BatchNorm2d(3), nn.ReLU(), nn.Flatten(), nn.Linear(75, 2)], (4, 2, 5, 5)),
    'norm of rows': ([nn.Linear(5, 4), nn.BatchNorm1d(4), nn.Sigmoid(), nn.Linear(4, 2), nn.Softmax(-1)], (6, 5)),
    'two': ([nn.Conv2d(1, 4, 3, 1, 1), nn.BatchNorm2d(4), nn.ReLU(), nn.MaxPool2d(2, 2),
             nn.Conv2d(4, 6, 3, 1, 1), nn.BatchNorm2d(6), nn.ReLU(), nn.MaxPool2d(2, 2),
             nn.Flatten(), nn.Dropout(0.0), nn.Linear(24, 3), nn.Softmax(-1)], (7, 1, 8, 8)),
}
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    for name, (layers, shape) in nets.items():
        net = nn.Sequential(*layers)
        for m in net:
            if isinstance(m, (nn.BatchNorm1d, nn.BatchNorm2d)):
                m.running_mean.uniform_(-1, 1)
                m.running_var.uniform_(.5, 2)
                nn.init.uniform_(m.weight, .5, 1.5)
                nn.init.uniform_(m.bias, -1, 1)
        x = rng.normal(size=shape).astype(np.float32)
        net.eval()
        wanted = net(torch.tensor(x)).detach().numpy()
        y = rng.normal(size=wanted.shape).astype(np.float32)
        before, after = folder / 'before.model', folder / 'after.model'
        start = write(net, before)
        old = numbers(net)
        script = folder / 'layers.tai'
        script.write_text(f'''
x = {literal(x)}
y = {literal(y)}
model = load("before.model")
print(join(map(flatten(predict(model, x)), fn(v) = str(v)), " "))
loss = train(model, x, y, {{"epochs": 1, "batch_size": {shape[0]}, "optimizer": "sgd", "lr": 1.0, "shuffle": false}})
print(loss)
overwrite_model(model, "after.model")
''')
        # In Float64, so that only the rounding of Tai is measured.
        net.double().train()
        loss = nn.functional.mse_loss(net(torch.tensor(x).double()), torch.tensor(y).double())
        loss.backward()
        stats = [m for m in net if isinstance(m, (nn.BatchNorm1d, nn.BatchNorm2d))]
        for mode in ['off', 'always']:
            import os
            out = subprocess.run([cli, 'run', script], cwd=folder, text=True, capture_output=True,
                                 env={**os.environ, 'TAI_JIT': mode})
            assert out.returncode == 0, f'{name}: {out.stderr}'
            line, got_loss = out.stdout.splitlines()
            close(np.array(line.split(), float), wanted.ravel(), f'{name}: predictions')
            close(float(got_loss), loss.item(), f'{name}: loss')
            data = after.read_bytes()
            assert data[:start] == before.read_bytes()[:start]
            new, at = np.frombuffer(data[start:], '<f4'), 0
            for m in net:
                for i, p in enumerate(parts(m)):
                    size = p.numel()
                    a, b = old[at:at + size], new[at:at + size]
                    at += size
                    if i > 1:
                        close(b, p.numpy().ravel(), f'{name}: running statistics')
                        continue
                    grad = (m.weight.grad.T if isinstance(m, nn.Linear) else m.weight.grad) if i == 0 else m.bias.grad
                    np.testing.assert_allclose(a - b, grad.numpy().ravel(), rtol=RTOL, atol=GRADIENT,
                                               err_msg=f'{name}: gradient of {m}')
            assert at == len(new)
        print(name, 'same as PyTorch,', len(old), 'numbers')
