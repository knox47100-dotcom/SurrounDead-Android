import argparse
import json
import re
import shutil
from pathlib import Path

parser = argparse.ArgumentParser(description="Apply the SurrounDead Android branding and game profile to a pinned PanPlay checkout.")
parser.add_argument("--panplay-app", required=True, help="Path to apps/panvk-launcher")
parser.add_argument("--branding-res", required=True, help="Path to this repository's Android res directory")
args = parser.parse_args()
root = Path(args.panplay_app)
app = root / "app"
branding = Path(args.branding_res)

# Give the derivative app its own Android identity while keeping
# all internal package references consistent.
old_package = "dev.zenithblue.panvklauncher"
new_package = "org.surroundead.android"
text_suffixes = {
    ".kt", ".java", ".xml", ".py", ".md", ".kts", ".properties",
    ".cpp", ".c", ".h", ".hpp", ".cmake", ".txt", ".gradle"
}
for base in (app, root / "tools", root / "docs"):
    if not base.exists():
        continue
    for path in base.rglob("*"):
        if path.is_file() and path.suffix.lower() in text_suffixes:
            try:
                text = path.read_text()
            except UnicodeDecodeError:
                continue
            if old_package in text:
                path.write_text(text.replace(old_package, new_package))

# Version this as our own alpha, not as an official PanPlay release.
# JNI exports encode package names with underscores, so update the native bridge too.
probe_c = app / "src/main/cpp/probe.c"
probe_text = probe_c.read_text()
probe_text = probe_text.replace(
    "Java_dev_zenithblue_panvklauncher_Native_probe",
    "Java_org_surroundead_android_Native_probe"
)
probe_c.write_text(probe_text)

build_file = app / "build.gradle.kts"
build_text = build_file.read_text()
build_text, code_count = re.subn(r"versionCode\s*=\s*\d+", "versionCode = 4", build_text, count=1)
build_text, name_count = re.subn(r'versionName\s*=\s*"[^"]+"', 'versionName = "0.4.0-alpha"', build_text, count=1)
if code_count != 1 or name_count != 1:
    raise SystemExit("Could not set the SurrounDead alpha version")
if 'applicationId = "org.surroundead.android"' not in build_text:
    raise SystemExit("SurrounDead applicationId was not applied")
build_file.write_text(build_text)

# Bundle only checksum-verified open-source runtime archives. Rootfs and Proton stay
# downloadable from their catalog URLs and are not redistributed in this APK.
manifest_path = app / "bundled-components.json"
manifest = json.loads(manifest_path.read_text())
excluded = {"imagefs_bionic.txz", "proton-11.0-2-arm64ec.wcp"}
manifest["components"] = [entry for entry in manifest["components"] if entry["file"] not in excluded]
if len(manifest["components"]) != 8:
    raise SystemExit("Unexpected PanPlay component manifest; expected 8 bundled runtime archives")
manifest["comment"] = "Eight component archives extracted from the checksum-verified official PanPlay 1.3.1 APK. Rootfs and Proton remain download-on-demand from their upstream URLs."
manifest_path.write_text(json.dumps(manifest, indent=2) + chr(10))

# Replace launcher name and adaptive-icon background.
strings = app / "src/main/res/values/strings.xml"
strings_text = strings.read_text()
strings_text, app_name_count = re.subn(
    r'(<string\s+name="app_name">).*?(</string>)',
    r'\1SurrounDead Android\2',
    strings_text,
    count=1
)
if app_name_count != 1:
    raise SystemExit("Could not set app_name")
strings_text = strings_text.replace("#534AB7", "#101411")
strings.write_text(strings_text)

# Use the original vector survival-beacon identity created for this project.
icon_map = {
    branding / "drawable/ic_launcher_foreground.xml": app / "src/main/res/drawable/ic_launcher_foreground.xml",
    branding / "drawable/ic_launcher_monochrome.xml": app / "src/main/res/drawable/ic_launcher_monochrome.xml",
    branding / "mipmap-anydpi-v26/ic_launcher.xml": app / "src/main/res/mipmap-anydpi-v26/ic_launcher.xml",
    branding / "mipmap-anydpi-v26/ic_launcher_round.xml": app / "src/main/res/mipmap-anydpi-v26/ic_launcher_round.xml",
}
for src, dst in icon_map.items():
    if not src.is_file():
        raise SystemExit(f"Missing project icon resource: {src}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    text = src.read_text().replace("@color/app_icon_background", "@color/ic_launcher_background")
    dst.write_text(text)
manifest = app / "src/main/AndroidManifest.xml"
manifest_text = manifest.read_text().replace(
    'android:roundIcon="@mipmap/ic_launcher"',
    'android:roundIcon="@mipmap/ic_launcher_round"'
)
manifest.write_text(manifest_text)

# Survival-game dark/amber Material 3 palette.
theme_path = next((app / "src/main/java").rglob("Theme.kt"))
theme = theme_path.read_text()
light, dark = theme.split("private val DarkScheme = darkColorScheme(", 1)
light_replacements = {
    "Color(0xFF3A4FD1)": "Color(0xFF875400)",
    "Color(0xFFDDE1FF)": "Color(0xFFFFDCB5)",
    "Color(0xFF00105B)": "Color(0xFF2C1700)",
    "Color(0xFF5A5D72)": "Color(0xFF5B5D52)",
    "Color(0xFFDFE1F9)": "Color(0xFFDFE2D4)",
    "Color(0xFF171B2C)": "Color(0xFF191D13)",
    "Color(0xFF006B5E)": "Color(0xFF3E6838)",
    "Color(0xFF9CF2DF)": "Color(0xFFC2F0B5)",
    "Color(0xFF00201B)": "Color(0xFF10210F)",
    "Color(0xFFFBF8FF)": "Color(0xFFFFFBF5)",
    "Color(0xFF1B1B21)": "Color(0xFF201B14)",
    "Color(0xFFE3E1EC)": "Color(0xFFF0E0CC)",
    "Color(0xFF45464F)": "Color(0xFF4D453A)",
    "Color(0xFF767680)": "Color(0xFF7E7466)",
    "Color(0xFFC6C5D0)": "Color(0xFFD1C4B2)",
}
dark_replacements = {
    "Color(0xFFB9C3FF)": "Color(0xFFE0A64B)",
    "Color(0xFF08218F)": "Color(0xFF2D1B00)",
    "Color(0xFF2536B1)": "Color(0xFF5C3B0B)",
    "Color(0xFFDDE1FF)": "Color(0xFFFFE0B0)",
    "Color(0xFFC3C5DD)": "Color(0xFFBFCABF)",
    "Color(0xFF2C2F42)": "Color(0xFF273027)",
    "Color(0xFF424659)": "Color(0xFF39453A)",
    "Color(0xFFDFE1F9)": "Color(0xFFDCE8DB)",
    "Color(0xFF80D5C3)": "Color(0xFF9CCB91)",
    "Color(0xFF00382F)": "Color(0xFF10210F)",
    "Color(0xFF005046)": "Color(0xFF2C4828)",
    "Color(0xFF9CF2DF)": "Color(0xFFC2F0B5)",
    "Color(0xFF121318)": "Color(0xFF101411)",
    "Color(0xFFE4E1E9)": "Color(0xFFF1F4EF)",
    "Color(0xFF45464F)": "Color(0xFF303A33)",
    "Color(0xFFC6C5D0)": "Color(0xFFABB7AC)",
    "Color(0xFF90909A)": "Color(0xFF778579)",
    "Color(0xFF0D0E13)": "Color(0xFF0C100D)",
    "Color(0xFF1B1B21)": "Color(0xFF1A211C)",
    "Color(0xFF1F1F25)": "Color(0xFF202820)",
    "Color(0xFF292A2F)": "Color(0xFF27312A)",
    "Color(0xFF34343A)": "Color(0xFF303A33)",
}
for old, new in light_replacements.items():
    light = light.replace(old, new)
for old, new in dark_replacements.items():
    dark = dark.replace(old, new)
theme_path.write_text(light + "private val DarkScheme = darkColorScheme(" + dark)

# Keep the performance overlay available but off by default to save GPU/memory on 3 GB devices.
mango = next((app / "src/main/java").rglob("MangoHud.kt"))
mango_text = mango.read_text()
mango_text, mango_count = re.subn(
    r"data class Cfg\(val enabled: Boolean = true",
    "data class Cfg(val enabled: Boolean = false",
    mango_text,
    count=1
)
if mango_count != 1:
    raise SystemExit("Could not set MangoHud's low-overhead default")

# Spanish navigation labels.
shell = next((app / "src/main/java").rglob("AppShell.kt"))
shell_text = shell.read_text()
for old, new in {
    'Games("Games"': 'Games("Juegos"',
    'Controls("Controls"': 'Controls("Controles"',
    'Components("Components"': 'Components("Componentes"',
    'Drivers("Drivers"': 'Drivers("Controladores"',
    'Settings("Settings"': 'Settings("Ajustes"',
    '"Launcher log"': '"Registro del lanzador"',
    '"Back"': '"Atrás"',
}.items():
    shell_text = shell_text.replace(old, new)
shell.write_text(shell_text)

# Detect SurrounDead when its folder is selected and prefill a cautious first-test profile.
games = next((app / "src/main/java").rglob("GamesScreen.kt"))
games_text = games.read_text()
helper = r'''    fun applySurrounDeadDefaults(path: String) {
    val fileName = File(path.replace('\\', '/')).name
    if (fileName.equals("SurrounDead.exe", ignoreCase = true) ||
        fileName.equals("SurrounDead-Win64-Shipping.exe", ignoreCase = true)) {
        name = "SurrounDead"
        if (args.isBlank()) args = "-force -d3d11"
        if (fps == 0) fps = 30
        if (res.isBlank()) res = "1280x720"
    }
}

'''
anchor = "    if (editCtl) {"
if games_text.count(anchor) != 1:
    raise SystemExit("Could not locate game editor insertion point")
games_text = games_text.replace(anchor, helper + anchor, 1)
pattern = r'(?m)^(\s*)if \(name\.isBlank\(\)\) name = File\(path\)\.nameWithoutExtension$'
games_text, detected_count = re.subn(
    pattern,
    lambda m: m.group(0) + "\n" + m.group(1) + "applySurrounDeadDefaults(path)",
    games_text
)
if detected_count != 2:
    raise SystemExit(f"Expected two game import paths, found {detected_count}")
for old, new in {
    '"Add game"': '"Añadir juego"',
    '"Edit game"': '"Editar juego"',
    '"Name"': '"Nombre"',
    '"Browse for .exe"': '"Buscar ejecutable .exe"',
    '"Pick game folder"': '"Elegir carpeta del juego"',
    '"Arguments"': '"Argumentos"',
    '"Architecture"': '"Arquitectura"',
    '"Resolution"': '"Resolución"',
    '"Driver"': '"Controlador gráfico"',
    '"Controller config"': '"Configuración del mando"',
    '"Edit controls…"': '"Editar controles…"',
    '"Save"': '"Guardar"',
    '"Cancel"': '"Cancelar"',
    '"No games yet"': '"Todavía no hay juegos"',
    '"Importing..."': '"Importando..."',
}.items():
    games_text = games_text.replace(old, new)
games.write_text(games_text)

# Translate the component manager so the runtime setup is understandable to Spanish speakers.
contents = next((app / "src/main/java").rglob("Contents.kt"))
contents_text = contents.read_text()
for old, new in {
    'title = "Rootfs"': 'title = "Sistema base (Bionic)"',
    'note = "Android bionic userland for Wine"': 'note = "Sistema base que permite ejecutar Wine en Android"',
    'title = "Wine (Proton)"': 'title = "Compatibilidad Windows (Proton)"',
    'note = "Proton Wine, ARM64EC build"': 'note = "Compatibilidad Windows adaptada a ARM64"',
    'title = "FEX"': 'title = "Traductor de CPU (FEX)"',
    'note = "x86/x86_64 emulation"': 'note = "Traduce instrucciones de PC a la CPU ARM del teléfono"',
    'title = "DXVK"': 'title = "DirectX 8–11 a Vulkan (DXVK)"',
    'note = "Direct3D 8/9/10/11 to Vulkan"': 'note = "Convierte gráficos DirectX 8–11 a Vulkan"',
    'title = "vkd3d-proton"': 'title = "DirectX 12 a Vulkan (VKD3D-Proton)"',
    'note = "Direct3D 12 to Vulkan (commit 22307558)"': 'note = "Convierte gráficos DirectX 12 a Vulkan"',
    'title = "WoW64 emulator (32-bit)"': 'title = "Emulador de 32 bits (Box64)"',
    'title = "PulseAudio"': 'title = "Audio PulseAudio"',
    'note = "Sound server for Wine\'s winepulse driver"': 'note = "Servidor de audio alternativo para juegos"',
    'title = "ALSA"': 'title = "Audio ALSA"',
    'note = "Direct AAudio output for Wine\'s winealsa driver"': 'note = "Salida directa de audio Android; opción recomendada para bajo consumo"',
    'title = "OpenGL (Mesa Zink)"': 'title = "OpenGL a Vulkan (Mesa Zink)"',
    'note = "OpenGL for Wine games (Godot 3, Unity GL, old OpenGL titles) on top of PanVK"': 'note = "Compatibilidad OpenGL para juegos antiguos"',
    'title = "MangoHud"': 'title = "Monitor de rendimiento (MangoHud)"',
    'note = "FPS, frame time, CPU/GPU overlay for Vulkan, DXVK and vkd3d games"': 'note = "Muestra FPS, tiempos de cuadro y uso de CPU/GPU"',
}.items():
    contents_text = contents_text.replace(old, new)
contents.write_text(contents_text)

components_screen = next((app / "src/main/java").rglob("ComponentsScreen.kt"))
components_text = components_screen.read_text()
for old, new in {
    '"Rootfs, Wine, FEX, Box64, DXVK, vkd3d-proton, MangoHud and the audio drivers that games run on. Already installed components are detected from the files on this device."':
        '"Estos componentes permiten ejecutar juegos de Windows en Android: sistema base, Proton, traductores gráficos, audio y monitor de rendimiento. Los incluidos se preparan automáticamente; Proton y el sistema base se descargan de sus fuentes."',
    '"Game audio"': '"Audio del juego"',
    '"Default audio driver"': '"Controlador de audio predeterminado"',
    '" (recommended)"': '" (recomendado)"',
    '"Used by games set to Default; each game can override it on their Launch card. ALSA plays straight to "':
        '"Se usa cuando un juego tiene el audio en Predeterminado. ALSA envía el sonido directamente a "',
    '"Android AAudio from the game. PulseAudio runs a sound server for the game session."':
        '"Android AAudio. PulseAudio utiliza un servidor de sonido independiente."',
    '"Add from file"': '"Instalar desde archivo"',
    '"Install local .wcp"': '"Instalar archivo .wcp"',
    '"No components"': '"No hay componentes"',
    '"Download one above or install a .wcp file."': '"Descarga uno de la lista o instala un archivo .wcp."',
    '" (bundled)"': '" (incluido)"',
    '" (incomplete)"': '" (incompleto)"',
    '"Installed "': '"Instalado "',
    '"Update available"': '"Actualización disponible"',
    '"Incomplete"': '"Incompleto"',
    '"Not installed"': '"No instalado"',
    '"Files are missing or damaged. Reinstall to repair."': '"Faltan archivos o están dañados. Reinstala para repararlos."',
    'if (bundled) "Install" else "Download"': 'if (bundled) "Instalar" else "Descargar"',
    '"Working..."': '"Procesando..."',
    '"Reinstall "': '"Reinstalar "',
    '"Update to "': '"Actualizar a "',
    'Text("Remove")': 'Text("Eliminar")',
    'Text("Cancel")': 'Text("Cancelar")',
    '"Other installed components"': '"Otros componentes instalados"',
}.items():
    components_text = components_text.replace(old, new)
components_screen.write_text(components_text)

# DXVK is the first SurrounDead test path; keep the warning visible and honest.
launch = next((app / "src/main/java").rglob("LaunchSheet.kt"))
launch_text = launch.read_text()
old_state = "var renderApi by remember(game.id) { mutableStateOf(RenderApi.norm(game.renderApi)) }"
new_state = """var renderApi by remember(game.id) {
    mutableStateOf(
        if (game.name.equals("SurrounDead", ignoreCase = true) &&
            RenderApi.norm(game.renderApi) == RenderApi.AUTO) RenderApi.DXVK
        else RenderApi.norm(game.renderApi)
    )
}"""
if old_state not in launch_text:
    raise SystemExit("Could not locate render API default")
launch_text = launch_text.replace(old_state, new_state, 1)
old_label = 'Text("Change for this game", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)'
new_label = '''Text("Ajustes para este juego", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
            if (game.name.equals("SurrounDead", ignoreCase = true)) {
                Text(
                    "Perfil inicial: DirectX 11 experimental + DXVK. Aún no está verificado en este teléfono.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }'''
if old_label not in launch_text:
    raise SystemExit("Could not locate launch profile label")
launch_text = launch_text.replace(old_label, new_label, 1)
for old, new in {
    '"Launch"': '"Iniciar"',
    '"Runtime (read-only)"': '"Motor de compatibilidad (solo lectura)"',
    '"Present path"': '"Ruta de presentación"',
    '"Cancel"': '"Cancelar"',
    '"Edit controls…"': '"Editar controles…"',
}.items():
    launch_text = launch_text.replace(old, new)
launch.write_text(launch_text)

print("SurrounDead branding, Spanish navigation and D3D11/DXVK first-test defaults applied.")