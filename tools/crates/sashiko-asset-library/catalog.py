"""Write the project library consumed by the native authoring tools."""

from pathlib import Path
import hashlib, json, os, re, shutil, tempfile


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def load(path):
    return json.loads(path.read_bytes())


def replace(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write((json.dumps(value, ensure_ascii=False, indent=2) + '\n').encode())
    os.replace(f.name, path)


def identity(key):
    if not re.fullmatch('[a-z][a-z0-9_-]{0,62}', key):
        raise ValueError(f'Invalid material id {key!r}')
    return key


def put(root, file):
    key = sha(file)
    dest = root / 'images' / key
    dest.parent.mkdir(exist_ok=True, parents=True)
    if not dest.exists():
        shutil.copyfile(file, dest)
    if sha(dest) != key:
        raise ValueError(f'corrupt local material image {key}')
    return key


def image(root, key):
    if not re.fullmatch('[0-9a-f]{64}', key):
        raise ValueError('invalid image reference')
    path = root / 'images' / key
    if not path.resolve().is_relative_to(root.resolve()) or sha(path) != key:
        raise ValueError('missing or damaged material image')
    return path


from contextlib import contextmanager


@contextmanager
def locked(root):
    # Rust File::lock and the native OS file lock cover the same first byte.
    root.mkdir(parents=True, exist_ok=True)
    with (root / '.library.lock').open('a+b') as f:
        f.seek(0)
        if os.name == 'nt':
            import msvcrt

            msvcrt.locking(f.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl

            fcntl.flock(f, fcntl.LOCK_EX)
        yield


def commit_record(root, record, previous):
    with locked(root):
        path = root / 'library.json'
        current = load(path)
        if current['materials'][record['id']] != previous:
            raise ValueError('素材が別の画面で変更されました。選び直してください。')
        current['materials'][record['id']] = record
        replace(path, current)


def insert(root, record):
    with locked(root):
        _insert(root, record)


def _insert(root, record):
    path = root / 'library.json'
    doc = load(path) if path.exists() else {'version': 2, 'materials': {}}
    if doc['version'] != 2:
        raise ValueError('unsupported library version')
    key = identity(record['id'])
    if key in doc['materials'] and doc['materials'][key] != record:
        raise ValueError(f'{key} already exists. Choose a new id.')
    doc['materials'][key] = record
    replace(path, doc)


def import_material(source, dest, key, new=None):
    doc = load(source / 'library.json')
    item = doc['materials'][identity(key)]
    if doc['version'] != 2 or item['id'] != key:
        raise ValueError('wrong library or key')
    if (source / 'manifest.json').exists() and load(source / 'manifest.json')['library.json'] != sha(
        source / 'library.json'
    ):
        raise ValueError('changed pack index')
    for digest in set(item['images'].values()):
        put(dest, image(source, digest))
    if new:
        item['id'] = identity(new)
        if 'surface' in item:
            item['surface']['id'] = new
    insert(dest, item)
    if 'environment' in doc and item['kind'] in ('soil', 'gravel', 'stone'):
        with locked(dest):
            installed = load(dest / 'library.json')
            if 'environment' not in installed:
                for h in doc['environment'].values():
                    put(dest, image(source, h))
                installed['environment'] = doc['environment']
                replace(dest / 'library.json', installed)


def digest(key):
    if not re.fullmatch('[0-9a-f]{64}', key):
        raise ValueError('invalid digest')
    return key


def project_view(root, dest, doc, keys, lighting):
    """Copy only selected originals and omit all previous graph inputs."""
    import copy

    view = dict(version=2, materials={})
    keep = set()
    dest.mkdir(exist_ok=True, parents=True)
    for key in keys:
        entry = copy.deepcopy(doc['materials'][identity(key)])
        if key != entry['id'] or doc['version'] != 2:
            raise ValueError('invalid project material')
        entry['images'].pop('preview.png', None)
        keep.update(entry['images'].values())
        view['materials'][key] = entry
    if lighting:
        view['environment'] = doc['environment']
        keep.update(view['environment'].values())
    for key in keep:
        put(dest, image(root, key))
    for file in (dest / 'images').glob('*'):
        if file.name not in keep and re.fullmatch('[a-f0-9]{64}', file.name):
            file.unlink()
    for name in ('palette.json', 'selection.json', 'vegetation.exe', 'library.json'):
        (dest / name).unlink(missing_ok=True)
    return view
