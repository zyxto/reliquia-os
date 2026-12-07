//! Gestor de ventanas integrado de Reliquia OS (`ReliquiaWM`).
//!
//! Implementación completa planificada en Fase 3:
//! - Gestor ICCCM/EWMH sobre `x11rb` + *window snapping*.
//! - Panel, bandeja (SNI + XEmbed), lanzador instantáneo, notificaciones y agente Polkit.

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("reliquia-wm: gestor de ventanas integrado ReliquiaWM (Fase 3)");
        return 0;
    }
    eprintln!("reliquia-wm: gestor de ventanas completo disponible a partir de Fase 3.");
    0
}
