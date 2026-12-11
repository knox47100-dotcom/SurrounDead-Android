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


## Segundo hallazgo: API Set v6 no llega al cargador general de PE

Archivos auditados:
- `translator/src/guest_dll_registry.rs`: existen `resolve_imports_with_api_set` y `resolve_imports_from_peb`.
- `translator/src/guest_pe_loader.rs`: `load_pe_image_with_dlls_at` resuelve importaciones no cubiertas por el allowlist usando `dlls.resolve_imports(...)`.
- `translator/src/guest_module_set_loader.rs`: registra exportaciones y llama al cargador sin suministrar un namespace API Set.

### Consecuencia
El cargador de PE no usa las rutas de resolución API Set disponibles. Para una importación no interceptada por `Win32ImportRegistry::build_supported_at`, un contrato `api-ms-win-*` o `ext-ms-win-*` se trata como nombre literal de DLL y se busca directamente en el registro. Si el contrato no fue registrado como módulo, la carga falla aunque el namespace del PEB pudiera traducirlo a un host DLL ya cargado.

La allowlist CRT puede ocultar el problema para los nombres concretos que intercepta, pero no resuelve contratos generales ni los contratos futuros/no contemplados.

### Corrección arquitectónica propuesta
1. Hacer que la fase de carga reciba una referencia explícita y validada a `ApiSetNamespaceV6` (o una abstracción de resolución equivalente).
2. Para cada importación no resuelta por un servicio Win32, traducir contratos API Set antes de buscar exportaciones en `GuestDllRegistry`.
3. Mantener la resolución de forwarders usando el mismo namespace y el módulo importador correcto.
4. No resolver contratos a DLLs host del sistema Android; solo a módulos invitados que ya estén registrados/cargados.
5. Si no existe namespace o el host DLL invitado no está disponible, fallar de forma explícita y atómica; no fingir que la importación quedó satisfecha.

### Pruebas necesarias
1. Importación normal por nombre desde un contrato API Set se resuelve a un módulo host invitado registrado.
2. Importación por ordinal desde un contrato API Set se resuelve correctamente.
3. Contrato desconocido falla antes de mapear o deja rollback completo.
4. Forwarder que apunta a un contrato API Set se resuelve con el namespace suministrado.
5. Un contrato API Set que traduce a un host DLL no registrado falla cerrado.
6. Las importaciones CRT interceptadas por servicios mantienen su comportamiento y no duplican bindings.

### Estado
Hallazgo estático confirmado por el camino de llamadas. No se modificó código del bloque 4/5. Requiere integración por el propietario del cargador y pruebas Rust/CI.


## Tercer hallazgo: GetModuleHandle(NULL) no devuelve el ejecutable principal

Archivos auditados:
- `translator/src/guest_dll_registry.rs`: `get_module_handle_a_from_guest` y `get_module_handle_w_from_guest` leen la cadena antes de consultar el registro; los lectores `read_guest_ansi_z` y `read_guest_utf16_z` rechazan explícitamente el puntero cero.
- `translator/src/win32_services.rs`: el dispatch de `GetModuleHandleA/W` pasa el primer argumento directamente a esos métodos y convierte `InvalidGuestModuleString` en retorno cero con `last_error = 87`.

### Comportamiento esperado
En Windows, un argumento `lpModuleName == NULL` en `GetModuleHandleA` o `GetModuleHandleW` solicita el módulo usado para crear el proceso; en este runtime debe ser la base invitada del EXE principal.

### Comportamiento actual
El puntero nulo se trata como una cadena inválida. El servicio devuelve cero y establece error 87, por lo que el programa invitado no puede obtener el HMODULE del ejecutable mediante el uso estándar de la API.

### Corrección propuesta para el propietario del bloque 4
1. Hacer que la capa de servicio distinga el argumento nulo del puntero a una cadena vacía.
2. Proporcionar al servicio la identidad/base del módulo EXE principal del proceso; no inferirla del primer módulo del registro, porque el orden de carga es dependency-first.
3. Para `NULL`, devolver esa base invitada; para nombres no nulos, conservar la búsqueda existente.
4. Añadir pruebas A y W para puntero nulo, nombre válido, nombre inexistente y cadena vacía no nula.

### Estado
Hallazgo estático confirmado siguiendo el dispatch completo. No se modificaron `guest_dll_registry.rs` ni `win32_services.rs` para respetar el trabajo del bloque 4. No se ejecutaron pruebas ni CI para este hallazgo.


## Cuarto hallazgo: GetProcAddress omite API Set al seguir forwarders

Archivos auditados:
- `translator/src/guest_dll_registry.rs`: `get_proc_address_from_guest` delega en `get_proc_address`; este termina llamando a `resolve_name` sin namespace. Existe una ruta separada `resolve_name_from_peb`, pero no se usa desde GetProcAddress.
- `translator/src/win32_services.rs`: el servicio `GetProcAddress` invoca `get_proc_address_from_guest` y no entrega PEB ni namespace API Set.

### Consecuencia
Si una exportación solicitada dinámicamente está reenviada a un contrato `api-ms-win-*` o `ext-ms-win-*`, la resolución intenta abrir el nombre del contrato como módulo literal. Aunque el PEB contenga un namespace válido y el host DLL invitado esté registrado, la llamada puede fallar por `UnknownModule`. Esto es distinto de las importaciones estáticas del cargador: afecta a resolución dinámica en tiempo de ejecución.

### Corrección propuesta
1. Pasar el PEB o una referencia validada al namespace API Set al contexto del servicio GetProcAddress.
2. Usar `resolve_name_with_api_set` o `resolve_ordinal_with_api_set` para resolver forwarders, preservando el módulo que contiene el forwarder como contexto de alias.
3. No cargar DLL del host Android; resolver solo contra módulos invitados registrados.
4. Añadir pruebas para forwarder normal, forwarder API Set por nombre y por ordinal, contrato desconocido y host DLL no registrado.

### Estado
Hallazgo estático confirmado por la cadena GetProcAddress → `get_proc_address_from_guest` → `get_proc_address` → `resolve_name`. No se modificó código del bloque 4. Sin pruebas/CI para este hallazgo.
