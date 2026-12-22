"""Publish the active revision with only reachable objects and reviewed shaders."""

import argparse
import json
import shutil
import subprocess
import sys
from pathlib import Path
import terrain_pack as pack

sys.path.insert(0, str(pack.ROOT / 'tools/sashiko-cli/python'))
from desktop_package import shaders, shader_files


def physical_base(doc):
    base = dict(format=doc['format'], recipe=doc['recipe'], layers=[], rivers=None)
    # Match BedrockSettings::relief_key. Pins and material weathering
    # must not invalidate the base, routing and pool graph stages.
    strata = doc.get('bedrock') or {}
    if strata.get('exfoliation_m', 0):
        fields = ('exfoliation_m', 'joint_azimuth_deg', 'joint_spacing_m')
        base['bedrock'] = {k: strata[k] for k in fields if k in strata}
    return base


def publish(project, args):
    out = args.output.resolve() / 'game'
    # Use ordinary graph steps for the large independently reusable products.
    # The input view contains the current source, never unrelated undo revisions.
    work = project / '.sashiko'
    materials = project / 'assets'
    assets = work / 'assets'
    if args.packs:
        pack.install(args.packs, materials)
    import catalog

    # Snapshot an existing review without creating a case or changing its palette.
    case = work / 'terrain'

    def active():
        if not (case / 'review.json').is_file():
            return project / 'terrain.json'
        base = pack.load(case / 'review.json')['base']
        catalog.digest(base)
        return case / 'sources' / base

    path = active()
    fingerprint = pack.sha(path)
    doc = pack.load(path)
    if path.parent != project and fingerprint != path.name:
        raise ValueError('damaged active terrain source')
    if pack.sha(path) != fingerprint:
        raise ValueError('source changed while preparing project')
    graph = work / 'graph'
    graph.mkdir(exist_ok=True, parents=True)
    shaders(assets, 'terrain')
    plants = doc.get('scene', {}).get('plants', [])
    tools = ['-p', 'sashiko-terrain-editor']
    grass = doc.get('scene', {}).get('meadow', {}).get('stands', [])
    if plants or grass:
        tools += ['-p', 'sashiko-vegetation-studio']
    subprocess.run(
        ['cargo', 'build', '--release', '--quiet', '--locked', *tools], cwd=pack.ROOT, check=True
    )
    import vegetation

    release = vegetation.release_dir(pack.ROOT)
    stage(release, graph, 'terrain-editor.exe')
    shutil.copyfile(Path(__file__).with_name('terrain_step.py'), graph / 'step.py')
    for name in ['terrain_pack.py', 'substrate.py', 'vegetation.py', 'terrain_material.py']:
        stage(Path(__file__).parent, graph, name)
    shutil.copyfile(catalog.__file__, graph / 'catalog.py')
    surf = graph / 'surface'
    plant = graph / 'plant-source'
    library = pack.load(materials / 'library.json') if (materials / 'library.json').exists() else {}
    selection = materials / 'selection.json'
    if selection.exists():
        sel = pack.load(selection)
        if 'substrate' in doc:
            sel.update(zip(pack.BASE, doc['substrate']))
        if 'palette' in doc:
            sel['cover'] = [m['id'] for m in doc['palette']]
        chosen = [sel[k] for k in pack.BASE] + sel['cover']
        view = catalog.project_view(materials, surf, library, chosen, True)
        if 'palette' in doc:
            for m in doc['palette']:
                view['materials'][m['id']]['surface'] = m
        else:
            doc['palette'] = [view['materials'][i]['surface'] for i in sel['cover']]
        pack.replace(surf / 'library.json', view)
        pack.replace(surf / 'selection.json', sel)
    else:
        if doc.get('substrate'):
            raise ValueError('missing project surface selection')
        catalog.project_view(materials, surf, {}, [], False)
        pack.replace(surf / 'palette.json', doc.get('palette', pack.load(pack.PRESET)))
    ids = sorted({p['asset'] for p in plants} | set(grass))
    view = catalog.project_view(materials, plant, library, ids, False)
    pack.replace(plant / 'library.json', view)
    if ids:
        stage(release, plant, 'vegetation.exe')

    vegetation.stage_stands(plant, work / 'stands.json', plant / 'vegetation.exe')
    # Stage only physical inputs for geometry. Image and response changes
    # with the same slot IDs cannot invalidate the hydraulic calculation.
    import copy

    base = physical_base(doc)
    pack.replace(graph / 'base.json', base)
    layers = dict(base, layers=doc['layers'])
    if 'palette' in doc:
        palette = pack.load(pack.PRESET)
        for m, chosen in zip(palette, doc['palette'], strict=True):
            m['id'] = chosen['id']
        layers['palette'] = palette
    pack.replace(graph / 'layers.json', layers)
    routing = copy.deepcopy(layers)
    routing['rivers'] = doc['rivers']
    pack.replace(graph / 'routing.json', routing)
    pack.replace(graph / 'grid.json', base)
    pack.replace(graph / 'placement.json', dict(base, scene=dict(plants=plants)))
    pack.replace(graph / 'source.json', doc)
    for name in shader_files(assets, 'terrain'):
        stage(assets, graph, name)
    config = project / 'sashiko-assets.toml'
    if not config.exists():
        config = pack.ROOT / 'examples/terrain-walk/sashiko-assets.toml'
    import tempfile

    with tempfile.TemporaryDirectory(dir=work) as temp:
        export = Path(temp) / 'export'
        subprocess.run(
            [
                'cargo',
                'run',
                '--release',
                '--quiet',
                '--locked',
                '-p',
                'sashiko-asset-cook',
                '--',
                'export',
                '--project',
                config,
                '--local',
                '--target',
                'play',
                '--output',
                export,
            ],
            cwd=pack.ROOT,
            check=True,
        )
        if path != active() or fingerprint != pack.sha(path):
            raise ValueError('terrain changed while cooking')
        # Refresh the editable preview only after successful validation.
        if library and library != pack.load(materials / 'library.json'):
            raise ValueError('project materials changed while cooking')
        refresh(export / 'terrain', assets)
        if selection.exists():
            pack.replace(assets / 'substrate.json', [sel[k] for k in pack.BASE])
        out.mkdir(exist_ok=True, parents=True)
        emit(export / 'terrain', export, out)


def stage(root, dest, name):
    path = dest / name
    path.parent.mkdir(exist_ok=True, parents=True)
    if not path.exists() or pack.sha(path) != pack.sha(root / name):
        shutil.copyfile(root / name, path)


def refresh(world, assets):
    rev = pack.load(world / 'terrain.json')
    resources = pack.load(world / 'revisions' / rev)['resources']
    for name, ref in resources['maps'].items():
        if name not in pack.RUNTIME:
            raise ValueError('unknown landscape image')
        dest = assets / name
        if not dest.exists() or pack.sha(dest) != ref['hash']:
            shutil.copyfile(world / 'objects' / ref['hash'], dest)
    pack.replace(assets / 'palette.json', resources['palette'])
    pack.replace(assets / 'response.json', resources['uptake'])
    for name, ref in resources['vegetation'].items():
        if Path(name).name != name:
            raise ValueError('invalid vegetation path')
        (assets / 'plants').mkdir(exist_ok=True)
        shutil.copyfile(world / 'objects' / ref['hash'], assets / 'plants' / name)


def formation_pages(formations):
    if formations is None:
        return
    yield from formations['sites']
    rocks = formations['rocks']
    if rocks is None:
        return
    yield from rocks['maps']
    for prototype in rocks['prototypes']:
        yield from prototype['lods']
        yield prototype['collision']
        yield prototype['indirect']
    yield from rocks['placements']


def emit(world, assets, out):
    rev = pack.load(world / 'terrain.json')
    catalog = pack.load(world / 'revisions' / rev)
    resources = catalog['resources']
    blobs = (
        catalog['pages']
        + resources['detail']
        + (resources['water'] or [])
        + list(formation_pages(resources['formations']))
        + list(resources['maps'].values())
        + list(resources['vegetation'].values())
    )
    # Empty tiles and repeated prototypes can point to the same object.
    files = ['terrain.json', 'revisions/' + rev] + list(
        dict.fromkeys('objects/' + ref['hash'] for ref in blobs)
    )
    for name in files:
        path = out / 'terrain' / name
        path.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(world / name, path)
    stages = list(shader_files(assets, 'terrain'))
    for name in stages:
        dest = out / name
        dest.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(assets / name, dest)
    pack.replace(
        out / 'package.json',
        dict(version=1, mount='assets', files=stages + ['terrain/' + n for n in files]),
    )


def main(project):
    parser = argparse.ArgumentParser()
    parser.add_argument('output', type=Path)
    parser.add_argument('--packs', type=Path)
    parser.add_argument('--data', type=Path, help='Use a separate landscape directory')
    args = parser.parse_args()
    publish(args.data.resolve() if args.data else project, args)
