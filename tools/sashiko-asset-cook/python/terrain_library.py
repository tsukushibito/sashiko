"""Project material picker used by the native terrain editor."""
import os
import sys
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk
from pathlib import Path

from PIL import Image, ImageTk
import terrain_pack as pack


def editor(out, root, protected):
    ui=tk.Tk()
    ui.title("Sashiko  /  地表素材")
    ui.resizable(False,False)
    ui.configure(padx=18,pady=16)
    selection=pack.load(root/'selection.json')
    keys=tk.StringVar()
    view=tk.Listbox(ui,width=29,height=21,listvariable=keys,exportselection=False)
    view.grid(row=0,column=0,rowspan=14,padx=8)
    preview=ttk.Label(ui)
    preview.grid(row=0,column=1,columnspan=2)
    slot=ttk.Combobox(ui,values=selection['cover'],state='readonly')
    slot.current(0)
    slot.grid(row=15,column=1,columnspan=2)
    fields={}
    options=[('name','表示名'),('width_m','繰り返し m'),('normal_scale','法線強度'),
             ('uptake','吸水'),('capillary','毛管作用'),('darkening','暗色化'),
             ('roughness_loss','粗さの低下'),('film','水膜'),('rule','分布の型 0–4'),
             ('weight','分布の強さ'),('moisture','水分'),('slope','傾斜 °'),('bank','水際'),
             ('catchment','集水'),('shade','日陰'),('soil','土壌'),('albedo','平均反射率 RGB')]
    for row,(key,label) in enumerate(options):
        ttk.Label(ui,text=label).grid(row=row,column=3,sticky='w',padx=(16,6))
        box=ttk.Entry(ui,width=24)
        box.grid(row=row,column=4,sticky='ew',pady=3)
        fields[key]=box
    def select(*_):
        if not view.curselection():
            return
        id=view.get(view.curselection()[0])
        record=pack.load(root/'library.json')['materials'][id]
        with Image.open(pack.image(root,record['images']['preview.png'])) as im:
            preview.image=ImageTk.PhotoImage(im.convert('RGB'))
            preview.config(image=preview.image)
        for k,box in fields.items():
            box.delete(0,'end')
            v=record['surface'][k]
            box.insert(0,', '.join(str(n) for n in v) if isinstance(v,list) else str(v))
    def refresh(new):
        items=[k for k,v in pack.load(root/'library.json')['materials'].items() if 'surface' in v]
        keys.set(' '.join(items))
        view.selection_clear(0,'end')
        view.selection_set(items.index(new))
        select()
    def action(name):
        try:
            key=view.get(view.curselection()[0])
            if name=='取り込み':
                source=filedialog.askopenfilename(title='標準パック・プロジェクトの library.json',filetypes=[('素材一覧','library.json')])
                if not source:return
                other=Path(source).parent
                allowed=[k for k,r in pack.load(other/'library.json')['materials'].items() if 'surface' in r]
                chosen=simpledialog.askstring(name,'素材ID   '+', '.join(allowed))
                if chosen in allowed:
                    pack.import_material(other,root,chosen)
                    refresh(chosen)
                return
            if name in ['画像から作成','複製']:
                new=simpledialog.askstring(name,'新しい素材ID（小文字の英数字）')
                if not new:return
                if name=='複製':
                    pack.import_material(root,root,key,new)
                else:
                    files=[]
                    for label in ['色','法線','粗さ','高さ','AO']:
                        p=filedialog.askopenfilename(title=label+('' if not files else '  省略はキャンセル'))
                        if not p and not files:return
                        files.append(Path(p) if p else None)
                    flip=files[1] and messagebox.askyesno('法線','DirectX 形式の緑成分を反転しますか？')
                    pack.new_surface(root,new,new,*files,flip_y=flip)
                refresh(new)
                return
            doc=pack.load(root/'library.json')
            surface=doc['materials'][key]['surface']
            for k,box in fields.items():
                value=box.get()
                surface[k]=(value if k=='name' else int(value) if k=='rule' else
                            list(map(float,value.split(','))) if isinstance(surface[k],list) else float(value))
            if not surface['name'].strip() or len(surface['name'].encode())>128:
                raise ValueError('表示名を確認してください')
            if not (0.0625<=surface['width_m']<=15.99 and 0<=surface['rule']<=4 and 0<=surface['weight']<=10):
                raise ValueError('実寸・分布の値を確認してください')
            for k in ['normal_scale','film','capillary','darkening','roughness_loss','uptake']:
                if not 0<=surface[k]<=(2 if k in ('normal_scale','film') else 1):
                    raise ValueError(k)
            for k in ['shade','bank','soil','slope','moisture','catchment']:
                lo,hi=surface[k]
                if not 0<=lo<=hi<=(90 if k=='slope' else 1):
                    raise ValueError(k)
            if len(surface['albedo'])!=3 or not all(0<=v<=1 for v in surface['albedo']):
                raise ValueError('albedo')
            active=selection['cover'].copy()
            if key in active:
                a,b=slot.current(),active.index(key)
                active[a],active[b]=active[b],active[a]
            else:
                active[slot.current()]=key
            missing=protected.difference(active)
            if missing:
                raise ValueError('塗装で使用中です。別の枠を選択してください。 '+', '.join(sorted(missing)))
            if not messagebox.askokcancel('地表素材の更新','  /  '.join(active)+'\n画像と設定を保存します。'):
                return
            pack.apply_palette(root,out,[doc['materials'][k]['surface'] for k in active])
            ui.destroy()
        except Exception as e:
            messagebox.showerror('素材を更新できません',str(e))
    for n,name in enumerate(['画像から作成','複製','取り込み','選択枠に適用']):
        button=ttk.Button(ui,text=name,command=lambda name=name:action(name))
        if n==3:button.grid(row=16,column=1,columnspan=2)
        else:button.grid(row=n+14,column=0,sticky='ew')
    ttk.Label(ui,text='置き換える地表').grid(row=14,column=1,columnspan=2)
    view.bind('<<ListboxSelect>>',select)
    refresh(selection['cover'][0])
    ui.mainloop()


if __name__=='__main__':
    folder=Path(sys.argv[1])
    root=Path(os.getenv('SASHIKO_TERRAIN_MATERIALS',folder.parent/'materials'))
    if sys.argv[2:]==['--restore']:
        import json
        pack.apply_palette(root,folder,json.load(sys.stdin.buffer))
    else:
        editor(folder,root,set(sys.argv[2:]))
