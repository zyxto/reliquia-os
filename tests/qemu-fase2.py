#!/usr/bin/env python3
"""
Banco de pruebas automatizado en QEMU para Fase 2 de Reliquia OS (`reliquia-ui`).

Arranca la imagen `reliquia-fase2.img` (Debian Stable sin systemd + runit + Xorg mínimo/Xvfb
+ fuentes Cascadia Code/DejaVu + xdotool/xclip) y verifica:
  - PID 1 == runit, 0 paquetes de systemd, Xorg core y fuentes instalados.
  - QA sin servidor X: 30/30 capturas sin desbordes con fuentes reales del sistema.
  - Arranque real sobre Xvfb + MIT-SHM en 640×480 y 1920×1080 (< 20 ms y < 4 MB RAM anónima).
  - 0 % de CPU y 0 despertares en reposo sin entrada (epoll puro).
  - Interacción real automatizada vía `xdotool` + `xclip` + `setxkbmap es`:
    clic, Tab, teclas muertas (é / ñ), doble clic, portapapeles X11 (`CLIPBOARD`/`PRIMARY`),
    deshacer (`Ctrl+Z`), rueda del mouse y arrastre del deslizador.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "out"
REPORTS_DIR = OUT_DIR / "reports"


def parse_block(log_text: str, begin_marker: str, end_marker: str) -> str | None:
    pattern = re.escape(begin_marker) + r"\s*(.*?)\s*" + re.escape(end_marker)
    m = re.search(pattern, log_text, re.DOTALL)
    return m.group(1) if m else None


def parse_sections(body: str) -> dict[str, str]:
    sections: dict[str, list[str]] = {}
    current: str | None = None
    for line in body.splitlines():
        m = re.fullmatch(r"--- ([A-Z0-9_]+) ---", line.strip())
        if m:
            current = m.group(1)
            sections[current] = []
        elif current is not None:
            sections[current].append(line)
    return {k: "\n".join(v).strip() for k, v in sections.items()}


def parse_kv(block: str) -> dict[str, str]:
    data: dict[str, str] = {}
    for line in block.splitlines():
        if "=" in line and not line.startswith("---"):
            k, v = line.split("=", 1)
            key = k.strip()
            if re.fullmatch(r"[A-Za-z0-9_.-]+", key):
                data[key] = v.strip()
    return data


def parse_free_kib(block: str) -> dict[str, int]:
    for line in block.splitlines():
        if line.startswith("Mem:"):
            parts = line.split()
            if len(parts) >= 7:
                return {
                    "total_kib": int(parts[1]),
                    "used_kib": int(parts[2]),
                    "available_kib": int(parts[6]),
                }
    return {}


def prepare_ephemeral_drive(base_image: Path, tmpdir: str) -> tuple[Path, str]:
    qemu_img = shutil.which("qemu-img")
    if qemu_img:
        overlay = Path(tmpdir) / "overlay.qcow2"
        subprocess.run(
            [
                qemu_img,
                "create",
                "-q",
                "-f",
                "qcow2",
                "-F",
                "raw",
                "-b",
                str(base_image.resolve()),
                str(overlay),
            ],
            check=True,
        )
        return overlay, "qcow2"
    copy_img = Path(tmpdir) / "ephemeral.img"
    subprocess.run(["cp", "--sparse=always", "--reflink=auto", str(base_image), str(copy_img)], check=True)
    return copy_img, "raw"


def main() -> int:
    parser = argparse.ArgumentParser(description="Gate QEMU automatizado para Fase 2 (reliquia-ui).")
    parser.add_argument("--kernel", default=str(OUT_DIR / "vmlinuz"))
    parser.add_argument("--initrd", default=str(OUT_DIR / "initrd.img"))
    parser.add_argument("--image", default=str(OUT_DIR / "reliquia-fase2.img"))
    parser.add_argument("--ram-mb", type=int, default=512, help="RAM asignada a la VM (default: 512 MiB)")
    parser.add_argument("--cpus", type=int, default=1, help="vCPUs asignadas (default: 1)")
    parser.add_argument("--max-startup-ms", type=float, default=20.0, help="Techo de primer cuadro (default: 20 ms)")
    parser.add_argument("--max-anon-kb", type=int, default=4096, help="Techo de RAM anónima (default: 4096 kB)")
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--no-kvm", action="store_true")
    args = parser.parse_args()

    qemu_bin = shutil.which("qemu-system-x86_64")
    if not qemu_bin:
        print("[qemu-fase2] ERROR: Falta qemu-system-x86_64", file=sys.stderr)
        return 2

    for label, path in [
        ("kernel", Path(args.kernel)),
        ("initrd", Path(args.initrd)),
        ("imagen", Path(args.image)),
    ]:
        if not path.is_file():
            print(f"[qemu-fase2] ERROR: Falta {label} en '{path}'", file=sys.stderr)
            return 2

    use_kvm = (
        not args.no_kvm
        and os.path.exists("/dev/kvm")
        and os.access("/dev/kvm", os.R_OK | os.W_OK)
    )

    REPORTS_DIR.mkdir(parents=True, exist_ok=True)
    log_path = REPORTS_DIR / "fase2-qemu.log"
    json_path = REPORTS_DIR / "fase2-report.json"

    accel = "kvm" if use_kvm else "tcg"
    print(f"[qemu-fase2] Arrancando VM ({args.ram_mb} MiB RAM, {args.cpus} vCPU, accel={accel})...")

    with tempfile.TemporaryDirectory(prefix="reliquia-fase2-") as tmpdir:
        drive_path, drive_fmt = prepare_ephemeral_drive(Path(args.image), tmpdir)
        cmd = [
            qemu_bin,
            "-machine",
            f"q35,accel={accel}",
            "-cpu",
            "host" if use_kvm else "qemu64",
            "-m",
            f"{args.ram_mb}M",
            "-smp",
            str(args.cpus),
            "-nographic",
            "-no-reboot",
            "-kernel",
            str(args.kernel),
            "-initrd",
            str(args.initrd),
            "-drive",
            f"file={drive_path},format={drive_fmt},if=virtio",
            "-append",
            "root=LABEL=reliquia-root rw console=ttyS0,115200n8 init=/sbin/runit-init quiet reliquia.qa=fase2",
        ]
        qemu_env = {**os.environ, "TMPDIR": "/tmp"}
        try:
            proc = subprocess.run(
                cmd,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                errors="replace",
                timeout=args.timeout,
                env=qemu_env,
            )
            output = proc.stdout
        except subprocess.TimeoutExpired as exc:
            output = (exc.stdout or "") if isinstance(exc.stdout, str) else (exc.stdout or b"").decode("utf-8", "replace")
            log_path.write_text(output, encoding="utf-8")
            print(f"[qemu-fase2] FALLO: Timeout tras {args.timeout}s. Log en {log_path}", file=sys.stderr)
            return 1

    log_path.write_text(output, encoding="utf-8")
    body = parse_block(output, "=== RELIQUIA_FASE2_REPORT_BEGIN ===", "=== RELIQUIA_FASE2_REPORT_END ===")
    if not body:
        print(f"[qemu-fase2] FALLO: No se encontró RELIQUIA_FASE2_REPORT en {log_path}", file=sys.stderr)
        return 1

    sections = parse_sections(body)
    sys_kv = parse_kv(sections.get("SYSTEM_CHECKS", ""))
    headless_kv = parse_kv(sections.get("HEADLESS_QA", ""))
    free_base = parse_free_kib(sections.get("FREE_BASE_KIB", ""))
    x11_raw = sections.get("X11_SUITE_JSON", "")

    x11_report: dict[str, Any] = {}
    json_start = x11_raw.find("{")
    json_end = x11_raw.rfind("}")
    if json_start != -1 and json_end > json_start:
        try:
            x11_report = json.loads(x11_raw[json_start : json_end + 1])
        except json.JSONDecodeError as exc:
            print(f"[qemu-fase2] ERROR parseando JSON X11: {exc}", file=sys.stderr)

    b640 = x11_report.get("bench_640x480", {})
    b1920 = x11_report.get("bench_1920x1080", {})
    idle = x11_report.get("idle", {})
    ix = x11_report.get("interaction", {})
    ix_checks = ix.get("checks", {})

    # En emulación TCG sin KVM el CPU virtual es ~10x más lento que hardware real;
    # solo relajamos el techo de latencia cuando no hay KVM.
    startup_budget = args.max_startup_ms if use_kvm else max(args.max_startup_ms, 200.0)

    checks: dict[str, bool] = {
        "pid1_is_runit": sys_kv.get("pid1_comm") == "runit",
        "no_systemd_installed": sys_kv.get("systemd_installed") == "0"
        and sys_kv.get("systemd_sysv_installed") == "0",
        "xorg_and_xvfb_installed": sys_kv.get("xorg_core_installed") == "1" and sys_kv.get("xvfb_installed") == "1",
        "system_fonts_installed": sys_kv.get("fonts_cascadia_installed") == "1"
        and sys_kv.get("fonts_dejavu_installed") == "1",
        "mono_font_loaded_cascadia": "cascadia" in str(ix.get("mono_font", "")).lower(),
        "headless_qa_30_captures_ok": headless_kv.get("headless_qa_rc") == "0",
        "shm_active_640": b640.get("transport") == "MIT-SHM",
        "shm_active_1920": b1920.get("transport") == "MIT-SHM",
        "startup_640_under_budget": isinstance(b640.get("first_frame_ms"), (int, float))
        and b640["first_frame_ms"] < startup_budget,
        "startup_1920_under_budget": isinstance(b1920.get("first_frame_ms"), (int, float))
        and b1920["first_frame_ms"] < startup_budget,
        "anon_ram_640_under_4mb": isinstance(b640.get("private_anon_kb"), int)
        and b640["private_anon_kb"] < args.max_anon_kb,
        "anon_ram_1920_under_4mb": isinstance(b1920.get("private_anon_kb"), int)
        and b1920["private_anon_kb"] < args.max_anon_kb,
        "idle_zero_cpu": idle.get("zero_cpu") is True,
        "idle_zero_wakeups": idle.get("zero_wakeups") is True,
    }
    for k, v in ix_checks.items():
        checks[f"interaction_{k}"] = bool(v)
    if not ix_checks:
        checks["interaction_suite_ran"] = False

    bin_bytes = int(sys_kv.get("reliquia_bin_bytes", "0") or "0")
    base_mib = round(free_base["used_kib"] / 1024.0, 2) if "used_kib" in free_base else None

    report = {
        "fase": 2,
        "passed": all(checks.values()),
        "accel": accel,
        "startup_budget_ms": startup_budget,
        "reliquia_bin_mb": round(bin_bytes / (1024 * 1024), 2),
        "base_ram_mib": base_mib,
        "checks": checks,
        "system": sys_kv,
        "bench_640x480": b640,
        "bench_1920x1080": b1920,
        "idle": idle,
        "interaction": ix,
        "log": str(log_path),
    }
    json_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    print("\n================ REPORTE FASE 2 (QEMU) ================")
    print(f"Aceleración        : {accel} (techo primer cuadro: {startup_budget:.1f} ms)")
    print(f"Binario reliquia   : {report['reliquia_bin_mb']:.2f} MiB")
    if base_mib is not None:
        print(f"RAM base VM (free) : {base_mib:.2f} MiB")
    if b640:
        print(
            f"640×480 (mediana)  : {b640.get('first_frame_ms')} ms · {b640.get('transport')} · "
            f"anónima {b640.get('private_anon_kb')} kB · PSS {b640.get('pss_kb')} kB"
        )
    if b1920:
        print(
            f"1920×1080 (mediana): {b1920.get('first_frame_ms')} ms · {b1920.get('transport')} · "
            f"anónima {b1920.get('private_anon_kb')} kB · PSS {b1920.get('pss_kb')} kB"
        )
    if idle:
        print(
            f"Reposo ({idle.get('duration_s')} s)   : {idle.get('cpu_percent')}% CPU "
            f"(ticks={idle.get('delta_cpu_ticks')}, wakeups={idle.get('delta_voluntary_switches')})"
        )
    print(f"Fuente mono activa : {ix.get('mono_font', 'N/A')}")
    print(f"Log completo       : {log_path}")
    print(f"Reporte JSON       : {json_path}")
    print("-------------------------------------------------------")
    passed_count = sum(1 for ok in checks.values() if ok)
    for name, ok in checks.items():
        status = "PASS" if ok else "FAIL"
        print(f"  [{status}] {name}")
    print("-------------------------------------------------------")
    print(f"RESULTADO FASE 2 (QEMU): {'PASS' if report['passed'] else 'FAIL'} ({passed_count}/{len(checks)} gates)")
    print("=======================================================\n")

    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
