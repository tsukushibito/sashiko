"""Human review desk. The CLI and the desk use the same optimistic writes."""
from pathlib import Path
from queue import Empty, Queue
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk
from tkinter.font import Font

from . import render
from .board import Board
from .publication import finalize
from .review import Review, read

BG, PANEL, FIELD, LINE = "#121920", "#1a242e", "#243340", "#354655"
TEXT, DIM, MINT, GOLD, ROSE = "#f2f5f8", "#aabcca", "#77e2cb", "#ffbf72", "#ff9692"
STATUS = {"waiting": ("未提案", DIM), "pending": ("確認待ち", GOLD),
          "accepted": ("採用", MINT), "rejected": ("却下", DIM), "rework": ("再修正", ROSE)}
MODES = {"自動認識": "auto", "地形（遮蔽物の奥を含む）": "terrain", "画像のみ": "image"}
TOOLS = {"pin": "ピン", "path": "経路", "brush": "ペイント", "erase": "消しゴム"}
SCOPES = {"candidate": "採用＋確認待ち", "preview": "採用分のみ"}


def font(size=14, bold=False):
    return ("Yu Gothic UI", -size, "bold" if bold else "normal")


def row(parent, bg=PANEL, **opts):
    box = tk.Frame(parent, bg=bg)
    box.pack(fill="x", **opts)
    return box


def label(box, text="", color=TEXT, size=14, bold=False, **opts):
    return tk.Label(box, text=text, bg=box["bg"], fg=color, font=font(size, bold),
                    anchor="w", justify="left", **opts)


def button(box, text, action, accent=False, side="left", **opts):
    base = MINT if accent else FIELD
    ink = "#082922" if accent else TEXT
    widget = tk.Button(box, text=text, command=action, font=font(14, True), cursor="hand2",
                       bg=base, fg=ink, relief="flat", overrelief="flat", borderwidth=0,
                       activebackground="#a9f4e5" if accent else LINE, activeforeground=ink,
                       disabledforeground="#6c8190", padx=11, pady=6, highlightthickness=0)
    widget.pack(side=side, padx=(0, 5), **opts)
    widget.enabled_bg = base
    return widget


def enable(widget, active):
    widget.config(state="normal" if active else "disabled",
                  bg=widget.enabled_bg if active else FIELD,
                  cursor="hand2" if active else "arrow")


def combo(box, width, values, callback):
    widget = ttk.Combobox(box, state="readonly", width=width, values=values, font=font(14))
    widget.bind("<<ComboboxSelected>>", lambda _: callback())
    widget.bind("<MouseWheel>", lambda _: "break")
    if values:
        widget.current(0)
    widget.pack(side="left", padx=(0, 7))
    return widget


def style(root):
    root.configure(bg=BG)
    theme = ttk.Style(root)
    theme.theme_use("clam")
    theme.configure(".", font=font(), background=PANEL, foreground=TEXT, borderwidth=0)
    theme.configure("TCombobox", fieldbackground=FIELD, background=FIELD, foreground=TEXT,
                    arrowcolor=TEXT, bordercolor=LINE, padding=5, arrowsize=13)
    theme.map("TCombobox", fieldbackground=[("readonly", FIELD)], foreground=[("readonly", TEXT)],
              selectbackground=[("readonly", FIELD)], selectforeground=[("readonly", TEXT)])
    root.option_add("*TCombobox*Listbox.background", FIELD)
    root.option_add("*TCombobox*Listbox.foreground", TEXT)
    theme.configure("Treeview", background=BG, fieldbackground=BG, foreground=TEXT, rowheight=32,
                    font=font(14), borderwidth=0)
    theme.map("Treeview", background=[("selected", "#305953")], foreground=[("selected", "#ffffff")])
    theme.configure("Horizontal.TProgressbar", background=MINT, troughcolor=LINE)
    theme.configure("TScrollbar", background=LINE, troughcolor=PANEL)


class Desk:
    def __init__(self, root, project, assets, inbox, path=None, backend="d3d12"):
        self.root, self.project = root, project
        self.assets, self.inbox = assets, inbox
        self.review = self.key = self.frame = self.selected = self.replacing = None
        self.busy = self.dirty = self.stale = False
        self.response = Queue()
        self.scope = "candidate"
        self.preview_ready = False
        self.note_font = Font(root, font=font())
        self.target = None
        self.options = []
        self.mode = tk.StringVar(value="pin")
        style(root)
        root.title("Sashiko    /    ワールドレビュー")
        w, h = min(1550, root.winfo_screenwidth()-60), min(960, root.winfo_screenheight()-100)
        root.geometry(f"{max(w,1060)}x{max(h,700)}")
        root.minsize(1060, 700)
        root.protocol("WM_DELETE_WINDOW", self.close)
        root.bind("<Control-Return>", lambda _: self.save_note())
        self.build(backend)
        self.inbox.mkdir(parents=True, exist_ok=True)
        self.index()
        if path or self.paths:
            self.open(path or self.paths[0])
        else:
            self.create(project.title or project.game.name)
        self.root.after(100, self.poll)

    def build(self, backend):
        top = row(self.root, BG, padx=19, pady=(15, 12))
        label(top, "Sashiko", MINT, 23, True).pack(side="left")
        label(top, "  /  ワールドレビュー", TEXT, 18, True).pack(side="left", padx=(0, 20))
        self.inboxes = combo(top, 34, [], self.open_choice)
        button(top, "新規", self.new_review)
        button(top, "更新", self.refresh)
        self.copy_button = button(top, "指示をコピー", self.copy, True, "right")
        self.stamp = label(top, color=DIM, size=13)
        self.stamp.pack(side="right", padx=11)
        bottom = row(self.root, BG, side="bottom", padx=19, pady=9)
        self.progress = ttk.Progressbar(bottom, length=115, mode="indeterminate")
        self.status = label(bottom, "準備中…", DIM, 13)
        self.status.pack(side="left", fill="x", expand=True)
        body = tk.Frame(self.root, bg=BG)
        body.pack(fill="both", expand=True, padx=18)
        side = tk.Frame(body, width=372, bg=PANEL)
        side.pack(side="right", fill="y", padx=(12, 0))
        side.pack_propagate(False)
        left = tk.Frame(body, bg=PANEL)
        left.pack(side="left", fill="both", expand=True)
        self.sidebar(side)

        nav = row(left, padx=12, pady=12)
        self.live = button(nav, "3D で撮影", lambda: self.shoot(True), True)
        self.views = combo(nav, 15, [], self.choose_frame)
        self.reshoot = button(nav, "再撮影", lambda: self.shoot(False))
        self.backend = combo(nav, 7, ["D3D12", "Vulkan"], lambda: None)
        self.backend.current(int(backend == "vulkan"))
        self.live_compare = button(nav, "3D 比較", lambda: self.compare(True), side="right")
        hint = row(left, padx=14, pady=(0, 9))
        self.scopes = combo(hint, 13, list(SCOPES.values()), self.choose_scope)
        self.scopes.pack_configure(side="right", padx=0)
        self.scopes.config(state="disabled")
        self.camera = label(hint, color=DIM, size=13)
        self.camera.pack(side="left")
        dock = row(left, side="bottom", padx=12, pady=(9, 12))
        self.modes = {}
        for name, text in (("original", "元画像"), ("before", "変更前"), ("split", "左右比較"),
                           ("after", "変更後"), ("difference", "差分")):
            self.modes[name] = button(dock, text, lambda n=name: self.show(n))
        self.board = Board(left, self.recognize)
        toggle = tk.Checkbutton(dock, text="注釈", variable=self.board.annotations, bg=PANEL, fg=TEXT,
                                activebackground=PANEL, activeforeground=MINT, font=font(),
                                selectcolor=FIELD, command=self.board.redraw)
        toggle.pack(side="right")
        tools = row(left, side="bottom", padx=12, pady=(10, 2))
        self.tools = []
        for kind, text in TOOLS.items():
            option = tk.Radiobutton(tools, variable=self.mode, value=kind, text=text, indicatoron=False,
                                    font=font(14, True), bg=FIELD, fg=TEXT, selectcolor="#21655c",
                                    activebackground=LINE, activeforeground=TEXT, relief="flat", borderwidth=0,
                                    command=self.set_tool, padx=11, pady=5, disabledforeground="#708491")
            option.pack(side="left", padx=(0, 3))
            self.tools.append(option)
        self.brush = tk.Scale(tools, orient="horizontal", from_=3, to=96, length=115, showvalue=False,
                              bg=PANEL, highlightthickness=0, troughcolor=BG, activebackground=MINT,
                              command=lambda n: setattr(self.board, "radius", int(n)))
        self.brush.set(18)
        self.brush.pack(side="left", padx=6)
        self.clear_button = button(tools, "クリア", self.board.clear, side="right")
        self.undo_button = button(tools, "戻す", self.board.undo, side="right")
        self.board.pack(fill="both", expand=True)

    def sidebar(self, side):
        header = row(side, padx=13, pady=(12, 8))
        label(header, "指示ボックス", TEXT, 17, True).pack(side="left")
        self.new_button = button(header, "＋ 指示", self.new_note, side="right")
        self.edit_button = button(header, "修正", self.edit_note, side="right")
        footer = row(side, side="bottom", padx=14, pady=(8, 12))
        self.summary = label(footer, color=DIM, size=13, wraplength=335)
        self.summary.pack(fill="x", pady=(0, 7))
        final = row(footer)
        self.preview_button = button(final, "採用分をプレビュー", self.preview, fill="x", expand=True)
        self.final_button = button(final, "一括確定", self.confirm, True, fill="x", expand=True)
        listing = tk.Frame(side, bg=BG)
        self.tree = ttk.Treeview(listing, columns=("id", "decision", "note"), show="", selectmode="extended",
                                 height=4)
        for name, width in (("id", 50), ("decision", 70), ("note", 195)):
            self.tree.column(name, width=width, minwidth=45)
        for name, (_, color) in STATUS.items():
            self.tree.tag_configure(name, foreground=color)
        scroll = ttk.Scrollbar(listing, orient="vertical", command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side="right", fill="y")
        self.tree.pack(fill="both", expand=True)
        for event in ("<ButtonPress-1>", "<KeyPress>"):
            self.tree.bind(event, lambda _: "break" if self.busy else None)
        self.tree.bind("<<TreeviewSelect>>", self.pick)
        # Reserve the decision controls before giving the inbox excess space.
        self.details = row(side, side="bottom", padx=14, pady=(9, 0))
        listing.pack(fill="both", expand=True, padx=14)
        self.heading = label(self.details, "指示を作成", TEXT, 15, True)
        self.heading.pack(fill="x")
        self.mode_row = row(self.details, pady=(7, 2))
        self.target_box = combo(self.mode_row, 25, list(MODES), self.recognize)
        self.target_info = label(self.details, color=MINT, size=13, wraplength=338)
        self.target_info.pack(fill="x", pady=(4, 7))
        self.text = tk.Text(self.details, height=4, bg=BG, fg=TEXT, insertbackground=MINT, wrap="char",
                            font=font(15), padx=9, pady=8, relief="flat", undo=True, width=35,
                            highlightthickness=1, highlightbackground=LINE, highlightcolor=MINT)
        self.text.pack(fill="x")
        self.text.bind("<<Modified>>", self.edited)
        self.save_row = row(self.details, pady=5)
        self.save = button(self.save_row, "指示を保存   Ctrl + Enter", self.save_note,
                           True, fill="x", expand=True)
        self.description = row(self.details, pady=(8, 5))
        self.proposal = tk.Text(self.description, height=3, bg=PANEL, fg=GOLD, wrap="char",
                                font=font(14), relief="flat", state="disabled", width=32)
        bar = ttk.Scrollbar(self.description, orient="vertical", command=self.proposal.yview)
        self.proposal.config(yscrollcommand=bar.set)
        bar.pack(side="right", fill="y")
        self.proposal.pack(side="left", fill="x", expand=True)
        self.choices = row(self.details, pady=(3, 4))
        self.actions = {}
        for name, title in (("accepted", "採用"), ("rejected", "却下"),
                            ("rework", "再修正"), ("pending", "保留")):
            self.actions[name] = button(self.choices, title, lambda n=name: self.decide(n),
                                        name == "accepted", fill="x", expand=True)

    def describe(self, text, decisions=False):
        self.proposal.config(state="normal")
        self.proposal.delete("1.0", "end")
        self.proposal.insert("1.0", text)
        self.proposal.config(state="disabled")
        for action in self.actions.values():
            enable(action, decisions)
        if decisions:
            self.choices.pack(fill="x", pady=(3, 4))
        else:
            self.choices.pack_forget()

    def message(self, text, color=DIM):
        self.status.config(text=text, fg=color)

    def async_task(self, text, action, finish):
        if self.busy:
            return
        self.busy = True
        self.message(text, GOLD)
        self.progress.pack(side="right")
        self.progress.start(12)
        self.was_editing = self.board.editing
        self.board.editing = False
        self.inboxes.config(state="disabled")
        self.views.config(state="disabled")
        self.scopes.config(state="disabled")
        enable(self.final_button, False)
        self.target_box.config(state="disabled")
        self.text.config(state="disabled")

        def work():
            try:
                self.response.put((finish, action(), None))
            except Exception as error:
                self.response.put((finish, None, error))

        threading.Thread(target=work, name="world review").start()

    def poll(self):
        try:
            if self.busy:
                callback, result, error = self.response.get_nowait()
                self.progress.stop()
                self.progress.pack_forget()
                self.busy = False
                self.inboxes.config(state="readonly")
                self.views.config(state="readonly")
                self.board.editing = self.was_editing
                self.text.config(state="normal" if self.was_editing else "disabled")
                self.target_box.config(state="readonly" if self.was_editing else "disabled")
                self.scope_controls()
                if error:
                    self.error(error)
                else:
                    self.message("準備完了")
                    callback(result)
            elif self.review and self.review.path.stat().st_mtime_ns != self.modified:
                if self.dirty:
                    self.stale = True
                    self.message("ほかのセッションで更新されました。入力内容を控えてから「更新」を選んでください。", GOLD)
                else:
                    self.open(self.review.path, self.selected)
        except Empty:
            pass
        except Exception as error:
            self.error(error)
        finally:
            self.root.after(160 if self.busy else 850, self.poll)

    def error(self, error):
        self.message("操作を完了できませんでした。入力内容とレビューの版を確認してください。", ROSE)
        messagebox.showerror("ワールドレビュー", str(error), parent=self.root)

    def discard(self):
        return not self.busy and (not self.dirty or messagebox.askyesno(
            "未保存の指示", "現在の入力とペイントを破棄しますか？", parent=self.root))

    def close(self):
        if self.busy:
            self.message("処理中です。3D ビューアーは Enter で撮影して戻り、Esc で閉じます。", GOLD)
        elif self.discard():
            self.root.destroy()

    def index(self):
        self.paths = []
        titles = []
        for path in sorted(self.inbox.glob("*/review.json"), reverse=True):
            try:
                info = read(path)
                if (info["project"] != self.project.game.name or Path(info["assets"]) != self.assets
                        or Path(info["worktree"]) != self.project.root or Path(info["source"]) != self.project.source):
                    continue
                self.paths.append(path)
                titles.append(f"{'✓ ' if info['published'] else ''}{info['title']}   ·   {info['id'][:15]}")
            except (OSError, KeyError, ValueError):
                continue
        self.inboxes.config(values=titles)

    def open_choice(self):
        if self.discard():
            self.open(self.paths[self.inboxes.current()])
        elif self.review and self.review.path in self.paths:
            self.inboxes.current(self.paths.index(self.review.path))

    def refresh(self):
        if self.review and self.discard():
            self.open(self.review.path, self.selected)

    def new_review(self):
        if self.discard():
            title = simpledialog.askstring("新規レビュー", "レビュー名", parent=self.root)
            if title and title.strip():
                self.create(title)

    def create(self, title):
        self.async_task("制作原本と起動時のワールドを照合しています…",
                        lambda: Review.create(self.project, self.inbox, self.assets, title).path,
                        lambda path: self.open(path, first=True))

    def open(self, path, selected=None, frame=None, first=False):
        modified = path.stat().st_mtime_ns
        r = Review(self.project, path)
        data = r.data
        if (Path(data["worktree"]) != self.project.root or Path(data["source"]) != self.project.source
                or r.assets != self.assets):
            raise ValueError("このレビューを作成した Worktree と素材フォルダーを開いてください。")
        self.modified = modified
        self.review = r
        self.index()
        if path in self.paths:
            self.inboxes.current(self.paths.index(path))
        self.stale = self.dirty = False
        self.stamp.config(text=f"r{data['revision']}   ·   {data['base'][:8]}")
        self.scope = "preview" if data["preview"] else "candidate"
        self.scopes.set(SCOPES[self.scope])
        self.preview_ready = False
        self.views.config(values=[f"{k}   {'地形' if v['viewpoint']['terrain_only'] else '景観'}"
                                  for k, v in data["frames"].items()])
        self.tree.delete(*self.tree.get_children())
        totals = {key: 0 for key in STATUS}
        for key, item in data["instructions"].items():
            state = item["decision"]
            totals[state] += 1
            first_line = item["text"].splitlines()[0]
            if self.note_font.measure(first_line) > 190:
                first_line = first_line[:40]
                while first_line and self.note_font.measure(first_line + "…") > 190:
                    first_line = first_line[:-1]
                first_line += "…"
            self.tree.insert("", "end", iid=key, values=(key, STATUS[state][0], first_line),
                             tags=(state,))
        done = bool(data["published"])
        summary = f"採用 {totals['accepted']}    却下 {totals['rejected']}    再修正 {totals['rework']}"
        if done:
            summary = "確定済み   次回起動で反映  " + data["published"]["revision"][:8]
        elif data["preview"]:
            summary += f"   /   採用分 {data['preview']['revision'][:8]}"
        self.summary.config(text=summary)
        enable(self.copy_button, data["instructions"] and not done)
        enable(self.preview_button, totals["accepted"] and not done)
        enable(self.live, not done)
        enable(self.reshoot, not done)
        enable(self.new_button, data["frames"] and not done)
        enable(self.final_button, False)
        if data["preview"] and not done:
            # A CLI text preview may exist even after a failed GUI capture.
            # The desk enables confirmation only once all reviewed views exist.
            self.preview_ready = self.project.transaction.exists() or all(
                render.comparison(r, k, "preview") for k in r.comparison_frames("preview"))
        self.scope_controls()
        if not data["frames"]:
            self.key = self.frame = self.selected = self.replacing = self.target = None
            self.camera.config(text="視点を選ぶには「3D で撮影」を開きます。")
            self.heading.config(text="最初の撮影を待っています")
            self.target_info.config(text="")
            self.describe("")
            self.text.config(state="normal")
            self.text.delete("1.0", "end")
            self.text.edit_modified(False)
            self.target_box.set("")
            self.set_editing(False)
            for action in [self.edit_button, self.live_compare, *self.actions.values()]:
                enable(action, False)
            self.board.load(None, [], False)
            self.show("original")
            self.views.set("")
            self.message("最初の視点を撮影してください。")
            if first:
                self.shoot(False)
            return
        key = selected if selected in data["instructions"] else None
        if not frame and not key and data["instructions"]:
            key = next(iter(data["instructions"]))
        if key:
            self.tree.selection_set(key)
            self.tree.see(key)
        self.display(key, frame or next(reversed(data["frames"])))

    def set_editing(self, active):
        self.text.config(state="normal" if active else "disabled")
        for widget in [*self.tools, self.brush]:
            widget.config(state="normal" if active else "disabled")
        for widget in (self.save, self.clear_button, self.undo_button):
            enable(widget, active)
        if active:
            self.save_row.pack(before=self.description, fill="x", pady=5)
        else:
            self.save_row.pack_forget()
        self.target_box.config(state="readonly" if active else "disabled")

    def scope_controls(self):
        data = self.review.data if self.review else {}
        enabled = data.get("preview") and not data["published"] and not self.busy
        self.scopes.config(state="readonly" if enabled else "disabled")
        enable(self.final_button, enabled and self.preview_ready and self.scope == "preview"
               and not self.board.editing and not self.dirty)

    def choose_scope(self):
        if self.frame and self.review.data["preview"] and self.discard():
            self.scope = list(SCOPES)[self.scopes.current()]
            self.display(self.selected, self.key, compare_view=self.selected is None)
        else:
            self.scopes.set(SCOPES[self.scope])

    def display(self, key, frame, editing=False, compare_view=False):
        r = self.review
        data = r.data
        item = data["instructions"].get(key)
        if item:
            frame = item["frame"]
        self.replacing = key if editing else None
        self.selected = None if editing else key
        self.frame = photo = r.frame(frame)
        self.key = frame
        self.views.current(list(data["frames"]).index(frame))
        view = photo.view
        self.camera.config(text=(f"{frame}   ·   {photo.info['backend'].upper()}   ·   "
                                 f"{photo.size[0]} × {photo.size[1]}   ·   "
                                 f"視点  {', '.join(f'{n:.1f}' for n in view['eye'])} m   ·   "
                                 f"画角 {view['fov_y']:.0f}°"))
        can_edit = self.selected is None and not data["published"] and not compare_view
        enable(self.edit_button, self.selected and not data["published"])
        self.board.load(photo, item["strokes"] if item else [], can_edit)
        self.heading.config(text=(f"{key}   指示を修正" if editing else
                                  f"{key}   {STATUS[item['decision']][0]}" if item else
                                  "保存視点を比較" if compare_view else "新しい指示"))
        self.text.config(state="normal")
        self.text.delete("1.0", "end")
        self.text.insert("1.0", item["text"] if item else "")
        self.text.edit_reset()
        self.text.edit_modified(False)
        self.set_editing(can_edit)
        self.options = [(name, mode, None) for name, mode in MODES.items()]
        self.options += [(p["id"]+"  ·  "+p["kind"], "manual", p["id"]) for i, p in enumerate(photo.items)
                         if (photo.labels == i+3).any()]
        self.target_box.config(values=[v[0] for v in self.options])
        target = item["target"] if item else {}
        choice = next((i for i, (_, m, ident) in enumerate(self.options)
                       if m == target.get("mode") and (not ident or ident == target["placement"]["id"])), 0)
        self.target_box.current(choice)
        self.recognize(mark_dirty=False)
        self.dirty = False
        proposal = item["proposal"] if item else None
        feedback = item["feedback"] if item else ""
        text = "画像に描き、対象を確認してから指示を保存します。" if can_edit else ""
        if proposal and not can_edit:
            text = proposal["summary"]
            if proposal["requires"]:
                text += "\n関連  " + ", ".join(proposal["requires"]) + "  " + proposal["reason"]
            if feedback:
                text += "\n再修正  " + feedback
        elif item and not editing:
            text = "「指示をコピー」で Codex に渡せます。"
        elif compare_view and not data["published"]:
            text = "この視点に指示を追加するには「＋ 指示」を選びます。"
        decision = bool(proposal and not can_edit and not data["published"] and item["decision"] != "rework")
        self.describe(text, decision)
        active = not can_edit and data[self.scope] is not None
        enable(self.live_compare, active)
        self.scope_controls()
        self.show("original")
        self.message("右ドラッグで見回す   /   WASD 移動   QE 高さ   T 地形   Tab 変更前後   Enter 撮影して戻る")
        if active:
            self.compare(False)

    def pick(self, _):
        if self.busy or not self.review:
            return
        keys = self.tree.selection()
        if keys and self.selected not in keys:
            if self.discard():
                self.display(keys[0], self.key)
            else:
                self.tree.selection_remove(*keys)

    def choose_frame(self):
        if self.frame and self.discard():
            key = list(self.review.data["frames"])[self.views.current()]
            self.tree.selection_remove(*self.tree.selection())
            self.display(None, key, compare_view=bool(self.review.data[self.scope]))
        elif self.frame:
            self.views.current(list(self.review.data["frames"]).index(self.key))

    def new_note(self):
        if self.frame and not self.review.data["published"] and self.discard():
            self.tree.selection_remove(*self.tree.selection())
            self.display(None, self.key)
            self.text.focus_set()

    def edit_note(self):
        if self.selected and not self.review.data["published"] and self.discard():
            self.tree.selection_remove(*self.tree.selection())
            self.display(self.selected, self.key, editing=True)

    def edited(self, _):
        if self.text.edit_modified():
            self.dirty = True
            self.text.edit_modified(False)

    def set_tool(self):
        self.board.tool = self.mode.get()

    def recognize(self, mark_dirty=True):
        if not self.frame:
            return
        self.target = self.board.overlay = None
        if mark_dirty:
            self.dirty = True
        text = "画像上で対象を指定してください。"
        color = MINT
        if self.board.strokes:
            _, mode, placement = self.options[self.target_box.current()]
            try:
                result, self.board.overlay = self.frame.select(self.board.strokes, mode, placement)
                self.target = result
                if result["kind"] == "manual":
                    p = result["placement"]
                    text = f"手置き   {p['id']}   /   {p['kind']}   ({p['x']}, {p['z']})"
                elif result["kind"] == "terrain":
                    x, _, z = result["center"]
                    text = f"地形   X {x:.1f}   Z {z:.1f} m   /   {result['pixels']:,} 画素"
                else:
                    text = "画像のみ" + {"sky": "   空", "read_only_or_distant": "   遠景または自動生成物"}.get(
                        result.get("reason"), "")
                if result["uncertain"]:
                    text = "要確認   " + text
                    color = GOLD
            except ValueError:
                text, color = "対象がありません。範囲を直すか画像のみを選択します。", ROSE
        self.target_info.config(text=text, fg=color)
        self.board.redraw()

    def save_note(self):
        if not self.frame or not self.board.editing or self.busy:
            return
        if self.stale or not self.target or not self.text.get("1.0", "end").strip():
            self.message("未保存です。レビューの版、対象と指示文を確認してください。", GOLD)
            return
        r = self.review
        if self.replacing and r.data["instructions"][self.replacing]["proposal"]:
            if not messagebox.askyesno("指示の修正", "この指示の提案と判断を取り消して修正しますか？", parent=self.root):
                return
        try:
            _, mode, placement = self.options[self.target_box.current()]
            key = r.annotate(r.data["revision"], self.key, self.text.get("1.0", "end"),
                             self.board.strokes, mode, placement, self.replacing)
            self.open(r.path, key)
        except Exception as err:
            self.error(err)

    def copy(self):
        if self.review and self.review.data["instructions"] and not self.dirty:
            self.root.clipboard_clear()
            self.root.clipboard_append(self.review.prompt())
            self.message("コピーしました。Codex のセッションに貼り付けると、この指示ボックスを参照できます。", MINT)
        else:
            self.message("最初に指示を保存してください。", GOLD)

    def shoot(self, live):
        if not self.review or self.review.data["published"] or not self.discard():
            return
        r, backend = self.review, self.backend.get().lower()
        pose = self.frame.view if self.frame else None
        target = r.path
        self.async_task("3D ビューアーで撮影中   Enter で保存して戻る   Esc で閉じる" if live
                        else "保存視点から撮影中…  区画の詳細表示が完了するまで待ちます。",
                        lambda: render.capture(r, r.data["revision"], backend, pose, live),
                        lambda key: self.open(target, frame=key) if key else self.message("撮影を終了しました。"))

    def show(self, mode):
        self.board.show(mode)
        for name, widget in self.modes.items():
            widget.config(bg="#21655c" if mode == name else FIELD,
                          state="normal" if self.board.pair or name == "original" else "disabled")

    def compare(self, live):
        if self.busy or not self.frame or not self.review.data[self.scope]:
            return
        r, key, scope = self.review, self.key, self.scope
        revision = r.data["revision"]

        def finish(folder):
            if r.load()["revision"] != revision:
                self.open(r.path, self.selected)
                return
            if folder:
                self.board.images(folder)
                self.show("split")
            label_text = "採用した変更だけ" if scope == "preview" else "採用分と確認待ちの案"
            self.message(f"{label_text}   ·   {r.data[scope]['revision'][:8]}   /   境界をドラッグして比較", MINT)

        if not live:
            folder = render.comparison(r, key, scope)
            if folder:
                finish(folder)
                return
        self.async_task("3D 比較   Tab で変更前後を切り替え   Esc で戻る" if live else
                        "同じ視点・時刻・画角で変更前後を撮影しています…",
                        lambda: render.compare(r, revision, key, scope, live), finish)

    def decide(self, outcome):
        if not self.selected or self.busy:
            return
        feedback = ""
        if outcome == "rework":
            feedback = simpledialog.askstring("再修正", "Codex への修正指示", parent=self.root)
            if not feedback:
                return
        keys = self.tree.selection() or [self.selected]
        actions = {key: {"decision": outcome, "feedback": feedback} for key in keys}
        r = self.review
        revision = r.data["revision"]
        self.async_task("選んだ操作を基準版から再構成しています…",
                        lambda: r.decide(revision, actions), lambda _: self.open(r.path, self.selected))

    def preview(self):
        if self.busy or not self.discard():
            return
        r = self.review
        revision = r.data["revision"]

        def prepare():
            r.preview(revision)
            keys = r.data["preview"]["instructions"]
            binary = None
            for frame in r.comparison_frames("preview"):
                if not render.comparison(r, frame, "preview"):
                    binary = binary or render.executable(self.project)
                render.compare(r, revision+1, frame, "preview", binary=binary)
            return keys[0]

        self.async_task("採用した組み合わせだけを検証し、対象の視点を撮影しています…",
                        prepare, lambda key: self.open(r.path, key))

    def confirm(self):
        if self.busy or not self.review or self.dirty or self.scope != "preview" or not self.preview_ready:
            return
        r = self.review
        preview = r.data["preview"]
        if not preview:
            return
        keys = preview["instructions"]
        lines = [f"{key}   {r.data['instructions'][key]['proposal']['summary']}" for key in keys]
        text = (f"{r.data['title']}   /   {preview['revision'][:12]}\n\n" + "\n".join(lines)
                + "\n\n" + "\n".join(preview["changed"])
                + "\n\nこの内容を制作原本に一括保存します。ゲームには次回起動時に反映されます。\n確定しますか？")
        if messagebox.askyesno("採用した変更の一括確定", text, parent=self.root, default="no"):
            revision = r.data["revision"]
            self.async_task("制作原本を保存し、起動用の版を切り替えています…",
                            lambda: finalize(r, revision, preview["token"]),
                            lambda _: self.open(r.path, self.selected))


def launch(project, args):
    root = tk.Tk()
    root.withdraw()
    path = args.review.resolve() if args.review else None
    assets = Path(read(path)["assets"]) if path else args.assets
    if not assets:
        chosen = filedialog.askdirectory(parent=root, title="準備済みの game フォルダーを選択")
        if not chosen:
            root.destroy()
            return
        assets = Path(chosen)
    assets = assets.resolve()
    inbox = (args.inbox or (path.parent.parent if path else assets.parent / "reviews")).resolve()
    root.deiconify()
    Desk(root, project, assets, inbox, path)
    root.mainloop()
