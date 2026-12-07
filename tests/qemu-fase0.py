#!/usr/bin/env python3
"""
Banco de pruebas automatizado en QEMU para Fase 0 de Reliquia OS.

Arranca la imagen generada (Debian Stable + runit + kernel LTS único),
recolecta el reporte automático de RAM (`reliquia sysinfo`, `free` y `smem`)
por consola serie (ttyS0) y verifica los Quality Gates de Fase 0:
  - PID 1 == runit (sin systemd instalado)
  - Un único kernel Linux en /boot
  - Binario multi-call `reliquia` operativo
  - Consumo de RAM en reposo estrictamente < 70 MiB
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any


REPO_ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = REPO_ROOT / "out"
REPORTS_DIR = OUT_DIR / "reports"


def parse_sections(log_text: str) -> dict[str, str]:
    match = re.search(
        r"=== RELIQUIA_REPORT_BEGIN ===\s*(.*?)\s*=== RELIQUIA_REPORT_END ===",
        log_text,
        re.DOTALL,
    )
    if not match:
        return {}

    body = match.group(1)
    sections: dict[str, list[str]] = {}
    current: str | None = None
    for line in body.splitlines():
        sec_match = re.fullmatch(r"--- ([A-Z0-9_]+) ---", line.strip())
        if sec_match:
            current = sec_match.group(1)
            sections[current] = []
        elif current is not None:
            sections[current].append(line)

    return {k: "\n".join(v).strip() for k, v in sections.items()}


def parse_kv(block: str) -> dict[str, str]:
    data: dict[str, str] = {}
    for line in block.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            data[k.strip()] = v.strip()
    return data


def parse_free_kib(block: str) -> dict[str, int]:
    """Parsea la fila `Mem:` de `free -k`."""
    for line in block.splitlines():
        if line.startswith("Mem:"):
            parts = line.split()
            # Mem: total used free shared buff/cache available
            if len(parts) >= 7:
                return {
                    "total_kib": int(parts[1]),
                    "used_kib": int(parts[2]),
                    "free_kib": int(parts[3]),
                    "shared_kib": int(parts[4]),
                    "buff_cache_kib": int(parts[5]),
                    "available_kib": int(parts[6]),
                }
    return {}


def parse_smem_processes(block: str) -> dict[str, Any]:
    """Parsea la salida de `smem -t -k -c 'pid user command pss rss uss'`."""
    processes: list[dict[str, Any]] = []
    total_pss_kib: int | None = None
    idle_pss_kib = 0

    def to_kib(token: str) -> int | None:
        token = token.strip()
        if not token or token == "N/A":
            return None
        m = re.fullmatch(r"([0-9]+(?:\.[0-9]+)?)([KMG]?)", token)
        if not m:
            return None
        val = float(m.group(1))
        unit = m.group(2)
        if unit == "M":
            val *= 1024.0
        elif unit == "G":
            val *= 1024.0 * 1024.0
        return int(round(val))

    for raw_line in block.splitlines():
        line = raw_line.strip()
        if not line or line.startswith("PID ") or set(line) <= {"-"}:
            continue

        # Última línea de totales de smem -t: ej "  8 1 ... 12.3M 18.4M 11.1M"
        parts = line.split()
        if len(parts) >= 4 and parts[0].isdigit() and not parts[1].isalpha():
            pss = to_kib(parts[-3])
            if pss is not None:
                total_pss_kib = pss
            continue

        if len(parts) >= 6 and parts[0].isdigit():
            pid = int(parts[0])
            user = parts[1]
            uss = to_kib(parts[-1])
            rss = to_kib(parts[-2])
            pss = to_kib(parts[-3])
            command = " ".join(parts[2:-3])
            proc = {
                "pid": pid,
                "user": user,
                "command": command,
                "pss_kib": pss,
                "rss_kib": rss,
                "uss_kib": uss,
            }
            processes.append(proc)
            if pss is not None and "smem" not in command and "reliquia-ram-report" not in command:
                idle_pss_kib += pss

    return {
        "process_count": len(processes),
        "total_pss_kib": total_pss_kib,
        "idle_pss_excluding_smem_kib": idle_pss_kib,
        "processes": processes,
    }


def build_qemu_cmd(args: argparse.Namespace) -> list[str]:
    qemu_bin = shutil.which("qemu-system-x86_64")
    if not qemu_bin:
        print(
            "[qemu-fase0] ERROR: No se encontró 'qemu-system-x86_64'.\n"
            "             Instalalo con: sudo apt-get install -y qemu-system-x86",
            file=sys.stderr,
        )
        sys.exit(2)

    for label, path in [
        ("kernel", Path(args.kernel)),
        ("initrd", Path(args.initrd)),
        ("imagen de disco", Path(args.image)),
    ]:
        if not path.is_file():
            print(
                f"[qemu-fase0] ERROR: Falta {label} en '{path}'.\n"
                "             Ejecutá primero build/build-rootfs.sh y build/build-image.sh",
                file=sys.stderr,
            )
            sys.exit(2)

    use_kvm = (
        not args.no_kvm
        and os.path.exists("/dev/kvm")
        and os.access("/dev/kvm", os.R_OK | os.W_OK)
    )

    append_parts = [
        "root=LABEL=reliquia-root",
        "rw",
        "console=ttyS0,115200n8",
        "init=/sbin/runit-init",
        "quiet",
    ]
    if not args.interactive:
        append_parts.append("reliquia.qa=1")

    cmd = [
        qemu_bin,
        "-machine",
        "q35" + (",accel=kvm" if use_kvm else ",accel=tcg"),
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
        f"file={args.image},format=raw,if=virtio",
        "-append",
        " ".join(append_parts),
    ]
    return cmd


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Banco de pruebas QEMU + auditoría de RAM para Fase 0 de Reliquia OS."
    )
    parser.add_argument("--kernel", default=str(OUT_DIR / "vmlinuz"))
    parser.add_argument("--initrd", default=str(OUT_DIR / "initrd.img"))
    parser.add_argument("--image", default=str(OUT_DIR / "reliquia-fase0.img"))
    parser.add_argument("--ram-mb", type=int, default=512, help="RAM asignada a la VM (default: 512)")
    parser.add_argument("--cpus", type=int, default=1, help="Cantidad de vCPUs (default: 1)")
    parser.add_argument(
        "--max-ram-mb",
        type=float,
        default=70.0,
        help="Techo máximo de RAM usada en reposo para Fase 0 (default: 70 MiB)",
    )
    parser.add_argument("--timeout", type=int, default=120, help="Timeout en segundos (default: 120)")
    parser.add_argument("--no-kvm", action="store_true", help="Forzar emulación TCG sin KVM")
    parser.add_argument(
        "--interactive",
        action="store_true",
        help="Arrancar en modo TTY interactivo (usuario root / contraseña reliquia)",
    )
    args = parser.parse_args()

    cmd = build_qemu_cmd(args)

    if args.interactive:
        print("[qemu-fase0] Iniciando Reliquia OS en modo TTY interactivo (Ctrl-A X para salir)...")
        return subprocess.call(cmd)

    REPORTS_DIR.mkdir(parents=True, exist_ok=True)
    log_path = REPORTS_DIR / "fase0-boot.log"
    json_path = REPORTS_DIR / "fase0-report.json"

    print(f"[qemu-fase0] Arrancando VM ({args.ram_mb} MiB RAM, {args.cpus} vCPU, timeout {args.timeout}s)...")
    try:
        proc = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            timeout=args.timeout,
        )
        output = proc.stdout
    except subprocess.TimeoutExpired as exc:
        output = (exc.stdout or "") if isinstance(exc.stdout, str) else (exc.stdout or b"").decode("utf-8", "replace")
        log_path.write_text(output, encoding="utf-8")
        print(
            f"[qemu-fase0] FALLO: Timeout tras {args.timeout}s esperando el reporte de arranque.\n"
            f"             Log guardado en: {log_path}",
            file=sys.stderr,
        )
        return 1

    log_path.write_text(output, encoding="utf-8")
    sections = parse_sections(output)
    if not sections:
        print(
            f"[qemu-fase0] FALLO: No se encontró el bloque RELIQUIA_REPORT en la salida serie.\n"
            f"             Revisá el log completo en: {log_path}",
            file=sys.stderr,
        )
        return 1

    sysinfo = parse_kv(sections.get("RELIQUIA_SYSINFO", ""))
    kernel_init = parse_kv(sections.get("KERNEL_AND_INIT", ""))
    free_kib = parse_free_kib(sections.get("FREE_KIB", ""))
    smem_info = parse_smem_processes(sections.get("SMEM_PROCESSES_KIB", ""))

    used_kib = free_kib.get("used_kib")
    used_mib = round(used_kib / 1024.0, 2) if used_kib is not None else None
    rust_used_mib = float(sysinfo["mem_used_mib"]) if "mem_used_mib" in sysinfo else None
    idle_pss_mib = round(smem_info["idle_pss_excluding_smem_kib"] / 1024.0, 2)

    checks = {
        "pid1_is_runit": kernel_init.get("pid1_comm") == "runit",
        "no_systemd_installed": kernel_init.get("systemd_installed") == "0",
        "single_kernel": kernel_init.get("kernel_count") == "1",
        "reliquia_binary_ok": "reliquia_version" in sysinfo,
        "ram_under_budget": (used_mib is not None) and (used_mib < args.max_ram_mb),
    }

    report = {
        "fase": 0,
        "passed": all(checks.values()),
        "budget_mib": args.max_ram_mb,
        "checks": checks,
        "kernel": kernel_init.get("uname"),
        "pid1": kernel_init.get("pid1_comm"),
        "reliquia_sysinfo": sysinfo,
        "free_kib": free_kib,
        "free_used_mib": used_mib,
        "rust_used_mib": rust_used_mib,
        "smem": {
            "process_count": smem_info["process_count"],
            "total_pss_kib": smem_info["total_pss_kib"],
            "idle_pss_excluding_smem_mib": idle_pss_mib,
        },
        "boot_log": str(log_path),
    }
    json_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    print("\n================ REPORTE FASE 0 (QEMU) ================")
    print(f"Kernel Linux       : {report['kernel']} (cantidad en /boot: {kernel_init.get('kernel_count')})")
    print(f"PID 1              : {report['pid1']} (systemd instalado: {kernel_init.get('systemd_installed')})")
    print(f"Binario reliquia   : v{sysinfo.get('reliquia_version', 'N/A')}")
    if used_mib is not None:
        print(f"RAM usada (free)   : {used_mib:.2f} MiB / techo {args.max_ram_mb:.1f} MiB")
    if rust_used_mib is not None:
        print(f"RAM usada (Rust)   : {rust_used_mib:.1f} MiB (MemTotal - MemAvailable)")
    print(f"PSS usuarios (smem): {idle_pss_mib:.2f} MiB (excluyendo el propio proceso smem)")
    print(f"Log completo       : {log_path}")
    print(f"JSON reporte       : {json_path}")
    print("-------------------------------------------------------")
    for name, ok in checks.items():
        status = "PASS" if ok else "FAIL"
        print(f"  [{status}] {name}")
    print("=======================================================\n")

    if not report["passed"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
