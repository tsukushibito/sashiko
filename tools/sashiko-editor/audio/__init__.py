"""Tk editor entry point for the standalone Sashiko audio studio."""
from pathlib import Path
import os
from tkinter import filedialog, messagebox

from .studio import Studio
from .client import ROOT


def show_audio(parent):
    folder = filedialog.askdirectory(parent=parent, title="Cooked audio library")
    if folder:
        exe = "audio-studio.exe" if os.name == "nt" else "audio-studio"
        target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
        try:
            Studio(parent, folder, target / "release" / exe)
        except (OSError, ValueError) as err:
            messagebox.showerror("Build sashiko-audio-studio in release mode", str(err), parent=parent)
