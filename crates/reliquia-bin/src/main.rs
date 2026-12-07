//! Binario multi-call `reliquia` (estilo BusyBox).
//!
//! Linux mapea el segmento `.text` una sola vez en memoria física compartida entre
//! todos los procesos lanzados mediante symlinks en `/usr/bin/`:
//! - `reliquia-session`
//! - `reliquia-wm`
//! - `reliquia-control-center`
//! - `reliquia-installer`
//! - `reliquia-service-bridge`
//! - `reliquia-ui-demo` (demo del motor visual de Fase 2)

use std::env;
use std::path::Path;
use std::process::ExitCode;

use reliquia_core::meminfo::MemInfo;
use reliquia_core::system::SystemSnapshot;
use reliquia_dbus::network::{DeviceType, NetworkManagerClient};
use reliquia_dbus::{probe_system_bus, system_connection};

const APPLETS: &[&str] = &[
    "reliquia-session",
    "reliquia-wm",
    "reliquia-control-center",
    "reliquia-installer",
    "reliquia-service-bridge",
    "reliquia-ui-demo",
];

fn main() -> ExitCode {
    let mut args = env::args();
    let argv0 = args.next().unwrap_or_else(|| "reliquia".to_string());
    let rest: Vec<String> = args.collect();

    let invoked_name = Path::new(&argv0)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("reliquia");

    if let Some(code) = dispatch_applet(invoked_name, &rest) {
        return exit_code(code);
    }

    match rest.first().map(String::as_str) {
        None | Some("-h") | Some("--help") | Some("help") => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some("-V") | Some("--version") | Some("version") => {
            println!("reliquia {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--list") | Some("list") => {
            for applet in APPLETS {
                println!("{applet}");
            }
            ExitCode::SUCCESS
        }
        Some("sysinfo") => exit_code(run_sysinfo()),
        Some("dbus") => exit_code(run_dbus_cmd(&rest[1..])),
        Some("net") => exit_code(run_net_cmd(&rest[1..])),
        Some(subcmd) => {
            if let Some(code) = dispatch_applet(subcmd, &rest[1..]) {
                exit_code(code)
            } else {
                eprintln!("reliquia: applet o subcomando desconocido: '{subcmd}'");
                eprintln!("Usá 'reliquia --help' para ver los applets disponibles.");
                ExitCode::from(2)
            }
        }
    }
}

fn dispatch_applet(name: &str, args: &[String]) -> Option<i32> {
    match name {
        "reliquia-session" | "session" => Some(reliquia_session::run(args)),
        "reliquia-wm" | "wm" => Some(reliquia_wm::run(args)),
        "reliquia-control-center" | "control-center" => Some(reliquia_control_center::run(args)),
        "reliquia-installer" | "installer" => Some(reliquia_installer::run(args)),
        "reliquia-service-bridge" | "service-bridge" => Some(reliquia_service_bridge::run(args)),
        "reliquia-ui-demo" | "ui-demo" => Some(reliquia_ui::demo::run(args)),
        _ => None,
    }
}

fn run_sysinfo() -> i32 {
    let snap = SystemSnapshot::collect();
    println!("reliquia_version={}", env!("CARGO_PKG_VERSION"));
    println!("hostname={}", snap.hostname);
    println!("kernel={}", snap.kernel_release);
    println!("pid1={}", snap.pid1_comm);

    match MemInfo::read() {
        Ok(mem) => {
            println!("mem_total_kib={}", mem.mem_total_kib);
            println!("mem_available_kib={}", mem.mem_available_kib);
            println!("mem_used_kib={}", mem.used_kib());
            println!("mem_used_mib={:.1}", mem.used_mib());
            println!("mem_total_mib={:.1}", mem.total_mib());
            0
        }
        Err(err) => {
            eprintln!("reliquia: error leyendo /proc/meminfo: {err}");
            1
        }
    }
}

fn run_dbus_cmd(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        None | Some("probe") => match probe_system_bus() {
            Ok(p) => {
                println!("dbus_system={}", bool_int(p.dbus_system));
                println!("elogind_active={}", bool_int(p.elogind_active));
                if let Some(pow) = &p.elogind_power {
                    println!("elogind_can_power_off={}", pow.can_power_off);
                    println!("elogind_can_reboot={}", pow.can_reboot);
                    println!("elogind_can_suspend={}", pow.can_suspend);
                }
                println!("polkit_active={}", bool_int(p.polkit_active));
                if let Some(pk) = &p.polkit_info {
                    println!("polkit_backend={} {}", pk.backend_name, pk.backend_version);
                }
                println!("network_manager_active={}", bool_int(p.network_manager_active));
                if let Some(net) = &p.network_summary {
                    println!("nm_version={}", net.version);
                    println!("nm_state={}", net.state);
                    println!("nm_connectivity={}", net.connectivity.as_str());
                    println!("nm_devices={}", net.device_count);
                }
                println!("iwd_active={}", bool_int(p.iwd_active));
                println!("bluez_active={}", bool_int(p.bluez_active));
                0
            }
            Err(err) => {
                eprintln!("reliquia dbus probe: error conectando al system bus: {err}");
                1
            }
        },
        Some("--help") | Some("-h") => {
            println!("Uso: reliquia dbus probe");
            0
        }
        Some(other) => {
            eprintln!("reliquia dbus: subcomando desconocido '{other}'");
            2
        }
    }
}

fn run_net_cmd(args: &[String]) -> i32 {
    let sub = args.first().map(String::as_str).unwrap_or("status");
    if sub == "--help" || sub == "-h" {
        println!("Uso: reliquia net [status|devices|wifi]");
        return 0;
    }

    let conn = match system_connection() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("reliquia net: error conectando al bus D-Bus del sistema: {err}");
            return 1;
        }
    };
    let nm = NetworkManagerClient::new(&conn);

    match sub {
        "status" => match nm.summary() {
            Ok(s) => {
                println!("nm_version={}", s.version);
                println!("nm_state={}", s.state);
                println!("nm_connectivity={}", s.connectivity.as_str());
                println!("wireless_enabled={}", s.wireless_enabled);
                println!("iwd_active={}", s.iwd_active);
                println!("device_count={}", s.device_count);
                0
            }
            Err(err) => {
                eprintln!("reliquia net status: {err}");
                1
            }
        },
        "devices" => match nm.devices() {
            Ok(devs) => {
                for d in devs {
                    println!(
                        "{}\ttype={}\tmanaged={}\tstate={}\tdriver={}",
                        d.interface,
                        d.device_type.as_str(),
                        d.managed,
                        d.state,
                        d.driver
                    );
                }
                0
            }
            Err(err) => {
                eprintln!("reliquia net devices: {err}");
                1
            }
        },
        "wifi" => match nm.devices() {
            Ok(devs) => {
                let wifi_devs: Vec<_> = devs
                    .into_iter()
                    .filter(|d| d.device_type == DeviceType::Wifi)
                    .collect();
                if wifi_devs.is_empty() {
                    println!("no_wifi_devices=1");
                    return 0;
                }
                for dev in wifi_devs {
                    let _ = nm.request_wifi_scan(&dev.object_path);
                    match nm.wifi_access_points(&dev.object_path) {
                        Ok(aps) => {
                            for ap in aps {
                                println!(
                                    "{}\t{}%\t{}MHz\t{}\t{}",
                                    dev.interface,
                                    ap.strength,
                                    ap.frequency_mhz,
                                    ap.security.as_str(),
                                    ap.ssid
                                );
                            }
                        }
                        Err(err) => {
                            eprintln!("reliquia net wifi ({}): {err}", dev.interface);
                        }
                    }
                }
                0
            }
            Err(err) => {
                eprintln!("reliquia net wifi: {err}");
                1
            }
        },
        other => {
            eprintln!("reliquia net: subcomando desconocido '{other}' (usa status|devices|wifi)");
            2
        }
    }
}

fn bool_int(v: bool) -> u8 {
    if v { 1 } else { 0 }
}

fn print_usage() {
    println!("Reliquia OS multi-call binary v{}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Uso:");
    println!("  reliquia <applet|subcomando> [argumentos...]");
    println!("  <symlink-applet> [argumentos...]");
    println!();
    println!("Subcomandos integrados:");
    println!("  sysinfo                   Muestra kernel, PID 1 y memoria desde /proc");
    println!("  dbus probe                Verifica servicios del sistema vía D-Bus (zbus)");
    println!("  net [status|devices|wifi] Consulta NetworkManager + iwd vía D-Bus");
    println!("  ui-demo [--help]          Demo de reliquia-ui (X11, o --screenshot/--qa sin X)");
    println!("  --list                    Lista los applets soportados (para symlinks)");
    println!("  --version                 Muestra la versión");
    println!();
    println!("Applets multi-call:");
    for applet in APPLETS {
        println!("  {applet}");
    }
}

fn exit_code(code: i32) -> ExitCode {
    if code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from((code.clamp(1, 255)) as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_all_declared_applets() {
        let help_args = vec!["--help".to_string()];
        for applet in APPLETS {
            assert_eq!(dispatch_applet(applet, &help_args), Some(0));
        }
    }
}
