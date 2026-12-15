"""Lightweight local HTTP server (port 8765) for live PPO training telemetry & control."""

from __future__ import annotations

import json
import subprocess
import sys
import threading
from collections import deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PUBLIC_REPORT = ROOT / "public" / "rl_dashboard_data.json"
TRAIN_SCRIPT = ROOT / "rl" / "train_ppo.py"
EXPORT_SCRIPT = ROOT / "rl" / "export_dashboard_data.py"


class TrainManager:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.proc: subprocess.Popen | None = None
        self.running = False
        self.logs: deque[str] = deque(maxlen=60)

    def start(self, params: dict) -> tuple[bool, str]:
        with self.lock:
            if self.running:
                return False, "Training is already running."

            updates = max(15, min(500, int(params.get("updates", 120))))
            envs = max(4, min(64, int(params.get("envs", 32))))
            rollout_steps = max(16, min(128, int(params.get("rollout_steps", 64))))
            lr = float(params.get("lr", 4e-4))
            lr = max(1e-5, min(5e-3, lr))
            seed = int(params.get("seed", 42))
            eval_interval = max(5, min(30, updates // 10 if updates >= 50 else 5))

            cmd = [
                sys.executable,
                str(TRAIN_SCRIPT),
                "--envs",
                str(envs),
                "--updates",
                str(updates),
                "--rollout-steps",
                str(rollout_steps),
                "--lr",
                str(lr),
                "--eval-interval",
                str(eval_interval),
                "--seed",
                str(seed),
            ]
            self.logs.clear()
            self.logs.append(f"$ {' '.join(cmd)}")
            self.proc = subprocess.Popen(
                cmd,
                cwd=str(ROOT),
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.running = True
            t = threading.Thread(target=self._watch_proc, daemon=True)
            t.start()
            return True, f"Started training (updates={updates}, envs={envs}, lr={lr})"

    def _watch_proc(self) -> None:
        proc = self.proc
        if proc and proc.stdout:
            for line in proc.stdout:
                self.logs.append(line.rstrip())
        rc = proc.wait() if proc else -1
        self.logs.append(f"[train_ppo exited with code {rc}]")
        if rc == 0 and EXPORT_SCRIPT.exists():
            self.logs.append("Refreshing arena benchmarks and battle traces...")
            exp = subprocess.run(
                [sys.executable, str(EXPORT_SCRIPT)],
                cwd=str(ROOT),
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if exp.returncode == 0:
                self.logs.append("Arena benchmarks updated.")
            else:
                self.logs.append(f"Benchmark export failed: {exp.stderr[:300]}")
        with self.lock:
            self.running = False
            self.proc = None

    def stop(self) -> tuple[bool, str]:
        with self.lock:
            if not self.running or self.proc is None:
                return False, "No active training process."
            self.proc.terminate()
            self.logs.append("[Training stopped by user]")
            return True, "Termination signal sent."

    def status(self) -> dict:
        with self.lock:
            return {
                "running": self.running,
                "pid": self.proc.pid if self.proc else None,
                "logs": list(self.logs),
            }


MANAGER = TrainManager()


class Handler(BaseHTTPRequestHandler):
    def _send_json(self, code: int, payload: dict) -> None:
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_OPTIONS(self) -> None:
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.end_headers()

    def do_GET(self) -> None:
        if self.path.split("?")[0] == "/api/report":
            report: dict = {}
            if PUBLIC_REPORT.exists():
                try:
                    report = json.loads(PUBLIC_REPORT.read_text(encoding="utf-8"))
                except Exception:
                    report = {}
            report["server"] = MANAGER.status()
            self._send_json(200, report)
            return
        self._send_json(404, {"error": "Not found"})

    def do_POST(self) -> None:
        path = self.path.split("?")[0]
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length > 0 else b"{}"
        try:
            body = json.loads(raw.decode("utf-8"))
        except Exception:
            body = {}

        if path == "/api/train":
            ok, msg = MANAGER.start(body)
            self._send_json(200 if ok else 409, {"ok": ok, "message": msg, "server": MANAGER.status()})
            return
        if path == "/api/stop":
            ok, msg = MANAGER.stop()
            self._send_json(200 if ok else 400, {"ok": ok, "message": msg, "server": MANAGER.status()})
            return
        self._send_json(404, {"error": "Not found"})

    def log_message(self, format: str, *args: object) -> None:
        pass


def main() -> None:
    port = 8765
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"Better Roco PVP RL Dashboard Server listening on http://127.0.0.1:{port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
