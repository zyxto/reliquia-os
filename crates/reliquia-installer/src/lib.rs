//! Instalador gráfico guiado de 5 pasos para Reliquia OS (`reliquia-installer`).
//!
//! Implementación completa planificada en Fase 5.

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("reliquia-installer: instalador guiado de 5 pasos (Fase 5)");
        return 0;
    }
    eprintln!("reliquia-installer: instalador completo disponible a partir de Fase 5.");
    0
}
