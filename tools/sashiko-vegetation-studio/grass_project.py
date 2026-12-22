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
    'susuki': 'Susuki',
    'susuki-summer': 'Susuki-Summer',
    'susuki-autumn': 'Susuki-Autumn',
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
    write_launchers(root)


def write_launchers(root):
    prairie = '--prairie --breeze'
    extra = [
        ('mixed-grass', 'Editor', ''),
        ('mixed-grass', 'Editor-Vulkan', '--vulkan'),
        ('mixed-grass', 'Prairie', prairie),
        ('mixed-grass', 'Prairie-Vulkan', prairie + ' --vulkan'),
        ('mixed-grass', 'Prairie-LOD', prairie + ' --lod-colors'),
        ('plumes', 'Prairie-Plumes', prairie),
        ('trail', 'Prairie-Trail', prairie),
    ]
    for key, title, opts in [(key, title, '') for key, title in PRESETS.items()] + extra:
        if title in ('MixedGrass', 'Trail'):
            opts += ' --camera low --breeze'
        if title in ('Plumes', 'Susuki-Summer', 'Susuki-Autumn'):
            opts += ' --camera eye --breeze'
        (root / (title + '.cmd')).write_text(
            '@echo off\nsetlocal\npushd "%~dp0"\n'
            f'vegetation.exe --library project\\assets edit --preset {key} '
            f'--out project\\exports\\{key} {opts} %*\n'
            'set "ec=%errorlevel%"\nif not "%ec%"=="0" pause\npopd\nexit /b %ec%\n',
            encoding='ascii')
    (root / '使い方.txt').write_text(
        '草地の制作と比較\n\n'
        'Prairie で混生草原、Prairie-Plumes で白穂、Prairie-Trail で踏み跡を確認します。\n'
        'Prairie-Vulkan は Vulkan 版、Prairie-LOD は段ごとの色分け表示です。\n'
        'G で群落の試験区と草原を往復します。草原では左ドラッグで見回し、WASD で移動、\n'
        '左 Shift で加速、Q/E かホイールで高さを変更、F で開始地点に戻ります。\n'
        '40 cm、立ち、俯瞰は視点の高さです。30 cm は試験区で手前の葉・穂までの距離です。\n'
        '一時停止で風を止め、1〜6 で LOD 0〜5 を固定します。草原では中央の区画に適用し、\n'
        'I で区画を切り出し、0 で自動に戻ります。V の色分けは近い順に赤、橙、緑、水色、青、紫です。\n'
        'LOD タブで段を選び、P で変更前を A に記録、調整後に Space で A/B 比較します。\n'
        '項目別・段別に自動値に戻せます。Ctrl+Z/Y は取消・やり直し。調整内容は群落に保存します。\n\n'
        'Editor / Editor-Vulkan で混生の編集を開始します。MixedGrass は地上40cm、風ありです。\n'
        'Noshiba・Chigaya は単株、Turf・Cogon は1㎡の単一種、Trail は踏み跡、Plumes は白い穂です。\n'
        'Susuki は単株、Susuki-Summer と Susuki-Autumn は同じ配置の夏と秋の群落です。\n'
        'Y で夏の青葉と秋の穂を切り替えます。標準の夏秋ペアでは Ctrl+S が両季節に形と分布を保存します。\n'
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
