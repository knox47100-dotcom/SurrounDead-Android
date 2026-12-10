use object::{Object, ObjectSection, SectionKind};
use std::{env, fs, process};

const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 128 * 1024 * 1024;

fn main() {
    if let Err(message) = run() {
        eprintln!("error: {message}");
        process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let path = env::args().nth(1).ok_or_else(|| {
        "uso: surroundead-x64-inspector <SurrounDead-Win64-Shipping.exe>".to_string()
    })?;
    let metadata = fs::metadata(&path).map_err(|e| format!("no se pudo abrir archivo: {e}"))?;
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err("ejecutable supera el límite de lectura de 2 GiB".into());
    }
    let image = fs::read(&path).map_err(|e| format!("error leyendo ejecutable: {e}"))?;
    let pe = object::File::parse(&*image).map_err(|e| format!("PE no válido: {e}"))?;
    if pe.architecture() != object::Architecture::X86_64 {
        return Err(format!(
            "arquitectura no compatible con este analizador: {:?}",
            pe.architecture()
        ));
    }

    let mut found = 0usize;
    for section in pe.sections() {
        if section.kind() != SectionKind::Text && section.name().unwrap_or("") != ".text" {
            continue;
        }
        let data = section
            .uncompressed_data()
            .map_err(|e| format!("sección ilegible: {e}"))?;
        if data.is_empty() {
            continue;
        }
        if data.len() > MAX_TEXT_BYTES {
            return Err(format!(
                "sección de código supera el límite de {} MiB",
                MAX_TEXT_BYTES / 1024 / 1024
            ));
        }
        found += 1;
        let report = surroundead_x64_inspector::inventory_x64(&data, section.address());
        println!("Sección: {}", section.name().unwrap_or("<sin nombre>"));
        println!("Bytes analizados: {}", report.byte_count);
        println!(
            "Instrucciones lineales decodificadas: {}",
            report.instruction_count
        );
        println!("Decodificaciones inválidas: {}", report.invalid_count);
        println!(
            "Instrucciones de control de flujo: {}",
            report.control_flow_count
        );
        println!("Mnemónicos más frecuentes (máx. 40):");
        let mut counts: Vec<_> = report.mnemonic_counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (name, count) in counts.into_iter().take(40) {
            println!("  {name}: {count}");
        }
        println!("Aviso: barrido lineal aproximado; incluye posibles datos incrustados y no reconstruye CFG.");
    }
    if found == 0 {
        return Err("no se encontró ninguna sección de código".into());
    }
    println!("Este programa solo inspecciona instrucciones; no traduce ni ejecuta código.");
    Ok(())
}
