use object::{Object, ObjectSection, SectionKind};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{Read, Seek, SeekFrom},
    process,
};

const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 128 * 1024 * 1024;
const MAX_FUNCTION_BYTES: usize = 16 * 1024 * 1024;
const MAX_FUNCTIONS: usize = 600_000;
const MAX_DYNAMIC_STRING_BYTES: usize = 32 * 1024 * 1024;

fn main() {
    if let Err(message) = run() {
        eprintln!("error: {message}");
        process::exit(2);
    }
}

fn empty_report() -> surroundead_x64_inspector::DecodeReport {
    surroundead_x64_inspector::DecodeReport {
        instruction_count: 0,
        invalid_count: 0,
        control_flow_count: 0,
        direct_branch_count: 0,
        internal_branch_count: 0,
        byte_count: 0,
        mnemonic_counts: BTreeMap::new(),
    }
}

fn merge_report(
    total: &mut surroundead_x64_inspector::DecodeReport,
    next: surroundead_x64_inspector::DecodeReport,
) {
    total.instruction_count += next.instruction_count;
    total.invalid_count += next.invalid_count;
    total.control_flow_count += next.control_flow_count;
    total.direct_branch_count += next.direct_branch_count;
    total.internal_branch_count += next.internal_branch_count;
    total.byte_count += next.byte_count;
    for (mnemonic, count) in next.mnemonic_counts {
        *total.mnemonic_counts.entry(mnemonic).or_insert(0) += count;
    }
}

fn merge_semantics(
    total: &mut surroundead_x64_inspector::SemanticReport,
    next: surroundead_x64_inspector::SemanticReport,
) {
    total.instruction_count += next.instruction_count;
    total.memory_instruction_count += next.memory_instruction_count;
    total.memory_operand_count += next.memory_operand_count;
    total.rip_relative_memory_count += next.rip_relative_memory_count;
    total.flag_read_instruction_count += next.flag_read_instruction_count;
    total.flag_write_instruction_count += next.flag_write_instruction_count;
}

fn run_pak_probe(path: &str) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|e| format!("no se pudo consultar el PAK: {e}"))?;
    let file_size = metadata.len();
    let tail_len =
        file_size.min(surroundead_x64_inspector::pak_probe::MAX_TAIL_SCAN_BYTES as u64) as usize;
    let tail_offset = file_size - tail_len as u64;
    let mut file = fs::File::open(path).map_err(|e| format!("no se pudo abrir el PAK: {e}"))?;
    file.seek(SeekFrom::Start(tail_offset))
        .map_err(|e| format!("no se pudo posicionar al final del PAK: {e}"))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail)
        .map_err(|e| format!("no se pudo leer el footer del PAK: {e}"))?;

    let footer =
        surroundead_x64_inspector::pak_probe::probe_pak_footer(file_size, tail_offset, &tail)
            .map_err(|error| format!("footer Pak no reconocido o inválido: {error:?}"))?;

    let hash = footer
        .index_hash_sha1
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<String>();
    let guid = footer
        .encryption_key_guid
        .map(|bytes| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<String>()
        })
        .unwrap_or_else(|| "no presente".to_string());

    println!("PAK FOOTER — SOLO LECTURA");
    println!("Archivo: {path}");
    println!("Tamaño: {file_size} bytes");
    println!("Versión: {}", footer.version);
    println!("Inicio del footer: {}", footer.footer_offset);
    println!(
        "Índice: offset={} tamaño={}",
        footer.index_offset, footer.index_size
    );
    println!("SHA-1 declarado del índice: {hash}");
    println!("Índice cifrado: {:?}", footer.encrypted_index);
    println!("GUID de clave: {guid}");
    println!("Índice congelado: {:?}", footer.frozen_index);
    println!(
        "Métodos declarados: {}",
        footer.compression_methods.join(", ")
    );
    println!("No se leyó el índice; no se descifró, descomprimió ni extrajo ningún recurso.");
    Ok(())
}
fn run_imports_tsv(path: &str) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|e| format!("no se pudo consultar el EXE: {e}"))?;
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err("ejecutable supera el límite de lectura de 2 GiB".into());
    }
    let bytes = fs::read(path).map_err(|e| format!("error leyendo EXE: {e}"))?;
    let pe = object::File::parse(&*bytes).map_err(|e| format!("PE no válido: {e}"))?;
    if pe.architecture() != object::Architecture::X86_64 {
        return Err(format!("arquitectura no compatible: {:?}", pe.architecture()));
    }
    let mapped = surroundead_x64_inspector::pe_image::map_pe64_image(
        &bytes,
        pe.relative_address_base(),
    ).map_err(|e| format!("no se pudo inventariar PE/importaciones: {e:?}"))?;
    let requirements = surroundead_x64_inspector::api_requirements::build_import_requirements(
        &mapped.imports,
        &mapped.delay_imports,
    );
    print!(
        "{}",
        surroundead_x64_inspector::api_requirements::format_import_requirements_tsv(&requirements)
    );
    Ok(())
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let path = match args.as_slice() {
        [command, pak_path] if command == "pak-probe" => {
            return run_pak_probe(pak_path);
        }
        [command, exe_path] if command == "imports-tsv" => {
            return run_imports_tsv(exe_path);
        }
        [executable] => executable,
        _ => {
            return Err(
                "uso: surroundead-x64-inspector <SurrounDead-Win64-Shipping.exe> | pak-probe <archivo.pak> | imports-tsv <Shipping.exe>"
                    .to_string(),
            );
        }
    };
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

    // x64 PE exception metadata stores 12-byte RUNTIME_FUNCTION records in .pdata.
    let runtime_function_table = if let Some(pdata) = pe.section_by_name(".pdata") {
        let pdata_bytes = pdata
            .uncompressed_data()
            .map_err(|e| format!("sección .pdata ilegible: {e}"))?;
        surroundead_x64_inspector::parse_runtime_function_table_report(&pdata_bytes, MAX_FUNCTIONS)
    } else {
        surroundead_x64_inspector::RuntimeFunctionTableReport {
            entries: Vec::new(),
            records_examined: 0,
            invalid_records: 0,
            overlapping_records: 0,
            truncated: false,
            trailing_bytes: 0,
        }
    };
    let runtime_functions = &runtime_function_table.entries;
    println!("Tabla .pdata: {} registros válidos de {}; inválidos={}; solapados={}; truncada={}; bytes sobrantes={}",
        runtime_functions.len(),
        runtime_function_table.records_examined,
        runtime_function_table.invalid_records,
        runtime_function_table.overlapping_records,
        runtime_function_table.truncated,
        runtime_function_table.trailing_bytes);
    if runtime_function_table.truncated {
        println!("AVISO: el límite de {MAX_FUNCTIONS} funciones alcanzado; los porcentajes siguientes cubren solo el prefijo.");
    }
    let image_base = pe.relative_address_base();

    // Run the bounded PE loader model against the actual input file. The mapped
    // image is inspected only; imports are inventoried and deliberately not bound.
    match surroundead_x64_inspector::pe_image::map_pe64_image(&image, image_base) {
        Ok(mapped) => {
            println!("\n=== Mapeo PE64 / inventario de importaciones ===");
            println!(
                "Base preferida/runtime: 0x{:016X} / 0x{:016X}",
                mapped.preferred_base, mapped.mapped_base
            );
            println!(
                "SizeOfImage: {} bytes; secciones: {}",
                mapped.size_of_image,
                mapped.sections.len()
            );
            println!("Punto de entrada RVA: 0x{:08X}", mapped.entry_point_rva);
            match surroundead_x64_inspector::page_plan::build_page_protection_plan(&mapped, 4096) {
                Ok(plan) => {
                    let readable = plan.pages.iter().filter(|p| p.read).count();
                    let writable = plan.pages.iter().filter(|p| p.write).count();
                    let executable = plan.pages.iter().filter(|p| p.execute).count();
                    println!(
                        "Plan de páginas (4 KiB): {} páginas; R={} W={} X={}",
                        plan.pages.len(),
                        readable,
                        writable,
                        executable
                    );
                    println!("Protecciones calculadas con política W^X; aún no aplicadas por mmap/mprotect.");
                }
                Err(error) => println!("Plan de protección rechazado: {error:?}"),
            }
            println!(
                "Reubicaciones aplicadas: DIR64={} HIGHLOW={} ABSOLUTE={}",
                mapped.relocation_report.dir64_applied,
                mapped.relocation_report.highlow_applied,
                mapped.relocation_report.absolute_entries_ignored
            );
            println!("Importaciones normales: {}", mapped.imports.len());
            println!("Importaciones delay-load: {}", mapped.delay_imports.len());
            let mut categories = BTreeMap::<String, usize>::new();
            let mut dlls = BTreeMap::<String, usize>::new();
            for import in mapped.imports.iter().chain(mapped.delay_imports.iter()) {
                let category = surroundead_x64_inspector::pe_image::classify_import(
                    &import.dll,
                    &import.symbol,
                );
                *categories.entry(format!("{category:?}")).or_insert(0) += 1;
                *dlls.entry(import.dll.clone()).or_insert(0) += 1;
            }
            println!("DLL importadas:");
            for (dll, count) in dlls {
                println!("  {dll}: {count} símbolos");
            }
            println!("Familias API (clasificación preliminar, no implementaciones):");
            for (category, count) in categories {
                println!("  {category}: {count}");
            }

            // A second, stricter pass groups each imported symbol by the
            // subsystem required to implement a real Windows-to-Android bridge.
            // Readiness is a planning classification, not a claim that a bridge
            // exists or that the game can execute.
            let requirements =
                surroundead_x64_inspector::api_requirements::build_import_requirements(
                    &mapped.imports,
                    &mapped.delay_imports,
                );
            let mut readiness = BTreeMap::<String, usize>::new();
            let mut families = BTreeMap::<String, usize>::new();
            let mut import_kinds = BTreeMap::<String, usize>::new();
            for requirement in &requirements {
                *readiness
                    .entry(format!("{:?}", requirement.readiness))
                    .or_insert(0) += 1;
                *families
                    .entry(format!("{:?}", requirement.family))
                    .or_insert(0) += 1;
                *import_kinds
                    .entry(format!("{:?}", requirement.kind))
                    .or_insert(0) += 1;
            }
            println!("Auditoría de puentes por símbolo importado (solo clasificación):");
            println!("Registros por tipo de importación:");
            for (kind, count) in import_kinds {
                println!("  {kind}: {count}");
            }
            for (family, count) in families {
                println!("  {family}: {count} símbolos");
            }
            println!("Estado estimado de implementación requerido:");
            for (state, count) in readiness {
                println!("  {state}: {count} símbolos");
            }
            println!(
                "Símbolos clasificados: {}. Ninguno se considera implementado por este informe.",
                requirements.len()
            );
            println!("Inventario completo de símbolos (TSV):");
            print!(
                "{}",
                surroundead_x64_inspector::api_requirements::format_import_requirements_tsv(
                    &requirements
                )
            );
        }
        Err(error) => {
            println!("\nMapeo PE64 no completado: {error:?}");
            println!(
                "El análisis estático x64 continúa; no se afirma que el ejecutable sea cargable."
            );
        }
    }

    // Static-only hint scan for APIs commonly used to load DLLs and resolve
    // symbols at runtime. It is bounded to the first 32 MiB of .rdata and does
    // not prove that a matching string is referenced or executed.
    match pe.section_by_name(".rdata") {
        Some(section) => match section.uncompressed_data() {
            Ok(data) => {
                let scanned = data.len().min(MAX_DYNAMIC_STRING_BYTES);
                let hints = surroundead_x64_inspector::dynamic_load_probe::scan_dynamic_load_hints(
                    &data[..scanned],
                    8,
                );
                println!("\n=== Pistas estáticas de carga dinámica (.rdata) ===");
                println!("Bytes examinados: {scanned} de {}", data.len());
                if data.len() > scanned {
                    println!("AVISO: sección truncada por el límite de análisis.");
                }
                if hints.is_empty() {
                    println!("No se encontraron nombres conocidos de carga dinámica.");
                } else {
                    for hint in hints {
                        let encoding = match hint.encoding {
                            surroundead_x64_inspector::dynamic_load_probe::StringEncoding::Ascii => "ASCII",
                            surroundead_x64_inspector::dynamic_load_probe::StringEncoding::Utf16Le => "UTF-16LE",
                        };
                        let offsets = hint
                            .offsets
                            .iter()
                            .map(|offset| format!("0x{offset:X}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        println!("{} ({encoding}) en offsets .rdata: {offsets}", hint.name);
                    }
                }
                println!("Estas coincidencias son indicios, no llamadas demostradas ni APIs implementadas.");
            }
            Err(error) => println!("\nNo se pudo leer .rdata para la búsqueda estática: {error}"),
        },
        None => {
            println!("\nNo existe sección .rdata; se omite la búsqueda estática de carga dinámica.")
        }
    }

    let mut found = 0usize;
    let mut total_functions = 0usize;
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
        let section_base = section.address();
        let section_end = section_base.saturating_add(data.len() as u64);
        let mut report = empty_report();
        let mut functions_decoded = 0usize;
        let mut function_bytes = 0usize;
        let mut cfg_blocks = 0usize;
        let mut cfg_edges = 0usize;
        let mut semantics = surroundead_x64_inspector::SemanticReport::default();
        let mut translation_attempts = 0usize;
        let mut translated_functions = 0usize;
        let mut translated_instructions = 0usize;
        let mut translation_rejections = BTreeMap::<&'static str, usize>::new();
        let mut rip_relative_references = Vec::new();
        let mut functions_outside_section = 0usize;
        let mut oversized_functions = 0usize;
        let mut budget_skipped_functions = 0usize;

        for function in runtime_functions.iter() {
            let begin = image_base.saturating_add(u64::from(function.begin_rva));
            let end = image_base.saturating_add(u64::from(function.end_rva));
            if begin < section_base || end > section_end || end <= begin {
                functions_outside_section += 1;
                continue;
            }
            let start_offset = (begin - section_base) as usize;
            let end_offset = (end - section_base) as usize;
            let length = end_offset - start_offset;
            if length == 0 || length > MAX_FUNCTION_BYTES {
                oversized_functions += 1;
                continue;
            }
            if function_bytes.saturating_add(length) > MAX_TEXT_BYTES {
                budget_skipped_functions += 1;
                continue;
            }
            let function_bytes_slice = &data[start_offset..end_offset];
            translation_attempts += 1;
            match surroundead_x64_inspector::arm64::translate_x64_function_subset(
                function_bytes_slice,
                begin,
            ) {
                Ok(translated) => {
                    translated_functions += 1;
                    translated_instructions += translated.instruction_count;
                }
                Err(error) => {
                    *translation_rejections.entry(error.reason).or_insert(0) += 1;
                }
            }
            rip_relative_references.extend(
                surroundead_x64_inspector::collect_rip_relative_references(
                    function_bytes_slice,
                    begin,
                ),
            );
            let function_report =
                surroundead_x64_inspector::inventory_x64(function_bytes_slice, begin);
            merge_report(&mut report, function_report);
            merge_semantics(
                &mut semantics,
                surroundead_x64_inspector::inventory_semantics_x64(
                    &data[start_offset..end_offset],
                    begin,
                ),
            );
            let blocks = surroundead_x64_inspector::build_basic_blocks(
                &data[start_offset..end_offset],
                begin,
            );
            cfg_blocks += blocks.len();
            cfg_edges += blocks
                .iter()
                .map(|block| block.successors.len())
                .sum::<usize>();
            function_bytes += length;
            functions_decoded += 1;
        }

        let used_function_table = functions_decoded > 0;
        if !used_function_table {
            report = surroundead_x64_inspector::inventory_x64(&data, section_base);
            semantics = surroundead_x64_inspector::inventory_semantics_x64(&data, section_base);
        }
        total_functions += functions_decoded;

        println!("Sección: {}", section.name().unwrap_or("<sin nombre>"));
        println!("Bytes analizados: {}", report.byte_count);
        if used_function_table {
            println!(
                "Funciones x64 decodificadas desde .pdata: {} de {} registros válidos (límite {})",
                functions_decoded,
                runtime_function_table.records_examined,
                MAX_FUNCTIONS
            );
            println!("Registros omitidos fuera de esta sección: {functions_outside_section}");
            println!("Funciones omitidas por tamaño individual: {oversized_functions}");
            println!("Funciones omitidas por presupuesto de análisis: {budget_skipped_functions}");
            println!("Bloques básicos identificados: {cfg_blocks}");
            println!("Aristas de flujo directas/fallthrough: {cfg_edges}");
            println!(
                "Prueba de traducción ARM64 (subset actual): {translated_functions}/{translation_attempts} funciones aceptadas; {translated_instructions} instrucciones traducidas"
            );
            println!("Rechazos del traductor por motivo:");
            for (reason, count) in &translation_rejections {
                println!("  {count}: {reason}");
            }
            println!(
                "Cobertura porcentual de funciones: {:.4}%",
                if translation_attempts == 0 {
                    0.0
                } else {
                    translated_functions as f64 * 100.0 / translation_attempts as f64
                }
            );
            println!(
                "Referencias RIP-relative identificadas: {} (solo inventario; requieren reubicación)",
                rip_relative_references.len()
            );
            for reference in rip_relative_references.iter().take(12) {
                println!(
                    "  +0x{:X} {} len={} -> VA original 0x{:016X}",
                    reference.instruction_offset,
                    reference.mnemonic,
                    reference.instruction_len,
                    reference.target_address
                );
            }
        } else {
            println!("Funciones .pdata: no disponibles para esta sección; se usa barrido lineal.");
        }
        println!("Instrucciones decodificadas: {}", report.instruction_count);
        println!("Decodificaciones inválidas: {}", report.invalid_count);
        println!(
            "Instrucciones de control de flujo: {}",
            report.control_flow_count
        );
        println!("Saltos/llamadas directos: {}", report.direct_branch_count);
        println!(
            "Destinos dentro de la misma sección: {}",
            report.internal_branch_count
        );
        println!("Operandos de memoria: {}", semantics.memory_operand_count);
        println!(
            "Instrucciones con acceso a memoria: {}",
            semantics.memory_instruction_count
        );
        println!(
            "Accesos relativos a RIP (base para reubicación x64): {}",
            semantics.rip_relative_memory_count
        );
        println!(
            "Instrucciones que leen/escriben flags: {}/{}",
            semantics.flag_read_instruction_count, semantics.flag_write_instruction_count
        );
        println!("Mnemónicos más frecuentes (máx. 40):");
        let mut counts: Vec<_> = report.mnemonic_counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (name, count) in counts.into_iter().take(40) {
            println!("  {name}: {count}");
        }
        if !used_function_table {
            println!("Aviso: barrido lineal aproximado; puede decodificar datos incrustados como instrucciones.");
        }
    }
    if found == 0 {
        return Err("no se encontró ninguna sección de código".into());
    }
    println!("Total de funciones decodificadas con .pdata: {total_functions}");
    println!("Este programa solo inspecciona instrucciones; no traduce ni ejecuta código.");
    Ok(())
}
