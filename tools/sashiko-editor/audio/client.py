"""Own the audio-studio process and its line-oriented JSON connection."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[3]


class Client:
    def __init__(self, executable):
        self.proc = subprocess.Popen([str(executable)], text=True, encoding="utf-8",
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE)

    def call(self, op, **params):
        request = json.dumps(dict(op=op, **params), allow_nan=False)
        self.proc.stdin.write(request + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            raise OSError("audio-studio closed the connection")
        response = json.loads(line)
        if "error" in response:
            raise ValueError(response["error"])
        return response["result"]

    def close(self):
        try:
            self.proc.stdin.close()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.terminate()
                self.proc.wait()
        finally:
            self.proc.stdout.close()
