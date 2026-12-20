"""Cook the used subset of a project library, in stable asset ID order."""

from pathlib import Path
from tempfile import TemporaryDirectory
import shutil
import struct
import subprocess

from PIL import Image
import catalog

TREES = ('sugi', 'keyaki', 'akamatsu', 'sugi-clearing', 'sugi-margin', 'sugi-closed', 'sugi-dense')
HERBS = ('grass', 'fern', 'sasa', 'yellow-flower', 'blue-flower')


def packs(root, folder):
    exe = root / 'target/release/vegetation.exe'
    subprocess.run(
        ['cargo', 'build', '--locked', '--release', '-p', 'sashiko-vegetation-studio'],
        cwd=root,
        check=True,
    )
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


def cook(root, out, exe=None):
    records = catalog.load(root / 'library.json')['materials']
    exe = exe or (root / 'vegetation.exe').resolve()
    out.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory() as temp:
        runs = {'tree': [], 'herb': []}
        for key, record in sorted(records.items()):
            work = Path(temp) / catalog.identity(key)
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
