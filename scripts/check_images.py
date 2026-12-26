"""Compare pictures that Tai reads, writes and resizes with Pillow."""
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import numpy as np
from PIL import Image, ImageOps

cli = Path(sys.argv[1]).resolve()
rng = np.random.default_rng(7)
code, wanted = [], []


def expect(line, value, tolerance, what):
    """`line` gives a Tensor."""
    p = f'p{len(wanted)}'
    code.append(f'{p} = {line}\nprint(json_encode(shape({p})))\nprint(json_encode(flatten({p})))')
    value = np.asarray(value, np.float64)
    wanted.append((value[None] if value.ndim == 2 else value.transpose(2, 0, 1), tolerance, what))


smooth = np.add.outer(np.arange(23) * 7, np.arange(31) * 3).astype(np.uint8)
color = np.stack([smooth, smooth[::-1], 255 - smooth], -1)
noise = rng.integers(0, 256, (23, 31, 3), dtype=np.uint8)
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    rgb = Image.fromarray(noise)
    alpha = rgb.convert('RGBA')
    alpha.putalpha(Image.fromarray(smooth))
    png = {
        'rgb': rgb, 'gray': rgb.convert('L'), 'alpha': alpha, 'gray_alpha': alpha.convert('LA'),
        'palette': rgb.quantize(17), 'bits': rgb.convert('1'),
    }
    for name, picture in png.items():
        picture.save(folder / f'{name}.png')
        gray = picture.mode in ('L', 'LA', '1')
        expect(f'read_image("{name}.png")', np.asarray(picture.convert('L' if gray else 'RGB')) / 255, 1e-6, name)
    deep = rng.integers(0, 65536, (5, 6), dtype=np.uint16)
    Image.fromarray(deep).save(folder / 'deep.png')
    expect('read_image("deep.png")', deep / 65535, 1e-6, 'deep')
    # Two decoders of JPEG may differ by a few steps of 255.
    jpeg = {'plain': {}, 'progressive': {'progressive': True}, 'full': {'subsampling': 0}, 'half': {'subsampling': 2}}
    for name, options in jpeg.items():
        Image.fromarray(color).save(folder / f'{name}.jpg', quality=90, **options)
        close = 4.5 if name != 'half' else 12
        expect(f'read_image("{name}.jpg")', np.asarray(Image.open(folder / f'{name}.jpg')) / 255, close / 255, name)
    Image.fromarray(smooth).save(folder / 'gray.jpg')
    expect('read_image("gray.jpg")', np.asarray(Image.open(folder / 'gray.jpg')) / 255, 3 / 255, 'gray jpeg')
    for turn in range(1, 9):
        exif = Image.Exif()
        exif[0x0112] = turn
        Image.fromarray(color).save(folder / f'turn{turn}.jpg', exif=exif, subsampling=0, quality=95)
        upright = ImageOps.exif_transpose(Image.open(folder / f'turn{turn}.jpg'))
        expect(f'read_image("turn{turn}.jpg")', np.asarray(upright) / 255, 4.5 / 255, f'turn {turn}')
    for rows, columns in [(23, 31), (46, 62), (11, 15), (7, 40), (1, 1), (50, 3)]:
        small = [np.asarray(Image.fromarray((noise[..., c] / 255).astype(np.float32)).resize((columns, rows), Image.BILINEAR))
                 for c in range(3)]
        expect(f'resize_image(read_image("rgb.png"), {rows}, {columns})', np.stack(small, -1), 2e-6, f'{rows} x {columns}')
    code.append('write_image("out.png", read_image("rgb.png"))\nwrite_image("out_gray.png", read_image("gray.png"))')
    code.append('write_image("out.jpg", read_image("plain.jpg"))\noverwrite_image("out.jpg", read_image("plain.jpg"))')
    (folder / 'images.tai').write_text('\n'.join(code) + '\n')
    subprocess.run([cli, 'build', 'images.tai', '-o', 'built'], cwd=folder, check=True, stdout=subprocess.DEVNULL)
    for command in [[cli, 'run', 'images.tai'], [folder / 'built']]:
        for out in folder.glob('out*'):
            out.unlink()
        lines = subprocess.check_output(command, cwd=folder, text=True).splitlines()
        assert len(lines) == 2 * len(wanted)
        for (value, tolerance, what), shape, numbers in zip(wanted, lines[::2], lines[1::2]):
            assert eval(shape) == list(value.shape), f'{what}: {shape} is not {value.shape}'
            off = np.abs(np.array(eval(numbers)) - value.ravel()).max()
            assert off <= tolerance, f'{what}: off by {off}'
        assert (np.asarray(Image.open(folder / 'out.png')) == noise).all()
        assert (np.asarray(Image.open(folder / 'out_gray.png')) == np.asarray(png['gray'])).all()
        again = np.asarray(Image.open(folder / 'out.jpg')).astype(int)
        assert np.abs(again - np.asarray(Image.open(folder / 'plain.jpg'))).max() < 20
        print(len(wanted), 'pictures same as Pillow')
