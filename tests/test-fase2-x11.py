#!/usr/bin/env python3
"""
Suite automatizada X11 para Fase 2 (`reliquia-ui`).

Verifica bajo Xvfb (local Unix con MIT-SHM; fallback a TCP si el host bloquea /tmp/.X11-unix):
  1. Arranque y memoria de `reliquia ui-demo --bench --exit-after-first-frame` en 640x480 y 1920x1080.
  2. 0 % de CPU y 0 despertares en reposo (sin entrada durante 2,5 s, midiendo /proc/<pid>/stat y status).
  3. Interacción real automatizada con `xdotool` (+ `xclip` y `setxkbmap es` si están disponibles):
     - Clic en control segmentado (cambio de tema) y pestañas.
     - Foco con Tab.
     - Rueda del mouse (ScrollView).
     - Arrastre del deslizador (Slider).
     - Escritura con teclas muertas (`dead_acute` + `e` -> `é`) y `ñ`.
     - Doble clic (selección de palabra), portapapeles X11 (`CLIPBOARD`/`PRIMARY`),
       pegado desde un cliente X11 externo (`xclip`) y deshacer (`Ctrl+Z`).
"""

from __future__ import annotations

import argparse
import json
import os
import queue
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any


BENCH_RE = re.compile(
    r"primer cuadro en (?P<ms>[0-9.]+) ms · (?P<w>\d+)×(?P<h>\d+) px · escala (?P<scale>[0-9.]+) · "
    r"(?P<transport>MIT-SHM|PutImage) · RSS (?P<rss>\d+) kB · PSS (?P<pss>\d+) kB "
    r"\(anónima (?P<anon>\d+) kB, SHM (?P<shm>\d+) kB\)"
)


def start_xvfb(display_num: int = 96) -> tuple[subprocess.Popen[str], str, bool]:
    """Arranca Xvfb 1920x1080x24. Devuelve (proceso, DISPLAY, usa_unix_socket)."""
    # Intentar primero socket Unix local (habilita MIT-SHM real).
    for use_unix in (True, False):
        disp = f":{display_num}" if use_unix else f"127.0.0.1:{display_num}"
        cmd = [
            "Xvfb",
            f":{display_num}",
            "-screen",
            "0",
            "1920x1080x24",
            "-ac",
            "-noreset",
        ]
        if use_unix:
            cmd.extend(["-nolisten", "tcp"])
        else:
            cmd.extend(["-nolisten", "unix", "-listen", "tcp"])

        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        sock_path = Path(f"/tmp/.X11-unix/X{display_num}")
        ready = False
        for _ in range(40):
            if proc.poll() is not None:
                break
            if use_unix:
                if sock_path.exists():
                    ready = True
                    break
            else:
                time.sleep(0.05)
                ready = True
                break
            time.sleep(0.05)
        if ready and proc.poll() is None:
            if not use_unix:
                time.sleep(0.35)
            return proc, disp, use_unix
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=3)
    raise RuntimeError("No se pudo arrancar Xvfb ni en socket Unix ni en TCP")


def parse_bench_line(text: str) -> dict[str, Any] | None:
    for line in text.splitlines():
        m = BENCH_RE.search(line)
        if m:
            return {
                "first_frame_ms": float(m.group("ms")),
                "width": int(m.group("w")),
                "height": int(m.group("h")),
                "scale": float(m.group("scale")),
                "transport": m.group("transport"),
                "rss_kb": int(m.group("rss")),
                "pss_kb": int(m.group("pss")),
                "private_anon_kb": int(m.group("anon")),
                "shmem_kb": int(m.group("shm")),
            }
    return None


def run_bench(binary: str, env: dict[str, str], size: str, runs: int = 5) -> dict[str, Any]:
    # Una corrida previa para calentar caché de páginas del binario y fuentes en el kernel.
    subprocess.run(
        [binary, "ui-demo", "--size", size, "--bench", "--exit-after-first-frame"],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        timeout=20,
    )
    samples: list[dict[str, Any]] = []
    for _ in range(runs):
        p = subprocess.run(
            [binary, "ui-demo", "--size", size, "--bench", "--exit-after-first-frame"],
            env=env,
            capture_output=True,
            text=True,
            timeout=20,
        )
        if p.returncode != 0:
            raise RuntimeError(f"ui-demo falló ({size}, rc={p.returncode}): {p.stderr.strip()}")
        parsed = parse_bench_line(p.stdout)
        if not parsed:
            raise RuntimeError(f"No se encontró línea --bench para {size}: {p.stdout!r}")
        samples.append(parsed)
    # Corrida de diagnóstico separada (con RELIQUIA_TRACE=1) para no contaminar tiempos.
    trace_proc = subprocess.run(
        [binary, "ui-demo", "--size", size, "--bench", "--exit-after-first-frame"],
        env={**env, "RELIQUIA_TRACE": "1"},
        capture_output=True,
        text=True,
        timeout=20,
    )
    ordered = sorted(samples, key=lambda s: s["first_frame_ms"])
    med = ordered[len(ordered) // 2]
    return {
        **med,
        "min_ms": ordered[0]["first_frame_ms"],
        "max_ms": ordered[-1]["first_frame_ms"],
        "runs_ms": [s["first_frame_ms"] for s in samples],
        "trace": trace_proc.stderr.strip().splitlines(),
    }


def read_proc_cpu_and_ctx(pid: int) -> tuple[int, int, int]:
    """Devuelve (utime+stime ticks, voluntary_ctxt_switches, nonvoluntary_ctxt_switches)."""
    stat_text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    # El nombre del proceso va entre paréntesis y puede contener espacios.
    after_comm = stat_text[stat_text.rfind(")") + 2 :].split()
    utime = int(after_comm[11])
    stime = int(after_comm[12])
    vol = 0
    nonvol = 0
    for line in Path(f"/proc/{pid}/status").read_text(encoding="utf-8").splitlines():
        if line.startswith("voluntary_ctxt_switches:"):
            vol = int(line.split(":", 1)[1].strip())
        elif line.startswith("nonvoluntary_ctxt_switches:"):
            nonvol = int(line.split(":", 1)[1].strip())
    return utime + stime, vol, nonvol


class LineReader:
    """Lee stdout de un subproceso en un hilo dedicado para evitar bloqueos por buffering."""

    def __init__(self, stream) -> None:
        self._q: queue.Queue[str | None] = queue.Queue()
        self.lines: list[str] = []
        self._t = threading.Thread(target=self._pump, args=(stream,), daemon=True)
        self._t.start()

    def _pump(self, stream) -> None:
        try:
            for raw in stream:
                self._q.put(raw.rstrip("\r\n"))
        finally:
            self._q.put(None)

    def drain(self, wait_s: float = 0.0) -> list[str]:
        out: list[str] = []
        end = time.monotonic() + wait_s
        while True:
            rem = end - time.monotonic()
            try:
                item = self._q.get(timeout=max(0.0, rem)) if rem > 0 else self._q.get_nowait()
            except queue.Empty:
                break
            if item is None:
                break
            self.lines.append(item)
            out.append(item)
        return out

    def wait_for(self, predicate, start_index: int = 0, timeout_s: float = 3.0) -> str | None:
        for line in self.lines[start_index:]:
            if predicate(line):
                return line
        end = time.monotonic() + timeout_s
        while True:
            rem = end - time.monotonic()
            if rem <= 0:
                return None
            try:
                item = self._q.get(timeout=min(rem, 0.1))
            except queue.Empty:
                continue
            if item is None:
                return None
            self.lines.append(item)
            if predicate(item):
                return item


def run_idle_cpu_test(binary: str, env: dict[str, str], duration_s: float = 2.5) -> dict[str, Any]:
    proc = subprocess.Popen(
        [binary, "ui-demo", "--size", "800x600", "--bench"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    try:
        assert proc.stdout is not None
        reader = LineReader(proc.stdout)
        if reader.wait_for(lambda s: "primer cuadro en" in s, timeout_s=10.0) is None:
            raise RuntimeError("ui-demo no llegó al primer cuadro en la prueba de reposo")

        # Dejar asentar el primer cuadro y cualquier Expose inicial.
        time.sleep(0.4)
        ticks0, vol0, nonvol0 = read_proc_cpu_and_ctx(proc.pid)
        t0 = time.monotonic()
        time.sleep(duration_s)
        elapsed = time.monotonic() - t0
        ticks1, vol1, nonvol1 = read_proc_cpu_and_ctx(proc.pid)

        delta_ticks = ticks1 - ticks0
        delta_vol = vol1 - vol0
        delta_nonvol = nonvol1 - nonvol0
        hz = os.sysconf(os.sysconf_names["SC_CLK_TCK"])
        cpu_pct = round((delta_ticks / hz) / elapsed * 100.0, 3)

        return {
            "duration_s": round(elapsed, 2),
            "delta_cpu_ticks": delta_ticks,
            "cpu_percent": cpu_pct,
            "delta_voluntary_switches": delta_vol,
            "delta_nonvoluntary_switches": delta_nonvol,
            "zero_cpu": delta_ticks == 0,
            "zero_wakeups": delta_vol == 0,
        }
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


def parse_rects(lines: list[str]) -> dict[str, tuple[int, int, int, int]]:
    rects: dict[str, tuple[int, int, int, int]] = {}
    for line in lines:
        m = re.match(r"^qa:rect=([a-z_]+):(-?\d+),(-?\d+),(\d+),(\d+)$", line)
        if m:
            rects[m.group(1)] = (int(m.group(2)), int(m.group(3)), int(m.group(4)), int(m.group(5)))
    return rects


def xdo(env: dict[str, str], *args: str) -> None:
    subprocess.run(["xdotool", *args], env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def run_xdotool_interaction(binary: str, env: dict[str, str]) -> dict[str, Any]:
    if not shutil.which("xdotool"):
        return {"skipped": True, "reason": "xdotool no instalado en este entorno"}

    # Configurar mapa de teclado español para probar teclas muertas reales (`dead_acute` + `e` -> `é`).
    if shutil.which("setxkbmap"):
        subprocess.run(["setxkbmap", "es"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    proc = subprocess.Popen(
        [binary, "ui-demo", "--size", "960x640", "--bench", "--trace-actions"],
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    checks: dict[str, bool] = {}
    mono_font = "unknown"
    try:
        assert proc.stdout is not None
        reader = LineReader(proc.stdout)
        if reader.wait_for(lambda s: "primer cuadro en" in s, timeout_s=8.0) is None:
            raise RuntimeError(f"ui-demo --trace-actions no pintó primer cuadro: {reader.lines}")
        if reader.wait_for(lambda s: s.startswith("qa:rect=slider:"), timeout_s=5.0) is None:
            raise RuntimeError(f"ui-demo --trace-actions no informó geometría: {reader.lines}")
        reader.drain(0.05)
        for line in reader.lines:
            if line.startswith("qa:mono_font="):
                mono_font = line.split("=", 1)[1]

        rects = parse_rects(reader.lines)

        # 1. Clic en «Oscuro» del control segmentado de tema (lado derecho del widget `theme`).
        idx = len(reader.lines)
        tx, ty, tw, th = rects["theme"]
        xdo(env, "mousemove", str(tx + int(tw * 0.75)), str(ty + th // 2), "click", "1")
        checks["click_theme_dark"] = (
            reader.wait_for(lambda s: s == "qa:action=theme:Selected:1", start_index=idx, timeout_s=2.5) is not None
        )

        # 2. Foco por teclado con Tab.
        before_focus = sum(1 for l in reader.lines if l.startswith("qa:focus="))
        xdo(env, "key", "Tab")
        reader.drain(0.25)
        after_focus = sum(1 for l in reader.lines if l.startswith("qa:focus="))
        checks["tab_moves_focus"] = after_focus > before_focus

        # 3. Clic en `name_field`, seleccionar todo y escribir con teclas muertas (`caf` + `dead_acute` + `e` + ` ` + `ntilde`).
        idx = len(reader.lines)
        nx, ny, nw, nh = rects["name_field"]
        xdo(env, "mousemove", str(nx + 40), str(ny + nh // 2), "click", "1")
        time.sleep(0.05)
        xdo(env, "key", "ctrl+a")
        time.sleep(0.05)
        xdo(env, "key", "--delay", "15", "c", "a", "f", "dead_acute", "e", "space", "ntilde")
        checks["dead_key_and_spanish_typing"] = (
            reader.wait_for(
                lambda s: s == "qa:action=name_field:TextChanged:café ñ",
                start_index=idx,
                timeout_s=3.0,
            )
            is not None
        )

        # 4. Doble clic en «café» + Ctrl+C + lectura externa con xclip (si disponible) + End + espacio + Ctrl+V + Ctrl+Z.
        xdo(env, "mousemove", str(nx + 20), str(ny + nh // 2), "click", "--repeat", "2", "--delay", "50", "1")
        time.sleep(0.08)
        xdo(env, "key", "ctrl+c")
        time.sleep(0.12)

        xclip_bin = shutil.which("xclip")
        if xclip_bin:
            clip_out = subprocess.run(
                [xclip_bin, "-o", "-selection", "clipboard"],
                env=env,
                capture_output=True,
                text=True,
                timeout=3,
            )
            prim_out = subprocess.run(
                [xclip_bin, "-o", "-selection", "primary"],
                env=env,
                capture_output=True,
                text=True,
                timeout=3,
            )
            checks["x11_clipboard_copy_external"] = clip_out.stdout == "café"
            checks["x11_primary_selection_external"] = prim_out.stdout == "café"

        idx = len(reader.lines)
        xdo(env, "key", "End", "space", "ctrl+v")
        checks["clipboard_paste_roundtrip"] = (
            reader.wait_for(
                lambda s: s == "qa:action=name_field:TextChanged:café ñ café",
                start_index=idx,
                timeout_s=3.0,
            )
            is not None
        )

        # Deshacer con Ctrl+Z debe revertir el pegado.
        idx = len(reader.lines)
        xdo(env, "key", "ctrl+z")
        checks["undo_ctrl_z"] = (
            reader.wait_for(
                lambda s: s == "qa:action=name_field:TextChanged:café ñ ",
                start_index=idx,
                timeout_s=2.5,
            )
            is not None
        )

        # Pegado desde un propietario X11 externo (xclip) -> SelectionNotify -> TextInput.
        if xclip_bin:
            idx = len(reader.lines)
            owner = subprocess.Popen(
                [xclip_bin, "-i", "-selection", "clipboard", "-loops", "1"],
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            assert owner.stdin is not None
            owner.stdin.write("ok".encode("utf-8"))
            owner.stdin.close()
            time.sleep(0.15)
            xdo(env, "key", "ctrl+v")
            checks["x11_clipboard_paste_external"] = (
                reader.wait_for(
                    lambda s: s == "qa:action=name_field:TextChanged:café ñ ok",
                    start_index=idx,
                    timeout_s=3.0,
                )
                is not None
            )
            if owner.poll() is None:
                owner.terminate()
                owner.wait(timeout=2)

        # 5. Rueda del mouse (ScrollView) hasta dejar visible el deslizador.
        sx, sy, sw, sh = rects["scroll"]
        xdo(env, "mousemove", str(sx + sw // 2), str(sy + sh // 2))
        for _ in range(10):
            xdo(env, "click", "5")
            time.sleep(0.03)
        reader.drain(0.35)
        checks["mouse_wheel_scroll"] = any(l.startswith("qa:scroll=") for l in reader.lines)

        # Actualizar coordenadas del deslizador tras el scroll y arrastrarlo.
        rects = parse_rects(reader.lines)
        slx, sly, slw, slh = rects["slider"]
        for _ in range(12):
            if sly + slh // 2 < 610:
                break
            xdo(env, "mousemove", str(sx + sw // 2), str(sy + sh // 2), "click", "5")
            time.sleep(0.04)
            reader.drain(0.12)
            rects = parse_rects(reader.lines)
            slx, sly, slw, slh = rects["slider"]

        idx = len(reader.lines)
        xdo(
            env,
            "mousemove",
            str(slx + int(slw * 0.25)),
            str(sly + slh // 2),
            "mousedown",
            "1",
            "mousemove",
            "--sync",
            str(slx + int(slw * 0.85)),
            str(sly + slh // 2),
            "mouseup",
            "1",
        )
        checks["slider_drag"] = (
            reader.wait_for(
                lambda s: s.startswith("qa:action=slider:ValueChanged:"),
                start_index=idx,
                timeout_s=2.5,
            )
            is not None
        )

        # 6. Clic en pestaña «Red».
        idx = len(reader.lines)
        tabx, taby, tabw, tabh = rects["tabs"]
        xdo(env, "mousemove", str(tabx + 125), str(taby + tabh // 2), "click", "1")
        checks["click_tab_red"] = (
            reader.wait_for(lambda s: s == "qa:action=tabs:Selected:1", start_index=idx, timeout_s=2.5) is not None
        )

        return {
            "skipped": False,
            "mono_font": mono_font,
            "checks": checks,
            "passed": all(checks.values()),
            "trace_sample": [l for l in reader.lines if l.startswith("qa:")][-20:],
        }
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


def main() -> int:
    parser = argparse.ArgumentParser(description="Pruebas X11 automatizadas para Fase 2 (reliquia-ui).")
    parser.add_argument("--binary", default="./target/release/reliquia")
    parser.add_argument("--display-num", type=int, default=96)
    parser.add_argument("--idle-seconds", type=float, default=2.5)
    parser.add_argument("--max-startup-ms", type=float, default=20.0)
    parser.add_argument("--max-anon-kb", type=int, default=4096)
    parser.add_argument("--require-shm", action="store_true")
    parser.add_argument("--require-xdotool", action="store_true")
    parser.add_argument("--json-out", default="")
    args = parser.parse_args()

    if not shutil.which("Xvfb"):
        print("[test-fase2-x11] ERROR: Falta Xvfb", file=sys.stderr)
        return 2

    xvfb, display, use_unix = start_xvfb(args.display_num)
    env = {**os.environ, "DISPLAY": display}
    try:
        bench_640 = run_bench(args.binary, env, "640x480", runs=5)
        bench_1920 = run_bench(args.binary, env, "1920x1080", runs=5)
        idle = run_idle_cpu_test(args.binary, env, duration_s=args.idle_seconds)
        interaction = run_xdotool_interaction(args.binary, env)
    finally:
        xvfb.terminate()
        xvfb.wait(timeout=3)

    checks: dict[str, bool] = {
        "idle_zero_cpu": idle["zero_cpu"],
        "idle_zero_wakeups": idle["zero_wakeups"],
        "bench_640_ran": bench_640["width"] == 640 and bench_640["height"] == 480,
        "bench_1920_ran": bench_1920["width"] == 1920 and bench_1920["height"] == 1080,
    }
    if use_unix or args.require_shm:
        checks["shm_active_640"] = bench_640["transport"] == "MIT-SHM"
        checks["shm_active_1920"] = bench_1920["transport"] == "MIT-SHM"
        checks["startup_640_under_budget"] = bench_640["first_frame_ms"] < args.max_startup_ms
        checks["startup_1920_under_budget"] = bench_1920["first_frame_ms"] < args.max_startup_ms
        checks["anon_ram_640_under_4mb"] = bench_640["private_anon_kb"] < args.max_anon_kb
        checks["anon_ram_1920_under_4mb"] = bench_1920["private_anon_kb"] < args.max_anon_kb
    else:
        # En fallback TCP (sin MIT-SHM), la RAM anónima incluye el backbuffer local de PutImage.
        checks["anon_ram_640_under_4mb"] = bench_640["private_anon_kb"] < args.max_anon_kb

    if interaction.get("skipped"):
        if args.require_xdotool:
            checks["xdotool_interaction_passed"] = False
    else:
        checks["xdotool_interaction_passed"] = bool(interaction.get("passed"))

    report = {
        "passed": all(checks.values()),
        "unix_socket": use_unix,
        "checks": checks,
        "bench_640x480": bench_640,
        "bench_1920x1080": bench_1920,
        "idle": idle,
        "interaction": interaction,
    }

    if args.json_out:
        out_path = Path(args.json_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
