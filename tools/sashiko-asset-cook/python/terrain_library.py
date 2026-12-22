"""Project material picker used by the native terrain editor."""

import os
import subprocess
import tempfile
import shutil
import hashlib
import json
import sys
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk
from pathlib import Path

from PIL import Image, ImageTk
import terrain_pack as pack
import catalog
import substrate
import vegetation


def executable(folder):
    local = folder.parent / 'vegetation.exe'
    return Path(
        os.getenv(
            'SASHIKO_VEGETATION',
            local if local.is_file() else vegetation.release_dir(pack.ROOT) / 'vegetation.exe',
        )
    ).resolve()


def prepare_plants(root, folder, ids):
    doc = pack.load(root / 'library.json')
    entries = {key: doc['materials'][pack.identity(key)] for key in sorted(set(ids))}
    for entry in entries.values():
        for role, digest in entry['images'].items():
            if role != 'preview.png':
                catalog.image(root, digest)
    dest = folder / 'plants'
    generator = executable(folder)
    signature = hashlib.sha256(
        (
            pack.sha(generator)
            + pack.sha(Path(vegetation.__file__))
            + json.dumps(entries, sort_keys=True)
        ).encode()
    ).hexdigest()
    if (dest / 'generation.json').exists():
        current = pack.load(dest / 'generation.json')
        if current['key'] == signature and all(
            (dest / k).is_file() and pack.sha(dest / k) == h for k, h in current['files'].items()
        ):
            return
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        view = Path(tmp) / 'source'
        pack.replace(view / 'library.json', catalog.project_view(root, view, doc, entries, False))
        out = Path(tmp) / 'prepared'
        vegetation.cook(view, out, generator, dest)
        if pack.load(root / 'library.json') != doc:
            raise ValueError('plant designs changed during generation')
        files = {f.name: pack.sha(f) for f in out.iterdir()}
        pack.replace(out / 'generation.json', dict(key=signature, files=files))
        old = Path(tmp) / 'old'
        if dest.exists():
            dest.rename(old)
        try:
            out.rename(dest)
        except Exception:
            if old.exists():
                old.rename(dest)
            raise


def editor(out, root, protected):
    ui = tk.Tk()
    ui.title("Sashiko  /  素材ライブラリ")
    (out / 'picked.json').unlink(missing_ok=True)
    ui.resizable(False, False)
    ui.configure(padx=18, pady=16)
    selection = pack.load(root / 'selection.json')
    query = tk.StringVar()
    ttk.Entry(ui, textvariable=query, width=30).grid(row=0, column=0)
    keys = tk.StringVar()
    view = tk.Listbox(ui, width=29, height=21, listvariable=keys, exportselection=False)
    view.grid(row=1, column=0, rowspan=13, padx=8)
    preview = ttk.Label(ui)
    preview.grid(row=0, column=1, columnspan=2)
    slot = ttk.Combobox(ui, values=selection['cover'], state='readonly')
    slot.current(0)
    slot.grid(row=15, column=1, columnspan=2)
    fields = {}
    options = [
        ('name', '表示名'),
        ('width_m', '繰り返し m'),
        ('normal_scale', '法線強度'),
        ('uptake', '吸水'),
        ('capillary', '毛管作用'),
        ('darkening', '暗色化'),
        ('roughness_loss', '粗さの低下'),
        ('film', '水膜'),
        ('rule', '分布の型 0–4'),
        ('weight', '分布の強さ'),
        ('moisture', '水分'),
        ('slope', '傾斜 °'),
        ('bank', '水際'),
        ('catchment', '集水'),
        ('shade', '日陰'),
        ('soil', '土壌'),
        ('albedo', '平均反射率 RGB'),
        ('roughness', '粗さの倍率'),
        ('height_scale', '起伏の倍率'),
    ]
    for row, (key, label) in enumerate(options):
        ttk.Label(ui, text=label).grid(row=row, column=3, sticky='w', padx=(16, 6))
        box = ttk.Entry(ui, width=24)
        box.grid(row=row, column=4, sticky='ew', pady=3)
        fields[key] = box

    def select(*_):
        if not view.curselection():
            return
        id = view.get(view.curselection()[0])
        record = pack.load(root / 'library.json')['materials'][id]
        with Image.open(pack.image(root, record['images']['preview.png'])) as im:
            preview.image = ImageTk.PhotoImage(im.convert('RGB'))
            preview.config(image=preview.image)
        kind = record['kind']
        slot.config(values=selection['cover'] if kind == 'cover' else [kind])
        if kind != 'cover' or slot.current() < 0:
            slot.current(0)
        for k, box in fields.items():
            box.config(state='normal')
            box.delete(0, 'end')
            values = record.get('surface', record.get('settings', {}))
            if k not in values or kind == 'stone' and k not in ('width_m', 'normal_scale'):
                box.config(state='disabled')
                continue
            v = values[k]
            box.insert(0, ', '.join(str(n) for n in v) if isinstance(v, list) else str(v))

    def refresh(new=None):
        records = pack.load(root / 'library.json')['materials']
        items = [
            k
            for k, v in records.items()
            if query.get().lower()
            in (k + ' ' + v['kind'] + ' ' + v.get('surface', {}).get('name', '')).lower()
        ]
        if new and new not in items:
            query.set('')
            items = list(records)
        keys.set(' '.join(items))
        view.selection_clear(0, 'end')
        if not items:
            return
        index = items.index(new) if new else 0
        view.selection_set(index)
        view.see(index)
        select()

    def action(name):
        try:
            key = view.get(view.curselection()[0]) if view.curselection() else None
            if name == '取り込み':
                source = filedialog.askopenfilename(
                    title='標準パック・プロジェクトの library.json',
                    filetypes=[('素材一覧', 'library.json')],
                )
                if not source:
                    return
                other = Path(source).parent
                allowed = list(pack.load(other / 'library.json')['materials'])
                chosen = simpledialog.askstring(name, '素材ID   ' + ', '.join(allowed))
                if chosen in allowed:
                    pack.import_material(other, root, chosen)
                    refresh(chosen)
                return
            if name in ['画像から作成', '複製']:
                new = simpledialog.askstring(name, '新しい素材ID（小文字の英数字）')
                if not new:
                    return
                if name == '複製':
                    pack.import_material(root, root, key, new)
                else:
                    files = []
                    for label in ['色', '法線', '粗さ', '高さ', 'AO']:
                        p = filedialog.askopenfilename(
                            title=label + ('' if not files else '  省略はキャンセル')
                        )
                        if not p and not files:
                            return
                        files.append(Path(p) if p else None)
                    flip = files[1] and messagebox.askyesno(
                        '法線', 'DirectX 形式の緑成分を反転しますか？'
                    )
                    role = simpledialog.askstring(
                        name, '用途   soil / gravel / stone / cover', initialvalue='cover'
                    )
                    if role == 'cover':
                        pack.new_surface(root, new, new, *files, flip_y=flip)
                    elif role in pack.BASE:
                        substrate.create(root, new, new, *files, flip_y=flip, role=role)
                    else:
                        return
                refresh(new)
                return
            doc = pack.load(root / 'library.json')
            record = doc['materials'][key]
            kind = record['kind']
            if kind in ('tree', 'herb', 'grass-reference', 'grass-stand'):
                if name == '植物を編集':
                    subprocess.Popen(
                        [
                            executable(out),
                            '--library',
                            root,
                            'edit',
                            '--preset',
                            key,
                            '--out',
                            root / 'vegetation' / key,
                        ],
                        creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0),
                    )
                    ui.destroy()
                    return
                if name == '樹皮・葉の変更':
                    if kind != 'tree':
                        raise ValueError('樹木を選択してください')
                    import copy

                    previous = copy.deepcopy(record)
                    for role in ('bark', 'twigs'):
                        path = filedialog.askopenfilename(title=role + ' PNG（変更なしはキャンセル）')
                        if not path:
                            continue
                        with Image.open(path) as image:
                            if (
                                image.format != 'PNG'
                                or image.width != image.height
                                or not 128 <= image.width <= 4096
                            ):
                                raise ValueError('128〜4096 の正方形 PNG を指定してください')
                            if role == 'twigs':
                                if (
                                    'A' not in image.getbands()
                                    or image.getchannel('A').getextrema()[0] >= 32
                                ):
                                    raise ValueError('葉は透過付きの 2×2 アトラスを指定してください')
                                with tempfile.TemporaryDirectory() as temp:
                                    tile = Path(temp) / 'preview.png'
                                    image.resize((192, 192)).save(tile)
                                    record['images']['preview.png'] = pack.put(root, tile)
                        record['images'][role] = pack.put(root, Path(path))
                        record['sources'].append(Path(path).name)
                        record['license'] = 'project'
                    record['version'] += 1
                    catalog.commit_record(root, record, previous)
                    refresh(key)
                    return
                pack.replace(out / 'picked.json', key)
                ui.destroy()
                return
            if name in ('植物を編集', '樹皮・葉の変更'):
                raise ValueError('植生を選択してください')
            if kind in pack.BASE:
                settings = record['settings'].copy()
                for k in settings:
                    if k in fields:
                        settings[k] = float(fields[k].get())
                        if not 0.0625 <= settings[k] <= 16:
                            raise ValueError(k)
                if settings != record['settings']:
                    # Parameter changes have a new ID, so history can restore both versions.
                    new = simpledialog.askstring(
                        '下地の調整', '調整版の素材ID', initialvalue=key + '-edit'
                    )
                    if not new:
                        return
                    record.update(id=pack.identity(new), settings=settings)
                    pack.insert(root, record)
                    key = new
                bases = [key if role == kind else selection[role] for role in pack.BASE]
                pack.apply_palette(
                    root, out, [doc['materials'][k]['surface'] for k in selection['cover']], bases
                )
                ui.destroy()
                return
            surface = record['surface']
            for k, box in fields.items():
                value = box.get()
                surface[k] = (
                    value
                    if k == 'name'
                    else (
                        int(value)
                        if k == 'rule'
                        else (
                            list(map(float, value.split(',')))
                            if isinstance(surface[k], list)
                            else float(value)
                        )
                    )
                )
            if not surface['name'].strip() or len(surface['name'].encode()) > 128:
                raise ValueError('表示名を確認してください')
            if not (
                0.0625 <= surface['width_m'] <= 15.99
                and 0 <= surface['rule'] <= 4
                and 0 <= surface['weight'] <= 10
            ):
                raise ValueError('実寸・分布の値を確認してください')
            for k in ['normal_scale', 'film', 'capillary', 'darkening', 'roughness_loss', 'uptake']:
                if not 0 <= surface[k] <= (2 if k in ('normal_scale', 'film') else 1):
                    raise ValueError(k)
            for k in ['shade', 'bank', 'soil', 'slope', 'moisture', 'catchment']:
                lo, hi = surface[k]
                if not 0 <= lo <= hi <= (90 if k == 'slope' else 1):
                    raise ValueError(k)
            if len(surface['albedo']) != 3 or not all(0 <= v <= 1 for v in surface['albedo']):
                raise ValueError('albedo')
            active = selection['cover'].copy()
            if key in active:
                a, b = slot.current(), active.index(key)
                active[a], active[b] = active[b], active[a]
            else:
                active[slot.current()] = key
            missing = protected.difference(active)
            if missing:
                raise ValueError(
                    '塗装で使用中です。別の枠を選択してください。 ' + ', '.join(sorted(missing))
                )
            if not messagebox.askokcancel(
                '地表素材の更新', '  /  '.join(active) + '\n画像と設定を保存します。'
            ):
                return
            pack.apply_palette(root, out, [doc['materials'][k]['surface'] for k in active])
            ui.destroy()
        except Exception as e:
            messagebox.showerror('素材を更新できません', str(e))

    for n, name in enumerate(['画像から作成', '複製', '取り込み', '選択枠に適用']):
        button = ttk.Button(ui, text=name, command=lambda name=name: action(name))
        if n == 3:
            button.grid(row=16, column=1, columnspan=2)
        else:
            button.grid(row=n + 14, column=0, sticky='ew')
    ttk.Label(ui, text='置き換える地表').grid(row=14, column=1, columnspan=2)
    for i, label in enumerate(['植物を編集', '樹皮・葉の変更']):
        ttk.Button(ui, text=label, command=lambda n=label: action(n)).grid(row=17, column=i, sticky='ew')
    query.trace_add('write', lambda *_: refresh())
    view.bind('<<ListboxSelect>>', select)
    refresh(selection['cover'][0])
    ui.mainloop()


if __name__ == '__main__':
    folder = Path(sys.argv[1])
    root = Path(os.getenv('SASHIKO_TERRAIN_MATERIALS', folder.parent / 'materials'))
    if sys.argv[2:] == ['--restore']:
        bases, palette = json.load(sys.stdin.buffer)
        pack.apply_palette(root, folder, palette, bases)
    elif sys.argv[2:3] == ['--plants']:
        prepare_plants(root, folder, sys.argv[3:])
    else:
        editor(folder, root, set(sys.argv[2:]))
