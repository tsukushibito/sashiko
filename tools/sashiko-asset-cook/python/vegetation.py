"""Cook the used subset of a project library, in stable asset ID order."""

from pathlib import Path
from tempfile import TemporaryDirectory
import copy
import hashlib
import json
import os
import shutil
import struct
import subprocess

from PIL import Image
import catalog

TREES = ('sugi', 'keyaki', 'akamatsu', 'sugi-clearing', 'sugi-margin', 'sugi-closed', 'sugi-dense')
HERBS = ('grass', 'fern', 'sasa', 'yellow-flower', 'blue-flower')


def release_dir(root):
    # Both pack creation and project cooking build the editor in root.
    # A worktree may direct Cargo to an isolated target outside that root.
    return root / os.environ.get('CARGO_TARGET_DIR', 'target') / 'release'


def packs(root, folder):
    exe = release_dir(root) / 'vegetation.exe'
    subprocess.run(
        ['cargo', 'build', '--locked', '--release', '-p', 'sashiko-vegetation-studio'],
        cwd=root,
        check=True,
    )
    grass_pack(root, folder / 'temperate-grass')
    originals = root / 'tools/sashiko-vegetation-studio/materials'
    for key in TREES + HERBS:
        tree = key in TREES
        dest = folder / ('temperate-trees' if tree else 'temperate-understory')
        with TemporaryDirectory() as temp:
            run = Path(temp)
            subprocess.run([exe, 'generate', '--preset', key, '--out', run], check=True)
            design = catalog.load(run / 'preset.json')
            trunk = 0
            images = {}
            sources = [key]
            if tree:
                material = design['species']['material']
                trunk = catalog.load(run / 'tree.json')['collider']['radius']
                for role in ('bark', 'twigs'):
                    images[role] = catalog.put(dest, originals / f'{material}_{role}.png')
                sources.append(catalog.load(originals / 'generation.json'))
            with Image.open(run / ('twigs.png' if tree else 'herb.png')) as preview:
                preview.resize((192, 192)).save(run / 'preview.png')
            images['preview.png'] = catalog.put(dest, run / 'preview.png')
            catalog.insert(
                dest,
                dict(
                    id=key,
                    kind='tree' if tree else 'herb',
                    version=1,
                    sources=sources,
                    license='Sashiko project',
                    design=design,
                    trunk=trunk,
                    images=images,
                ),
            )


def grass_pack(root, dest):
    exe = release_dir(root) / 'vegetation.exe'
    original = root / 'tools/sashiko-vegetation-studio/materials'
    gen = catalog.load(original / 'generation.json')
    images = {k: catalog.put(dest, original / name) for k, name in
              [('soil', 'soil.png'), ('soil-normal', 'soil_normal.png'),
               ('fibre', 'grass_fibre.png')]}
    for key in ('noshiba', 'chigaya', 'mixed-grass', 'turf', 'cogon', 'plumes', 'trail',
                'susuki', 'susuki-summer', 'susuki-autumn'):
        with TemporaryDirectory() as tmp:
            work = Path(tmp)
            for action in ['design', 'compare']:
                subprocess.run([exe, action, '--preset', key, '--out', work] +
                               (['--count', '1'] if action == 'compare' else []), check=True)
            with Image.open(next(work.glob('*.png'))) as im:
                im.resize((192, 96), Image.Resampling.LANCZOS).save(work / 'preview.png')
            design = catalog.load(work / 'design.json')
            if design['plot'] == 'stand':
                # Keep full blades at 30 cm and thin the distant strips and shadows.
                design['lod'] = [dict(end=v) for v in [1., 3.2, 9.5, 25., 64.]] + [{}]
            catalog.insert(dest, dict(
                id=key, kind='grass-stand' if design['plot'] == 'stand' else 'grass-reference',
                version=1, design=design,
                images={**images, 'preview.png': catalog.put(dest, work / 'preview.png')},
                license='Sashiko project (fibre), CC0-1.0 (soil)',
                sources=[gen['soil'], gen['images']['grass_fibre.png']]))
    catalog.replace(dest / 'manifest.json', {
        f.relative_to(dest).as_posix(): catalog.sha(f)
        for f in sorted(dest.rglob('*'))
        if f.is_file() and f.name not in ('manifest.json', '.library.lock')
    })


def herb_mesh(folder, target):
    # Exporter has one interleaved primitive per herb LOD. Keep only PNUV.
    with target.open('wb') as f:
        for level in range(3):
            base = folder / f'herb-{level}'
            meta = catalog.load(base.with_suffix('.gltf'))
            data = base.with_suffix('.bin').read_bytes()
            verts, indices = meta['bufferViews']
            n = meta['accessors'][0]['count']
            if (
                verts['byteStride'] != 48
                or verts['byteLength'] != 48 * n
                or indices['byteOffset'] != 48 * n
                or indices['byteLength'] + 48 * n != len(data)
            ):
                raise ValueError('unexpected vegetation export')
            f.write(struct.pack('<II', n, indices['byteLength'] // 4))
            for i in range(n):
                f.write(data[48 * i : 48 * i + 32])
            f.write(data[48 * n :])


def atlas(images, path, side):
    count = len(images)
    n = 1 if count == 1 else 2 if count <= 4 else 4
    if count > 16:
        raise ValueError('at most 16 different tree and 16 herb assets per resident landscape')
    cell = side // n
    sheet = Image.new('RGBA', (side, side))
    for i, source in enumerate(images):
        with Image.open(source) as img:
            tile = img.convert('RGBA').resize((cell, cell), Image.Resampling.LANCZOS)
            sheet.paste(tile, ((i % n) * cell, (i // n) * cell))
    with path.open('wb') as f:
        f.write(struct.pack('<III', side, side, side.bit_length()))
        while side:
            f.write(sheet.tobytes())
            side //= 2
            if side:
                sheet = sheet.resize((side, side), Image.Resampling.BOX)


def mesh_design(design):
    # Switching distances affect the header only. An absent lod array is
    # identical to an array of default controls.
    shape = copy.deepcopy(design)
    shape.pop('response', None)
    for level in shape.get('lod', []):
        level.pop('end', None)
        level.pop('fade', None)
    if not any(shape.get('lod', [])):
        shape.pop('lod', None)
    return shape


def stand_files(key):
    return [key + '.grass'] + [f'{key}.{i}.gmap' for i in range(3)]


def stage_stands(root, cache, exe):
    """Cache the local skeleton and three checked map references for each stand."""
    records = catalog.load(root / 'library.json')['materials']
    selected = {catalog.identity(k): v for k, v in records.items() if v['kind'] == 'grass-stand'}
    old = catalog.load(cache) if cache.exists() else {}
    generator = catalog.sha(exe) if selected else ''
    current = {}
    for key, record in selected.items():
        data = [generator, mesh_design(record['design']), record['images']]
        shape = hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()
        target = root / (key + '.grass')
        prev = old.get(key, {})
        maps = [root / name for name in stand_files(key)[1:]]
        with TemporaryDirectory(dir=root) as tmp:
            work = Path(tmp)
            def run(action):
                subprocess.run([exe, '--library', root, action, '--preset', key, '--out', work],
                               check=True)

            if (prev.get('shape') == shape and target.is_file()
                    and catalog.sha(target) == prev.get('sha')
                    and all(m.is_file() for m in maps)
                    and [catalog.sha(m) for m in maps] == prev.get('maps')):
                run('stand-profile')
                profile = (work / 'profile').read_bytes()
                with target.open('rb') as saved:
                    changed = saved.read(len(profile)) != profile
                if changed:
                    shutil.copyfile(target, work / 'stand.grass')
                    with (work / 'stand.grass').open('r+b') as updated:
                        updated.write(profile)
                    os.replace(work / 'stand.grass', target)
                else:
                    current[key] = prev
                    continue
            else:
                run('stand')
                for i, path in enumerate(maps):
                    os.replace(work / f'stand.{i}.gmap', path)
                os.replace(work / 'stand.grass', target)
            current[key] = dict(shape=shape, sha=catalog.sha(target),
                            maps=[catalog.sha(m) for m in maps])
    for key in old.keys() - selected.keys():
        for name in stand_files(catalog.identity(key)):
            (root / name).unlink(missing_ok=True)
    if current != old:
        catalog.replace(cache, current)


def cook(root, out, exe=None, previous=None):
    records = catalog.load(root / 'library.json')['materials']
    exe = exe or (root / 'vegetation.exe').resolve()
    out.mkdir(parents=True, exist_ok=True)
    if previous is not None:
        for key, entry in records.items():
            if entry['kind'] == 'grass-stand':
                for name in stand_files(catalog.identity(key)):
                    if (previous / name).is_file():
                        shutil.copyfile(previous / name, root / name)
        if (previous / 'stands.json').exists():
            shutil.copyfile(previous / 'stands.json', out / 'stands.json')
        stage_stands(root, out / 'stands.json', exe)
    with TemporaryDirectory() as temp:
        runs = {'tree': [], 'herb': []}
        for key, record in sorted(records.items()):
            work = Path(temp) / catalog.identity(key)
            if record['kind'] == 'grass-stand':
                for name in stand_files(catalog.identity(key)):
                    shutil.copyfile(root / name, out / name)
                continue
            subprocess.run(
                [exe, '--library', root, 'generate', '--preset', key, '--out', work], check=True
            )
            runs[record['kind']].append(work)
            if record['kind'] == 'tree':
                shutil.copyfile(work / 'model.tree', out / (key + '.tree'))
            else:
                herb_mesh(work, out / (key + '.herb'))
        for kind, src, dest, side in [
            ('tree', 'bark', 'bark', 512),
            ('tree', 'normal', 'wood_n', 1024),
            ('tree', 'twigs', 'twigs', 1024),
            ('herb', 'herb', 'leaves', 1024),
        ]:
            if runs[kind]:
                atlas([r / (src + '.png') for r in runs[kind]], out / (dest + '.rgba'), side)
    catalog.replace(out / 'ids.json', sorted(records))
