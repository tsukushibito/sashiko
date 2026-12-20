"""Seed a fresh editable reference library next to a packaged vegetation editor."""
import argparse
from pathlib import Path
import subprocess
import sys

STUDIO = Path(__file__).resolve().parent
sys.path.insert(0, str(STUDIO.parent / 'crates' / 'sashiko-asset-library'))
import catalog

PRESETS = {
    'noshiba': 'Noshiba',
    'chigaya': 'Chigaya',
    'mixed-grass': 'MixedGrass',
    'turf': 'Turf',
    'cogon': 'Cogon',
    'trail': 'Trail',
    'plumes': 'Plumes',
    'custom-grass': 'Custom',
}


def prepare(root):
    assets = root / 'project' / 'assets'
    if (assets / 'library.json').exists():
        raise FileExistsError('Use a fresh location. Keep the editable project.')
    assets.mkdir(parents=True, exist_ok=True)
    exe = root / 'vegetation.exe'
    source = root / 'vegetation' / 'materials'
    images = {
        key: catalog.put(assets, source / name)
        for key, name in [('soil', 'soil.png'), ('soil-normal', 'soil_normal.png'),
                          ('fibre', 'grass_fibre.png')]
    }
    info = catalog.load(source / 'generation.json')
    for key in PRESETS:
        name = 'mixed-grass' if key == 'custom-grass' else key
        output = root / 'presets' / key
        subprocess.run([exe, 'design', '--preset', name, '--out', output], check=True)
        design = catalog.load(output / 'design.json')
        kind = 'grass-stand' if design['plot'] == 'stand' else 'grass-reference'
        catalog.insert(assets, dict(
            id=key, kind=kind, version=1, design=design, images=images,
            sources=[info['soil'], info['images']['grass_fibre.png']],
            license='Sashiko project (fibre), CC0-1.0 (soil)'))
        subprocess.run([exe, '--library', assets, 'validate', '--preset', key], check=True)
    for key, title in list(PRESETS.items()) + [('mixed-grass', 'Editor'), ('mixed-grass', 'Editor-Vulkan')]:
        opts = '--vulkan' if title == 'Editor-Vulkan' else ''
        if title in ('MixedGrass', 'Trail'):
            opts += ' --camera low --breeze'
        if title == 'Plumes':
            opts += ' --camera eye --breeze'
        (root / (title + '.cmd')).write_text(
            '@echo off\nsetlocal\npushd "%~dp0"\n'
            f'vegetation.exe --library project\\assets edit --preset {key} '
            f'--out project\\exports\\{key} {opts} %*\n'
            'set "ec=%errorlevel%"\nif not "%ec%"=="0" pause\npopd\nexit /b %ec%\n',
            encoding='ascii')
    (root / '使い方.txt').write_text(
        '草地の制作と比較\n\n'
        'Editor / Editor-Vulkan で混生の編集を開始します。MixedGrass は地上40cm、風ありです。\n'
        'Noshiba・Chigaya は単株、Turf・Cogon は1㎡の単一種、Trail は踏み跡、Plumes は白い穂です。\n'
        '左ドラッグで回転、右ドラッグで移動、ホイールで拡大、F で全景。環境で風・時刻・濡れを調整します。\n'
        'Ctrl+S で選択中の素材を保存します。Ctrl+O は再読込、Ctrl+E は glTF 出力です。\n'
        '単株の「群落」で作った群落は Custom へ保存します。既存の群落では「比較」で更新する種を選び、\n'
        'Space で旧版と新版を比較し、B で保存または Ctrl+Z で戻してください。\n'
        'project は編集可能な原本、presets は初期設計の控えです。Terrain Studio の地形には反映しません。\n',
        encoding='utf-8-sig')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('bundle', type=Path)
    prepare(parser.parse_args().bundle.resolve())
