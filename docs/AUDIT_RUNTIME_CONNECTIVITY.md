# Auditoría transversal: servicios Win32 y conexión del runtime

Fecha: 2026-12-11  
Rama: `work/audit-runtime-connectivity`

## Hallazgo confirmado: búsquedas con cadena vacía

Archivo auditado: `translator/src/win32_services.rs`, rama de búsqueda `CrtStrstr | CrtStrchr | CrtStrrchr` y rama `CrtWcsstr | CrtWcschr | CrtWcsrchr` (aprox. líneas 940–980 en la revisión auditada).

### Comportamiento esperado
- C `strstr(haystack, "")` devuelve `haystack`.
- C wide `wcsstr(haystack, L"")` devuelve `haystack`.
- En ambos casos la dirección retornada debe pertenecer al espacio de direcciones invitado.

### Comportamiento actual
Las dos ramas especiales para `needle.is_empty()` producen `Some(0)`. Esto contradice la semántica CRT y puede causar resultados incorrectos cuando el juego consulta una cadena vacía.

### Corrección propuesta para el chat del bloque 4
Cambiar el caso de aguja vacía para que el offset encontrado sea `Some(0)` (offset cero), y dejar que la suma con la dirección base devuelva el puntero invitado original. Mantener `NULL` únicamente cuando no haya coincidencia.

### Pruebas necesarias
1. `strstr(0x9000, ptr_a_cadena_vacía)` devuelve `0x9000`.
2. `wcsstr(0xA000, ptr_a_wide_string_vacía)` devuelve `0xA000`.
3. Una búsqueda no vacía sin coincidencia continúa devolviendo cero.
4. Confirmar que las direcciones retornadas nunca son punteros host.

### Alcance y aislamiento
Este chat no modificó `win32_services.rs` porque el archivo está dentro del trabajo activo del bloque 4 en el otro chat. Este documento registra el defecto para que pueda corregirse allí sin pisar cambios ajenos.

## Estado de validación
Auditoría estática únicamente. No se ejecutaron tests Rust, build ARM64, JNI ni CI en esta continuación; no se declara el hallazgo corregido ni validado.
