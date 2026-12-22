"""Create the woodland or grassland example in an empty project folder."""

import argparse
import json
from pathlib import Path
import random
import shutil


def prepare(out, meadow=False, susuki=None):
    meadow = meadow or susuki is not None
    source = Path(__file__).parent
    if any(
        (out / item).exists() for item in ['terrain.json', 'sashiko-assets.toml', '.sashiko/terrain']
    ):
        raise FileExistsError("choose a new grove project to preserve previous work")
    library = json.loads((out / 'assets/library.json').read_bytes())['materials']
    doc = json.loads((source / 'terrain.json').read_bytes())
    rng = random.Random(4281)
    plants = []

    def place(key, x, z, scale):
        plants.append(
            dict(
                id=len(plants) + 1,
                asset=key,
                xz=[x, z],
                yaw=rng.uniform(0, 6.28),
                scale=scale,
                trunk=library[key]['trunk'],
            )
        )

    if meadow:
        primary = f'susuki-{susuki}' if susuki else 'mixed-grass'
        variants = ['susuki-summer', 'susuki-autumn'] if susuki else [primary]
        for key in [*variants, 'turf', 'cogon']:
            if library.get(key, {}).get('kind') != 'grass-stand':
                raise ValueError(f'Install temperate-grass to use {key}')
    else:
        for i in range(28):
            x = rng.choice([-1, 1]) * rng.uniform(2.7, 11) - 5
            if x > -2.5 and x < 3:
                x -= 12
            place(('keyaki', 'sugi', 'akamatsu')[i % 3], x, rng.uniform(-25, 3), rng.uniform(0.48, 0.84))
        for _ in range(66):
            x, z = rng.uniform(-12, -5.6), rng.uniform(-17, 4)
            for j in range(13):
                key = rng.choices(
                    ['grass', 'fern', 'sasa', 'blue-flower', 'yellow-flower'], [65, 11, 9, 8, 7]
                )[0]
                place(key, x + rng.uniform(-0.78, 0.78), z + rng.uniform(-0.8, 0.8), rng.uniform(0.71, 1.38))
    doc['scene'] = dict(
        start=[-4.7, 2.5],
        plants=plants,
        rocks=[
            dict(xz=[-2.1, -3.2], yaw=1.3, size=[0.88, 0.75, 1.25]),
            dict(xz=[-2.4, -2.6], yaw=0.26, size=[0.44, 0.38, 0.47]),
        ],
        cameras=[
            dict(eye=[-3.9, 2.3, 4.6], target=[-7, 0.9, -4.4]),
            dict(eye=[-6, 38, 13], target=[-5, 0, -4]),
            dict(eye=[-5.7, 1.45, 2.5], target=[-7.5, 0.46, -1.4]),
        ],
        probes=dict(min=[-19, -5, -21], max=[11, 7, 9], counts=[10, 4, 10], updates=80),
    )
    if meadow:
        # A standalone field also exercises the no-tree and no-rock import paths.
        doc['scene'].update(
            plants=[], rocks=[],
            meadow=dict(stands=[primary, 'turf', 'cogon'], seed=42),
        )
        if susuki:
            doc['scene']['meadow']['patch_size_m'] = 6.5
    with (out / 'terrain.json').open('x', encoding='utf8') as file:
        json.dump(doc, file, ensure_ascii=False, indent=2)
    shutil.copyfile(source / 'sashiko-assets.toml', out / 'sashiko-assets.toml')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path)
    parser.add_argument('--meadow', action='store_true')
    parser.add_argument('--susuki', choices=['summer', 'autumn'],
                        help='Create a grassland with the seasonal silvergrass pair')
    args = parser.parse_args()
    prepare(args.out, args.meadow, args.susuki)
