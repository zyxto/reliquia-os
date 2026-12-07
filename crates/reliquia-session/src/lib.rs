//! Supervisor de sesión de usuario de Reliquia OS (`reliquia-session`).
//!
//! Implementación completa planificada en Fase 1:
//! - Arranque ordenado de `dbus-daemon --session`, `pipewire`, `pipewire-pulse`,
//!   `wireplumber` y `ReliquiaWM`.
//! - Supervisión de hijos vía `pidfd`/`waitpid` con reinicio rápido (< 100 ms).

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("reliquia-session: supervisor de sesión de usuario (Fase 1)");
        return 0;
    }
    eprintln!("reliquia-session: supervisor completo disponible a partir de Fase 1.");
    0
}
