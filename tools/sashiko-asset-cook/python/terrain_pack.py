"""Project-owned terrain libraries. Packs are ordinary directories of indexed images."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import tempfile
from PIL import Image

ROOT = Path(__file__).resolve().parents[3]
PRESET = Path(__file__).with_name('palette.json')
if not PRESET.exists():
    PRESET = ROOT / 'crates/sashiko-terrain/src/palette.json'
BASE = {
    'soil': ['soil.rgba', 'soil_n.rgba'],
    'gravel': ['gravel.rgba', 'gravel_n.rgba'],
    'stone': ['stone.rgba', 'stone_n.rgba'],
}
SKY = ['brdf.hdr16', 'irradiance.hdr16', 'specular.hdr16']
ORIGINS = [
    ['forrest_ground_01', 'roots'],
    ['leafy_grass'],
    ['forrest_ground_01', 'dry_ground_01'],
    ['forest_leaves_02'],
    ['forest_leaves_03', 'roots'],
]


import sys

if not Path(__file__).with_name('catalog.py').exists():
    sys.path.insert(0, str(ROOT / 'tools/crates/sashiko-asset-library'))
from catalog import sha, load, replace, identity, put, image, insert, import_material

RUNTIME = {
    n + '.rgba'
    for n in (
        'soil',
        'soil_n',
        'stone',
        'stone_n',
        'woodgrain',
        'gravel',
        'gravel_n',
        'relief',
        'sward',
        'sward_relief',
    )
} | set(SKY) | {'timber.mesh'}


def atlas_tile(source, slot, dest):
    with source.open('rb') as f, dest.open('wb') as out:
        if struct.unpack('<III', f.read(12)) != (6144, 4096, 7):
            raise ValueError('bad atlas')
        for level in range(7):
            n = 2048 >> level
            slab = f.read(n * n * 24)
            if len(slab) != n * n * 24:
                raise ValueError('truncated atlas')
            start = (slot // 3 * n * 3 + slot % 3) * n * 4
            for y in range(n):
                i = start + y * n * 12
                out.write(slab[i : i + n * 4])


def mineral_images(assets, scans, origins, key, prefix, out):
    # Width and normal-strength changes start from the unfiltered scan.
    # Decoding the cooked first mip would filter soil and gravel twice.
    def original(suffix):
        name = f'{prefix}_{suffix}_2k.jpg'
        if sha(scans / name) != origins[name][1]:
            raise ValueError('ground original mismatch')
        return scans / name

    files = {n: assets / n for n in BASE[key]}
    if key != 'stone':
        files.update(ao=original('ao'), height=original('disp'), roughness=original('rough'))
    for name, suffix in zip(BASE[key], ('diff', 'nor_gl')):
        png = name + '.png'
        files[png] = out / png
        if key == 'stone':
            size = (1024, 1024)
        else:
            with Image.open(original(suffix)) as scan:
                size = scan.size
                scan.convert('RGB').save(files[png], compress_level=2)
        if key == 'stone' or suffix == 'diff':
            with files[name].open('rb') as f:
                f.seek(12)
                cooked = Image.frombytes('RGBA', size, f.read(size[0] * size[1] * 4))
            if key == 'stone':
                cooked.save(files[png], compress_level=2)
            if suffix == 'diff':
                files['preview.png'] = out / 'preview.png'
                cooked.resize((192, 192)).save(files['preview.png'])
    return files


def packs(assets, sources, folder, scans=None):
    scans = scans or assets.parent / 'source'
    origins = load(sources)

    def register(root, key, files, match, surface=None):
        record = dict(
            id=key,
            kind=key if surface is None else "cover",
            version=1,
            license='CC0-1.0',
            terms='https://polyhaven.com/license',
            sources={n: row for n, row in origins.items() if any(n.startswith(a) for a in match)},
            images={n: put(root, p) for n, p in files.items()},
        )
        if surface is None:
            import substrate

            record['settings'] = substrate.defaults(key)
        if surface is not None:
            record['surface'] = surface
        if not record['sources']:
            raise ValueError(key)
        insert(root, record)

    essential = folder / 'terrain-essentials'
    temperate = folder / 'temperate-ground'
    for key, prefix in zip(BASE, ['rocky_trail_02', 'forest_ground_04', 'cliff_side']):
        with tempfile.TemporaryDirectory() as t:
            files = mineral_images(assets, scans, origins, key, prefix, Path(t))
            register(essential, key, files, [prefix, 'goegap'] if key == 'soil' else [prefix])
    doc = load(essential / 'library.json')
    doc['environment'] = {name: put(essential, assets / name) for name in SKY}
    replace(essential / 'library.json', doc)
    replace(
        essential / 'riverbank.json',
        dict(base='soil', gravel='gravel', bank_width_m=2.6, bank_height_m=1.2),
    )
    for i, material in enumerate(load(PRESET)):
        with tempfile.TemporaryDirectory() as t:
            files = {}
            for key in ['sward', 'sward_relief']:
                file = Path(t) / key
                atlas_tile(assets / (key + '.rgba'), i, file)
                files[key] = file
                im = Image.frombytes('RGBA', (2048, 2048), file.read_bytes()[: 2048 * 2048 * 4])
                png = key + '.png'
                files[png] = Path(t) / png
                im.save(files[png], compress_level=2)
                if key == 'sward':
                    files['preview.png'] = Path(t) / 'preview.png'
                    im.resize((192, 192)).save(files['preview.png'])
            register(temperate, material['id'], files, ORIGINS[i], material)
    import vegetation

    vegetation.packs(ROOT, folder)
    for root in (essential, temperate, folder / 'temperate-trees', folder / 'temperate-understory'):
        replace(
            root / 'manifest.json',
            {
                f.relative_to(root).as_posix(): sha(f)
                for f in sorted(root.rglob('*'))
                if f.is_file() and f.name not in ('manifest.json', '.library.lock')
            },
        )


def new_surface(
    root, key, name, albedo, normal=None, roughness=None, height=None, ao=None, flip_y=False
):
    """OpenGL normal convention, with a DirectX green-channel option."""
    import numpy as np

    def read(source, default, mode):
        if not source:
            return Image.new(mode, (1920, 1920), default)
        with Image.open(source) as im:
            return im.convert(mode).resize((1920, 1920), Image.Resampling.LANCZOS)

    rgb = read(albedo, 0, 'RGB')
    n = read(normal, (128, 128, 255), 'RGB')
    x, y, _ = n.split()
    if flip_y:
        y = y.point(lambda p: 255 - p)
    relief = Image.merge('RGBA', (x, y, read(height, 128, 'L'), read(ao, 255, 'L')))
    c = rgb.copy()
    c.putalpha(read(roughness, 180, 'L'))
    with tempfile.TemporaryDirectory() as tmp:
        files = {}
        for k, im in [('sward', c), ('sward_relief', relief)]:
            tile = Path(tmp) / k
            with tile.open('wb') as f:
                for level in range(7):
                    edge = 64 >> level
                    side = 1920 >> level
                    data = np.asarray(im.resize((side, side), Image.Resampling.BOX))
                    f.write(np.pad(data, ((edge, edge), (edge, edge), (0, 0)), mode='wrap').tobytes())
            files[k] = put(root, tile)
            im.save(tile, format='PNG')
            files[k + '.png'] = put(root, tile)
        rgb.resize((192, 192)).save(tile, format='PNG')
        files['preview.png'] = put(root, tile)
        surface = load(PRESET)[0]
        mean = ((np.asarray(rgb.resize((128, 128)), float) / 255) ** 2.2).mean(axis=(0, 1))
        surface.update(id=identity(key), name=name, albedo=mean.tolist())
        insert(
            root,
            dict(
                id=key,
                kind='cover',
                version=1,
                license='project',
                sources=[albedo.name],
                images=files,
                surface=surface,
            ),
        )


def cook(root, out, doc=None, selection=None):
    doc = doc or load(root / 'library.json')
    selection = selection or load(root / 'selection.json')
    layers = selection['cover']
    if len(layers) != 5 or len(set(layers)) != 5:
        raise ValueError('choose five distinct surface ids')
    records = doc['materials']
    out.mkdir(parents=True, exist_ok=True)
    cache = {}

    def get(key, name):
        digest = records[key]['images'][name]
        if digest not in cache:
            cache[digest] = image(root, digest)
        return cache[digest]

    palette = [records[key]['surface'] for key in layers]
    if [m['id'] for m in palette] != layers:
        raise ValueError('palette key mismatch')
    for key in layers:
        for name in ('sward', 'sward_relief'):
            if get(key, name).stat().st_size != sum(4 * (2048 >> i) ** 2 for i in range(7)):
                raise ValueError('invalid atlas layer')
    import substrate

    substrate.bake(root, out, records, selection)
    for name in SKY:
        source = image(root, doc['environment'][name])
        if not (out / name).exists() or sha(out / name) != source.name:
            shutil.copyfile(source, out / name)
    for role in ['sward', 'sward_relief']:
        tiles = [get(layer, role) for layer in layers]
        fingerprint = hashlib.sha256(''.join(p.name for p in tiles).encode()).hexdigest()
        atlas = out / (role + '.rgba')
        manifest = root / ('.' + role + '.cache')
        if manifest.exists() and atlas.exists() and load(manifest) == [fingerprint, sha(atlas)]:
            continue
        import contextlib

        with contextlib.ExitStack() as stack:
            src = [stack.enter_context(path.open('rb')) for path in tiles]
            with tempfile.NamedTemporaryFile(dir=out, delete=False) as f:
                f.write(struct.pack('<III', 6144, 4096, 7))
                for level in range(7):
                    n = 2048 >> level
                    blank = bytes(4 * n)
                    for group in (src[:3], src[3:]):
                        for _ in range(n):
                            for file in group:
                                row = file.read(4 * n)
                                if len(row) != 4 * n:
                                    raise ValueError('truncated atlas layer')
                                f.write(row)
                            if len(group) == 2:
                                f.write(blank)
            os.replace(f.name, atlas)
        replace(manifest, [fingerprint, sha(atlas)])
    replace(out / 'palette.json', palette)
    replace(out / 'substrate.json', [selection[role] for role in BASE])
    return palette


def apply_palette(root, out, palette, bases=None):
    """A review revision owns its parameters and order, including on undo."""
    selection = load(root / 'selection.json')
    doc = load(root / 'library.json')
    previous = sha(root / 'library.json')
    if bases is not None:
        selection.update(zip(BASE, bases, strict=True))
    active = [identity(m['id']) for m in palette]
    if len(set(active)) != 5 or len(active) != 5:
        raise ValueError('choose five distinct surface ids')
    for m in palette:
        if 'surface' not in doc['materials'][m['id']]:
            raise ValueError('missing cover material')
        doc['materials'][m['id']]['surface'] = m
    selection['cover'] = active
    cook(root, out, doc, selection)
    import catalog

    with catalog.locked(root):
        current = load(root / 'library.json')
        if sha(root / 'library.json') != previous:
            raise ValueError('素材が別の画面で変更されました。再度開いてください。')
        if current != doc:
            replace(root / 'library.json', doc)
        replace(root / 'selection.json', selection)


def install(packs, root):
    groups = ['terrain-essentials', 'temperate-ground', 'temperate-trees', 'temperate-understory']
    if (packs / 'temperate-grass').exists():
        groups.append('temperate-grass')
    for sub in groups:
        source = packs / sub
        if load(source / 'manifest.json')['library.json'] != sha(source / 'library.json'):
            raise ValueError('corrupt library catalog')
        for key in load(source / 'library.json')['materials']:
            import_material(source, root, key)
    if (root / 'selection.json').exists():
        return
    replace(
        root / 'selection.json',
        dict(soil='soil', gravel='gravel', stone='stone', cover=[m['id'] for m in load(PRESET)]),
    )


def fallback(root):
    # No scans, packs, network or vegetation inputs required.
    import struct

    root.mkdir(exist_ok=True, parents=True)

    def write(name, n, pixel):
        with (root / (name + '.rgba')).open('wb') as f:
            f.write(struct.pack('<III', n, n, n.bit_length()))
            while n:
                f.write(bytes(pixel) * n * n)
                n //= 2

    for name, pixel in [
        ('soil', [113, 88, 67, 255]),
        ('gravel', [94, 86, 77, 255]),
        ('soil_n', [128, 128, 255, 255]),
        ('gravel_n', [128, 128, 255, 255]),
        ('relief', [196, 185, 220, 119]),
        ('stone', [96, 90, 85, 255]),
        ('stone_n', [128, 128, 255, 255]),
    ]:
        write(name, 1024 if name.startswith('stone') else 2048, pixel)
    for name, pixel in [('sward', [89, 101, 63, 180]), ('sward_relief', [128, 128, 128, 255])]:
        with (root / (name + '.rgba')).open('wb') as f:
            f.write(struct.pack('<III', 6144, 4096, 7))
            for i in range(7):
                f.write(bytes(pixel) * ((6144 >> i) * (4096 >> i)))
    for name, n in [
        ('brdf', 128 * 128),
        ('specular', sum((256 >> i) * (128 >> i) for i in range(5))),
        ('irradiance', 64 * 32),
    ]:
        (root / (name + '.hdr16')).write_bytes(struct.pack('<4e', 0.25, 0.25, 0.25, 1) * n)
    replace(root / 'palette.json', load(Path('surface/palette.json')))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    for key, paths in [
        ('packs', ['assets', 'sources', 'folder']),
        ('install', ['packs', 'root']),
        ('cook', ['root', 'out']),
        ('import', ['source', 'dest']),
        ('new', ['root']),
    ]:
        sub = commands.add_parser(key)
        for arg in paths:
            sub.add_argument(arg, type=Path)
        if key == 'packs':
            sub.add_argument('--scans', type=Path)
        if key == 'import':
            sub.add_argument('key')
            sub.add_argument('--new')
        if key == 'new':
            sub.add_argument('key')
            sub.add_argument('name')
            sub.add_argument('albedo', type=Path)
            for channel in ['normal', 'roughness', 'height', 'ao']:
                sub.add_argument('--' + channel, type=Path)
            sub.add_argument('--flip-y', action='store_true')
            sub.add_argument('--role', choices=BASE)
    opts = vars(parser.parse_args())
    action = opts.pop('command')
    if action == 'new' and opts.get('role'):
        import substrate

        return substrate.create(**opts)
    opts.pop('role', None)
    {'packs': packs, 'install': install, 'cook': cook, 'import': import_material, 'new': new_surface}[
        action
    ](**opts)


if __name__ == '__main__':
    main()
