//! Supervisor de sesión de usuario de Reliquia OS (`reliquia-session`).
//!
//! Levanta en orden determinista sin systemd:
//! `dbus-daemon --session` -> `pipewire` -> `pipewire-pulse` -> `wireplumber` -> `ReliquiaWM` (o `--exec`).
//! Supervisa los procesos hijos vía `pidfd`/`poll` (0.0% CPU en reposo) con reinicio en < 100 ms.

pub mod supervisor;
pub mod sys;

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use supervisor::{
    ReadinessCheck, RestartPolicy, ServiceSpec, SupervisorConfig, binary_exists, run_supervisor,
};
use sys::current_uid;

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return 0;
    }

    let mut wm_cmd: Option<String> = Some("reliquia-wm".to_string());
    let mut no_wm = false;
    let mut exec_cmd: Option<Vec<String>> = None;
    let mut runtime_dir_override: Option<PathBuf> = None;
    let mut status_file: Option<PathBuf> = None;
    let mut with_audio = true;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--wm" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    wm_cmd = Some(v.clone());
                } else {
                    eprintln!("reliquia-session: --wm requiere un argumento");
                    return 2;
                }
            }
            "--no-wm" => {
                no_wm = true;
                wm_cmd = None;
            }
            "--no-audio" => {
                with_audio = false;
            }
            "--runtime-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    runtime_dir_override = Some(PathBuf::from(v));
                } else {
                    eprintln!("reliquia-session: --runtime-dir requiere una ruta");
                    return 2;
                }
            }
            "--status-file" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    status_file = Some(PathBuf::from(v));
                } else {
                    eprintln!("reliquia-session: --status-file requiere una ruta");
                    return 2;
                }
            }
            "--exec" => {
                let rest: Vec<String> = args[i + 1..].to_vec();
                if rest.is_empty() {
                    eprintln!("reliquia-session: --exec requiere un comando");
                    return 2;
                }
                exec_cmd = Some(rest);
                no_wm = true;
                wm_cmd = None;
                break;
            }
            unknown => {
                eprintln!("reliquia-session: opción desconocida '{unknown}'");
                eprintln!("Usá 'reliquia-session --help' para ver las opciones.");
                return 2;
            }
        }
        i += 1;
    }

    let runtime_dir = match prepare_runtime_dir(runtime_dir_override) {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("[reliquia-session] ERROR preparando XDG_RUNTIME_DIR: {err}");
            return 1;
        }
    };

    let bus_socket = runtime_dir.join("bus");
    let bus_address = format!("unix:path={}", bus_socket.display());
    let pipewire_socket = runtime_dir.join("pipewire-0");
    let pulse_dir = runtime_dir.join("pulse");
    let pulse_socket = pulse_dir.join("native");
    let pulse_server = format!("unix:{}", pulse_socket.display());

    // Limpiar sockets huérfanos de sesiones anteriores caídas abruptamente
    let _ = fs::remove_file(&bus_socket);
    let _ = fs::remove_file(&pipewire_socket);
    let _ = fs::remove_file(&pulse_socket);

    let env_vars = vec![
        ("XDG_RUNTIME_DIR".to_string(), runtime_dir.display().to_string()),
        ("DBUS_SESSION_BUS_ADDRESS".to_string(), bus_address.clone()),
        ("PULSE_SERVER".to_string(), pulse_server),
        ("MALLOC_ARENA_MAX".to_string(), "2".to_string()),
    ];

    let mut services = vec![ServiceSpec {
        name: "dbus-session".to_string(),
        program: "dbus-daemon".to_string(),
        args: vec![
            "--session".to_string(),
            "--nofork".to_string(),
            "--nopidfile".to_string(),
            format!("--address={bus_address}"),
        ],
        readiness: ReadinessCheck::UnixSocket {
            path: bus_socket,
            timeout: Duration::from_secs(5),
            connect_probe: true,
        },
        restart_policy: RestartPolicy::Always,
        required: true,
    }];

    if with_audio {
        services.push(ServiceSpec {
            name: "pipewire".to_string(),
            program: "pipewire".to_string(),
            args: Vec::new(),
            readiness: ReadinessCheck::UnixSocket {
                path: pipewire_socket,
                timeout: Duration::from_secs(5),
                connect_probe: false,
            },
            restart_policy: RestartPolicy::Always,
            required: false,
        });
        services.push(ServiceSpec {
            name: "pipewire-pulse".to_string(),
            program: "pipewire-pulse".to_string(),
            args: Vec::new(),
            readiness: ReadinessCheck::UnixSocket {
                path: pulse_socket,
                timeout: Duration::from_secs(5),
                connect_probe: false,
            },
            restart_policy: RestartPolicy::Always,
            required: false,
        });
        services.push(ServiceSpec {
            name: "wireplumber".to_string(),
            program: "wireplumber".to_string(),
            args: Vec::new(),
            readiness: ReadinessCheck::Delay(Duration::from_millis(150)),
            restart_policy: RestartPolicy::Always,
            required: false,
        });
    }

    let foreground = if let Some(cmd_vec) = exec_cmd {
        Some(ServiceSpec {
            name: cmd_vec[0].clone(),
            program: cmd_vec[0].clone(),
            args: cmd_vec[1..].to_vec(),
            readiness: ReadinessCheck::None,
            restart_policy: RestartPolicy::Never,
            required: true,
        })
    } else if !no_wm {
        wm_cmd.and_then(|wm| {
            if binary_exists(&wm) {
                Some(ServiceSpec {
                    name: wm.clone(),
                    program: wm,
                    args: Vec::new(),
                    readiness: ReadinessCheck::None,
                    restart_policy: RestartPolicy::Never,
                    required: true,
                })
            } else {
                eprintln!("[reliquia-session] Aviso: WM '{wm}' no encontrado; continuando sin WM.");
                None
            }
        })
    } else {
        None
    };

    let cfg = SupervisorConfig {
        env: env_vars,
        services,
        foreground,
        status_file: status_file.or_else(|| Some(runtime_dir.join("reliquia-session.status"))),
        base_restart_delay: Duration::from_millis(20),
        max_restart_delay: Duration::from_secs(2),
    };

    match run_supervisor(cfg) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("[reliquia-session] ERROR: {err}");
            1
        }
    }
}

fn prepare_runtime_dir(override_dir: Option<PathBuf>) -> std::io::Result<PathBuf> {
    if let Some(dir) = override_dir {
        ensure_private_dir(&dir)?;
        return Ok(dir);
    }

    if let Ok(existing) = env::var("XDG_RUNTIME_DIR")
        && !existing.is_empty()
    {
        let p = PathBuf::from(existing);
        if ensure_private_dir(&p).is_ok() {
            return Ok(p);
        }
    }

    let uid = current_uid();
    let preferred = PathBuf::from(format!("/run/user/{uid}"));
    if ensure_private_dir(&preferred).is_ok() {
        return Ok(preferred);
    }

    let fallback = PathBuf::from(format!("/tmp/reliquia-runtime-{uid}"));
    ensure_private_dir(&fallback)?;
    Ok(fallback)
}

fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn print_help() {
    println!("reliquia-session — Supervisor de sesión de usuario sin systemd");
    println!();
    println!("Uso:");
    println!("  reliquia-session [--wm CMD | --no-wm | --exec CMD [ARGS...]] [--no-audio]");
    println!("                   [--runtime-dir DIR] [--status-file PATH]");
    println!();
    println!("Orden determinista de arranque:");
    println!("  1. dbus-daemon --session");
    println!("  2. pipewire");
    println!("  3. pipewire-pulse");
    println!("  4. wireplumber");
    println!("  5. ReliquiaWM (o comando indicado en --exec)");
}
