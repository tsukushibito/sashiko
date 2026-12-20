"""Independent mineral inputs. Derive the shared relief only after selection."""

from pathlib import Path
from tempfile import TemporaryDirectory
import shutil

from PIL import Image
import catalog


def defaults(role):
    if role == 'stone':
        return dict(width_m=6.5, normal_scale=1.0)
    return dict(width_m=0.8, normal_scale=1.0, roughness=1.0, height_scale=1.0, uptake=1.0)


def create(
    root, key, name, albedo, normal=None, roughness=None, height=None, ao=None, flip_y=False, role='soil'
):
    import numpy as np
    import terrain_material as m

    catalog.identity(key)
    if role not in ('soil', 'gravel', 'stone'):
        raise ValueError(role)
    size = 1024 if role == 'stone' else 2048

    def read(path, mode, value):
        if not path:
            return Image.new(mode, (size, size), value)
        with Image.open(path) as original:
            return original.convert(mode).resize((size, size), Image.Resampling.LANCZOS)

    with TemporaryDirectory() as tmp:
        f = Path(tmp) / 'image'
        files = {}
        rgb = read(albedo, 'RGB', 0)
        normals = read(normal, 'RGB', (128, 128, 255))
        if flip_y:
            x, y, z = normals.split()
            normals = Image.merge('RGB', (x, y.point(lambda v: 255 - v), z))
        for k, im in [(role, rgb), (role + '_n', normals)]:
            data = np.asarray(im, np.float32) / 255.0
            if k == role:
                m.write_chain(f, m.linear(data), m.srgb)
            else:
                m.write_chain(f, m.unit(data * 2 - 1), lambda p: m.unit(p) * 0.5 + 0.5)
            files[k + '.rgba'] = catalog.put(root, f)
            im.save(f, format='PNG')
            files[k + '.rgba.png'] = catalog.put(root, f)
        for k, path, value in [('roughness', roughness, 180), ('height', height, 128), ('ao', ao, 255)]:
            read(path, 'L', value).save(f, format='PNG')
            files[k] = catalog.put(root, f)
        rgb.resize((192, 192)).save(f, format='PNG')
        files['preview.png'] = catalog.put(root, f)
        catalog.insert(
            root,
            dict(
                kind=role,
                id=key,
                name=name,
                version=1,
                license='project',
                sources=[p.name for p in (albedo, normal, roughness, height, ao) if p],
                images=files,
                settings=defaults(role),
            ),
        )


def bake(root, out, records, selection):
    import numpy as np
    import terrain_material as m

    pair = []
    for role in ('soil', 'gravel', 'stone'):
        record = records[selection[role]]
        if record['kind'] != role:
            raise ValueError('expected ' + role)
        settings = record['settings']
        for key, v in settings.items():
            if not (0 <= v <= 16) or key == 'width_m' and v < 0.0625:
                raise ValueError(key)

        def source(name):
            return catalog.image(root, record['images'][name])

        ratio = defaults(role)['width_m'] / settings['width_m']

        def scan(name, mode='L'):
            with Image.open(source(name)) as img:
                data = np.asarray(img.convert(mode), np.float32) / 255.0
            if ratio == 1:
                return data
            # Periodic mirrored sampling keeps the end of the tile continuous.
            side = len(data)
            xy = np.arange(side, dtype=np.float32) / side
            # With less than one repeat, reflect about the halfway point.
            # Otherwise round only the wrap seam to an integer repeat.
            u = xy * ratio
            if ratio < 0.75:
                u = np.minimum(xy, 1.0 - xy) * ratio
            else:
                u += (round(ratio) - ratio) * xy * xy * (3.0 - 2.0 * xy)
            ix = np.rint(u * side).astype(int) % side
            return data[ix[:, None], ix]

        for suffix in ('', '_n'):
            name = role + suffix + '.rgba'
            target = out / name
            if ratio == 1 and (not suffix or settings['normal_scale'] == 1):
                if not target.is_file() or catalog.sha(target) != record['images'][name]:
                    shutil.copyfile(source(name), target)
            elif suffix:
                normal = scan(name + '.png', 'RGB') * 2 - 1
                normal[:, :, :2] *= settings['normal_scale']
                m.write_chain(target, m.unit(normal), lambda x: m.unit(x) * 0.5 + 0.5)
            else:
                m.write_chain(target, m.linear(scan(name + '.png', 'RGB')), m.srgb)
        if role != 'stone':
            pair.append((scan('height'), scan('ao'), scan('roughness') * settings['roughness']))
    settings = [records[selection[k]]['settings'] for k in ('soil', 'gravel')]
    m.combine(out, *pair, scales=[s['height_scale'] for s in settings])
    catalog.replace(out / 'response.json', [s['uptake'] for s in settings])
