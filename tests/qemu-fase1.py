#!/usr/bin/env python3
"""
Banco de pruebas automatizado en QEMU para Fase 1 de Reliquia OS.

Suites disponibles (--suite core|audio|apt|all):
  1. core  : Sistema base sin systemd (runit + udev + dbus + elogind + polkitd + NetworkManager + iwd),
             zram (zstd, 50% RAM), sondeo D-Bus real (`reliquia dbus probe` vía zbus),
             supervisión `reliquia-session` + reinicio automático de PipeWire en < 100 ms,
             y auditoría de RAM (`free` / `smem`).
  2. audio : PipeWire + WirePlumber Plug & Play con hotplug real de DAC USB vía QMP
             (`device_add usb-audio` / `device_del`), verificando cambio automático de sink
             y permanencia del mismo PID del reproductor ALSA sin reiniciarlo.
  3. apt   : Compatibilidad real con Debian APT (`openssh-server`, `rsync`, `nginx`) sobre
             NetworkManager, hook `DPkg::Post-Invoke` -> `reliquia-service-bridge`,
             ausencia total de `systemd` y arranque verificado bajo `runit`.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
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
                    "free_kib": int(parts[3]),
                    "shared_kib": int(parts[4]),
                    "buff_cache_kib": int(parts[5]),
                    "available_kib": int(parts[6]),
                }
    return {}


def prepare_ephemeral_drive(base_image: Path, tmpdir: str) -> tuple[Path, str]:
    """Crea un disco overlay efímero (qcow2 con backing file) para no modificar la imagen base."""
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


def qemu_base_cmd(
    args: argparse.Namespace,
    qa_mode: str,
    ram_mb: int,
    cpus: int,
    drive_path: Path,
    drive_format: str,
    extra_args: list[str] | None = None,
) -> list[str]:
    qemu_bin = shutil.which("qemu-system-x86_64")
    if not qemu_bin:
        print("[qemu-fase1] ERROR: Falta qemu-system-x86_64", file=sys.stderr)
        sys.exit(2)

    for label, path in [
        ("kernel", Path(args.kernel)),
        ("initrd", Path(args.initrd)),
        ("imagen", Path(args.image)),
    ]:
        if not path.is_file():
            print(f"[qemu-fase1] ERROR: Falta {label} en '{path}'", file=sys.stderr)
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
        f"reliquia.qa={qa_mode}",
    ]

    cmd = [
        qemu_bin,
        "-machine",
        "q35" + (",accel=kvm" if use_kvm else ",accel=tcg"),
        "-cpu",
        "host" if use_kvm else "qemu64",
        "-m",
        f"{ram_mb}M",
        "-smp",
        str(cpus),
        "-nographic",
        "-no-reboot",
        "-kernel",
        str(args.kernel),
        "-initrd",
        str(args.initrd),
        "-drive",
        f"file={drive_path},format={drive_format},if=virtio",
        "-append",
        " ".join(append_parts),
    ]
    if extra_args:
        cmd.extend(extra_args)
    return cmd


def qmp_send(sock: socket.socket, payload: dict[str, Any]) -> dict[str, Any]:
    sock.sendall((json.dumps(payload) + "\n").encode("utf-8"))
    buf = b""
    while True:
        chunk = sock.recv(4096)
        if not chunk:
            break
        buf += chunk
        for line in buf.splitlines():
            try:
                msg = json.loads(line.decode("utf-8"))
                if "return" in msg or "error" in msg:
                    return msg
            except json.JSONDecodeError:
                continue
    return {}


def run_core_suite(args: argparse.Namespace) -> dict[str, Any]:
    print(f"[qemu-fase1:core] Arrancando VM ({args.ram_mb} MiB RAM, 1 vCPU)...")
    log_path = REPORTS_DIR / "fase1-core.log"
    with tempfile.TemporaryDirectory(prefix="reliquia-core-") as tmpdir:
        drive_path, drive_fmt = prepare_ephemeral_drive(Path(args.image), tmpdir)
        cmd = qemu_base_cmd(
            args,
            qa_mode="fase1",
            ram_mb=args.ram_mb,
            cpus=1,
            drive_path=drive_path,
            drive_format=drive_fmt,
            extra_args=[
                "-audiodev",
                "none,id=snd0",
                "-device",
                "intel-hda",
                "-device",
                "hda-duplex,audiodev=snd0",
            ],
        )
        qemu_env = {**os.environ, "TMPDIR": "/tmp"}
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
    log_path.write_text(output, encoding="utf-8")

    body = parse_block(output, "=== RELIQUIA_FASE1_REPORT_BEGIN ===", "=== RELIQUIA_FASE1_REPORT_END ===")
    if not body:
        return {"passed": False, "error": f"No se encontró RELIQUIA_FASE1_REPORT en {log_path}"}

    sections = parse_sections(body)
    ki = parse_kv(sections.get("KERNEL_AND_INIT", ""))
    zram = parse_kv(sections.get("ZRAM_STATUS", ""))
    dbus = parse_kv(sections.get("DBUS_PROBE", ""))
    sess = parse_kv(sections.get("SESSION_SUPERVISOR_TEST", ""))
    sess.update(parse_kv(sections.get("FREE_WITH_SESSION_KIB", "")))
    free_base = parse_free_kib(sections.get("FREE_BASE_KIB", ""))
    free_sess = parse_free_kib(sections.get("FREE_WITH_SESSION_KIB", ""))

    base_mib = round(free_base["used_kib"] / 1024.0, 2) if "used_kib" in free_base else None
    sess_mib = round(free_sess["used_kib"] / 1024.0, 2) if "used_kib" in free_sess else None
    recovery_ms = int(sess["pipewire_recovery_ms"]) if sess.get("pipewire_recovery_ms", "").isdigit() else None

    zram_algo = zram.get("zram_comp_algorithm", "")
    zram_uses_zstd = "[zstd]" in zram_algo or zram_algo.strip() == "zstd"
    zram_size_bytes = int(zram.get("zram_disksize_bytes", "0") or "0")

    checks = {
        "pid1_is_runit": ki.get("pid1_comm") == "runit",
        "no_systemd_installed": ki.get("systemd_installed") == "0" and ki.get("systemd_sysv_installed") == "0",
        "no_wpasupplicant_installed": ki.get("wpasupplicant_installed") == "0",
        "no_pulseaudio_installed": ki.get("pulseaudio_installed") == "0",
        "single_kernel": ki.get("kernel_count") == "1",
        "zram_active_zstd": zram.get("zram_swap_active") == "1" and zram_uses_zstd and zram_size_bytes > 0,
        "dbus_elogind_active": dbus.get("elogind_active") == "1",
        "dbus_polkit_active": dbus.get("polkit_active") == "1",
        "dbus_network_manager_active": dbus.get("network_manager_active") == "1",
        "dbus_iwd_active": dbus.get("iwd_active") == "1",
        "session_pipewire_ready": sess.get("session_pipewire_sock") == "1"
        and sess.get("session_pulse_sock") == "1"
        and sess.get("session_wpctl_ok") == "1",
        "session_pipewire_recovery_under_100ms": sess.get("pipewire_recovered") == "1"
        and recovery_ms is not None
        and recovery_ms < 100,
        "ram_with_session_under_budget": sess_mib is not None and sess_mib < args.max_ram_mb,
    }

    return {
        "passed": all(checks.values()),
        "checks": checks,
        "base_ram_mib": base_mib,
        "session_ram_mib": sess_mib,
        "budget_mib": args.max_ram_mb,
        "zram_disksize_mib": round(zram_size_bytes / (1024 * 1024), 1),
        "zram_comp_algorithm": zram_algo,
        "pipewire_recovery_ms": recovery_ms,
        "dbus_probe": dbus,
        "log": str(log_path),
    }


def run_audio_suite(args: argparse.Namespace) -> dict[str, Any]:
    print("[qemu-fase1:audio] Arrancando VM con HDA + xHCI + QMP para prueba de hotplug USB real...")
    with tempfile.TemporaryDirectory(prefix="reliquia-qmp-") as tmpdir:
        qmp_path = os.path.join(tmpdir, "qmp.sock")
        drive_path, drive_fmt = prepare_ephemeral_drive(Path(args.image), tmpdir)
        cmd = qemu_base_cmd(
            args,
            qa_mode="audio-hotplug",
            ram_mb=1024,
            cpus=2,
            drive_path=drive_path,
            drive_format=drive_fmt,
            extra_args=[
                "-qmp",
                f"unix:{qmp_path},server=on,wait=off",
                "-audiodev",
                "none,id=snd0",
                "-device",
                "intel-hda",
                "-device",
                "hda-duplex,audiodev=snd0",
                "-device",
                "qemu-xhci,id=xhci0",
            ],
        )

        log_path = REPORTS_DIR / "fase1-audio.log"
        qemu_env = {**os.environ, "TMPDIR": "/tmp"}
        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            bufsize=1,
            env=qemu_env,
        )

        lines: list[str] = []
        qmp_events: list[str] = []

        def connect_qmp() -> socket.socket:
            for _ in range(100):
                if os.path.exists(qmp_path):
                    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                    s.settimeout(5.0)
                    s.connect(qmp_path)
                    # Leer greeting QMP
                    s.recv(4096)
                    qmp_send(s, {"execute": "qmp_capabilities"})
                    return s
                time.sleep(0.05)
            raise RuntimeError("No se pudo conectar al socket QMP")

        qmp_sock: socket.socket | None = None
        deadline = time.monotonic() + args.timeout

        def watchdog() -> None:
            while proc.poll() is None:
                if time.monotonic() > deadline:
                    proc.kill()
                    return
                time.sleep(0.5)

        wd = threading.Thread(target=watchdog, daemon=True)
        wd.start()

        try:
            assert proc.stdout is not None
            for line in proc.stdout:
                lines.append(line)
                stripped = line.strip()
                if stripped == "=== RELIQUIA_AUDIO_HOTPLUG_WAIT_ADD ===":
                    if qmp_sock is None:
                        qmp_sock = connect_qmp()
                    resp = qmp_send(
                        qmp_sock,
                        {
                            "execute": "device_add",
                            "arguments": {
                                "driver": "usb-audio",
                                "id": "usb_dac0",
                                "bus": "xhci0.0",
                                "audiodev": "snd0",
                            },
                        },
                    )
                    qmp_events.append(f"add:{resp}")
                elif stripped == "=== RELIQUIA_AUDIO_HOTPLUG_WAIT_DEL ===":
                    if qmp_sock is not None:
                        resp = qmp_send(
                            qmp_sock,
                            {"execute": "device_del", "arguments": {"id": "usb_dac0"}},
                        )
                        qmp_events.append(f"del:{resp}")
            proc.wait(timeout=15)
        finally:
            if qmp_sock is not None:
                qmp_sock.close()
            if proc.poll() is None:
                proc.kill()

        output = "".join(lines)
        log_path.write_text(output, encoding="utf-8")

    body = parse_block(output, "=== RELIQUIA_AUDIO_REPORT_BEGIN ===", "=== RELIQUIA_AUDIO_REPORT_END ===")
    if not body:
        return {
            "passed": False,
            "error": f"No se encontró RELIQUIA_AUDIO_REPORT en {log_path}",
            "qmp_events": qmp_events,
        }

    kv = parse_kv(body)
    sink_before = kv.get("sink_before", "")
    sink_after_add = kv.get("sink_after_add", "")
    sink_after_del = kv.get("sink_after_del", "")

    checks = {
        "initial_hda_sink_detected": bool(sink_before) and "dummy" not in sink_before.lower(),
        "usb_hotplug_switched_default_sink": bool(sink_after_add)
        and "usb" in sink_after_add.lower()
        and sink_after_add != sink_before,
        "usb_unplug_restored_original_sink": sink_after_del == sink_before and bool(sink_after_del),
        "player_survived_without_restart": kv.get("player_alive_initial") == "1"
        and kv.get("player_alive_after_add") == "1"
        and kv.get("player_alive_after_del") == "1",
    }

    return {
        "passed": all(checks.values()),
        "checks": checks,
        "player_pid": kv.get("player_pid"),
        "sink_before": sink_before,
        "sink_after_add": sink_after_add,
        "sink_after_del": sink_after_del,
        "qmp_events": qmp_events,
        "log": str(log_path),
    }


def run_apt_suite(args: argparse.Namespace) -> dict[str, Any]:
    print("[qemu-fase1:apt] Arrancando VM con red virtio-net para compatibilidad APT + reliquia-service-bridge...")
    log_path = REPORTS_DIR / "fase1-apt.log"
    with tempfile.TemporaryDirectory(prefix="reliquia-apt-") as tmpdir:
        drive_path, drive_fmt = prepare_ephemeral_drive(Path(args.image), tmpdir)
        cmd = qemu_base_cmd(
            args,
            qa_mode="apt-compat",
            ram_mb=1536,
            cpus=2,
            drive_path=drive_path,
            drive_format=drive_fmt,
            extra_args=[
                "-netdev",
                "user,id=net0",
                "-device",
                "virtio-net-pci,netdev=net0",
            ],
        )
        qemu_env = {**os.environ, "TMPDIR": "/tmp"}
        proc = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            timeout=max(args.timeout, 240),
            env=qemu_env,
        )
        output = proc.stdout
    log_path.write_text(output, encoding="utf-8")

    body = parse_block(output, "=== RELIQUIA_APT_REPORT_BEGIN ===", "=== RELIQUIA_APT_REPORT_END ===")
    if not body:
        return {"passed": False, "error": f"No se encontró RELIQUIA_APT_REPORT en {log_path}"}

    sections = parse_sections(body)
    net = parse_kv(sections.get("NET_BEFORE_APT", ""))
    compat = parse_kv(sections.get("APT_COMPAT_CHECKS", ""))
    runit_after = parse_kv(sections.get("RUNIT_SERVICES_AFTER_APT", ""))
    bridge = parse_kv(sections.get("BRIDGE_STATUS", ""))
    apt_out = sections.get("APT_INSTALL_OUTPUT", "")
    bridge_verbose = sections.get("BRIDGE_SYNC_VERBOSE", "")
    bridge_forking = sections.get("BRIDGE_FORKING_CHECK", "")

    managed_count = int(bridge.get("managed_count", "0") or "0")
    ssh_status = runit_after.get("ssh_service_status", "") or compat.get("ssh_service_status", "")
    ssh_dir = runit_after.get("ssh_service_dir") or compat.get("ssh_service_dir")
    combined_bridge = apt_out + "\n" + bridge_verbose + "\n" + bridge_forking
    nginx_notice = "nginx" in combined_bridge and "revisión manual" in combined_bridge

    checks = {
        "network_manager_dhcp_ready": net.get("default_route_ready") == "1",
        "apt_install_succeeded": compat.get("apt_install_ok") == "1",
        "packages_installed": compat.get("openssh_installed") == "1"
        and compat.get("rsync_installed") == "1"
        and compat.get("nginx_installed") == "1",
        "no_systemd_pulled_by_apt": compat.get("systemd_installed") == "0"
        and compat.get("systemd_sysv_installed") == "0",
        "service_bridge_translated_units": managed_count >= 1,
        "service_bridge_flagged_forking_nginx": nginx_notice,
        "sshd_running_under_runit": ssh_status.startswith("run:"),
    }

    return {
        "passed": all(checks.values()),
        "checks": checks,
        "managed_services_count": managed_count,
        "ssh_service_dir": ssh_dir,
        "ssh_service_status": ssh_status,
        "log": str(log_path),
    }


def print_suite_summary(name: str, result: dict[str, Any]) -> None:
    print(f"\n--- SUITE FASE 1: {name.upper()} ---")
    if "error" in result:
        print(f"  [ERROR] {result['error']}")
    for key, val in result.items():
        if key in ("passed", "checks", "dbus_probe", "qmp_events", "error"):
            continue
        print(f"  {key:26s}: {val}")
    for check, ok in result.get("checks", {}).items():
        status = "PASS" if ok else "FAIL"
        print(f"  [{status}] {check}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Suite QEMU automatizada para Fase 1 de Reliquia OS.")
    parser.add_argument("--suite", choices=["core", "audio", "apt", "all"], default="all")
    parser.add_argument("--kernel", default=str(OUT_DIR / "vmlinuz"))
    parser.add_argument("--initrd", default=str(OUT_DIR / "initrd.img"))
    parser.add_argument("--image", default=str(OUT_DIR / "reliquia-fase1.img"))
    parser.add_argument("--ram-mb", type=int, default=512, help="RAM para suite core (default: 512)")
    parser.add_argument(
        "--max-ram-mb",
        type=float,
        default=140.0,
        help="Techo de RAM usada con sesión PipeWire+WirePlumber sin Xorg (default: 140 MiB)",
    )
    parser.add_argument("--timeout", type=int, default=150)
    parser.add_argument("--no-kvm", action="store_true")
    args = parser.parse_args()

    REPORTS_DIR.mkdir(parents=True, exist_ok=True)

    suites = ["core", "audio", "apt"] if args.suite == "all" else [args.suite]
    results: dict[str, Any] = {}

    for s in suites:
        if s == "core":
            results[s] = run_core_suite(args)
        elif s == "audio":
            results[s] = run_audio_suite(args)
        elif s == "apt":
            results[s] = run_apt_suite(args)
        print_suite_summary(s, results[s])

    overall_passed = all(r.get("passed", False) for r in results.values())
    report = {
        "fase": 1,
        "passed": overall_passed,
        "suites": results,
    }
    json_path = REPORTS_DIR / f"fase1-{args.suite}-report.json"
    json_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    print("\n=======================================================")
    print(f"RESULTADO FASE 1 ({args.suite}): {'PASS' if overall_passed else 'FAIL'}")
    print(f"Reporte JSON: {json_path}")
    print("=======================================================\n")

    return 0 if overall_passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
