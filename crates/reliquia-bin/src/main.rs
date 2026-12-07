//! Binario multi-call `reliquia` (estilo BusyBox).
//!
//! Linux mapea el segmento `.text` una sola vez en memoria física compartida entre
//! todos los procesos lanzados mediante symlinks en `/usr/bin/`:
//! - `reliquia-session`
//! - `reliquia-wm`
//! - `reliquia-control-center`
//! - `reliquia-installer`
//! - `reliquia-service-bridge`

use std::env;
use std::path::Path;
use std::process::ExitCode;

use reliquia_core::meminfo::MemInfo;
use reliquia_core::system::SystemSnapshot;

const APPLETS: &[&str] = &[
    "reliquia-session",
    "reliquia-wm",
    "reliquia-control-center",
    "reliquia-installer",
    "reliquia-service-bridge",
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

fn print_usage() {
    println!("Reliquia OS multi-call binary v{}", env!("CARGO_PKG_VERSION"));
    println!();
    println!("Uso:");
    println!("  reliquia <applet|subcomando> [argumentos...]");
    println!("  <symlink-applet> [argumentos...]");
    println!();
    println!("Subcomandos integrados:");
    println!("  sysinfo                   Muestra kernel, PID 1 y memoria desde /proc");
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
