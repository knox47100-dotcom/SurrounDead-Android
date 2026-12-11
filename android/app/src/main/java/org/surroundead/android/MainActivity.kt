package org.surroundead.android.probe

import android.app.Activity
import android.app.ActivityManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.os.ParcelFileDescriptor
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.util.Locale
import java.util.concurrent.Executors

class MainActivity : Activity() {
    companion object {
        private const val REQUEST_GAME_FOLDER = 7412
        private const val REQUEST_API_SET_DUMP = 7413
        private const val BG = 0xFF101411.toInt()
        private const val SURFACE = 0xFF1A211C.toInt()
        private const val SURFACE_ALT = 0xFF232D25.toInt()
        private const val TEXT = 0xFFF1F4EF.toInt()
        private const val MUTED = 0xFFABB7AC.toInt()
        private const val ACCENT = 0xFFE0A64B.toInt()
        private const val GREEN = 0xFF9CCB91.toInt()

        private val nativeProbeAvailable: Boolean = try {
            System.loadLibrary("deviceprobe")
            true
        } catch (_: UnsatisfiedLinkError) {
            false
        }
    }

    private lateinit var pageHost: LinearLayout
    private lateinit var report: String
    private var gameFolderReport: String? = null
    private var launchReport: String? = null
    private var launchRequested = false
    private val scanExecutor = Executors.newSingleThreadExecutor()
    @Volatile private var scanGeneration = 0
    private val runtimeLock = Any()
    private var runtimeHandle: Long = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.statusBarColor = BG
        window.navigationBarColor = BG
        window.decorView.systemUiVisibility = 0
        report = buildDeviceReport() + "\n\n" + buildNativeVulkanReport()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(BG)
        }
        root.addView(makeHeader())
        val scroll = ScrollView(this).apply {
            isFillViewport = true
            clipToPadding = false
            setPadding(dp(18), dp(8), dp(18), dp(20))
        }
        pageHost = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        scroll.addView(pageHost)
        root.addView(scroll, LinearLayout.LayoutParams(-1, 0, 1f))
        root.addView(makeNavigation())
        setContentView(root)
        showHome()
    }

    private fun makeHeader(): View {
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(20), dp(18), dp(20), dp(14))
        }
        val mark = ImageView(this).apply {
            setImageResource(R.drawable.ic_launcher_foreground)
            contentDescription = "Emblema de SurrounDead Android"
            background = rounded(SURFACE_ALT, 16)
            scaleType = ImageView.ScaleType.FIT_CENTER
            setPadding(dp(3), dp(3), dp(3), dp(3))
        }
        header.addView(mark, LinearLayout.LayoutParams(dp(48), dp(48)))
        val titles = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), 0, 0, 0)
        }
        titles.addView(label("SURROUNDEAD", 17f, TEXT, true))
        titles.addView(label("ANDROID PROJECT", 10f, MUTED, true))
        header.addView(titles, LinearLayout.LayoutParams(0, -2, 1f))
        val tag = label("RESEARCH", 10f, ACCENT, true).apply {
            background = rounded(SURFACE_ALT, 20)
            setPadding(dp(11), dp(7), dp(11), dp(7))
        }
        header.addView(tag)
        return header
    }

    private fun makeNavigation(): View {
        val nav = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(dp(14), dp(10), dp(14), dp(14))
            setBackgroundColor(SURFACE)
        }
        nav.addView(navButton("Inicio") { showHome() }, LinearLayout.LayoutParams(0, dp(46), 1f))
        nav.addView(navButton("Planes") { showPlan() }, LinearLayout.LayoutParams(0, dp(46), 1f))
        nav.addView(navButton("Diagnóstico") { showDiagnostics() }, LinearLayout.LayoutParams(0, dp(46), 1f))
        return nav
    }

    private fun navButton(title: String, action: () -> Unit) = Button(this).apply {
        text = title
        isAllCaps = false
        textSize = 13f
        setTextColor(TEXT)
        background = rounded(SURFACE_ALT, 14)
        setOnClickListener { action() }
    }

    private fun showHome() {
        pageHost.removeAllViews()
        pageHost.addView(label("Tu juego. Tu teléfono. Nuestro objetivo.", 23f, TEXT, true))
        pageHost.addView(label("Estamos preparando una forma de ejecutar el SurrounDead original localmente en Android.", 14f, MUTED, false), spaced(8, 18))
        pageHost.addView(actionButton("PREPARAR Y ANALIZAR EL RUNTIME") {
            val folder = GameFolderAccess.remembered(this)
            if (folder != null) {
                startRuntimePreflight(folder)
            } else {
                launchRequested = true
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
                }
                startActivityForResult(intent, REQUEST_GAME_FOLDER)
            }
        }, spaced(0, 16))
        launchReport?.let { result ->
            val launchDetails = TextView(this).apply {
                text = result
                textSize = 12f
                setTextColor(TEXT)
                typeface = Typeface.MONOSPACE
                setTextIsSelectable(true)
                setPadding(dp(14), dp(14), dp(14), dp(14))
                background = rounded(SURFACE, 16)
            }
            pageHost.addView(launchDetails, spaced(0, 12))
            if (result.contains("CARGA TRANSACCIONAL DEL CONJUNTO PE/DLL") || result.startsWith("API_SET_INVALID:")) {
                pageHost.addView(actionButton("Seleccionar volcado binario ApiSetNamespace") {
                    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                        addCategory(Intent.CATEGORY_OPENABLE)
                        type = "application/octet-stream"
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    startActivityForResult(intent, REQUEST_API_SET_DUMP)
                }, spaced(0, 8))
                pageHost.addView(label(
                    "Selecciona un volcado binario real de ApiSetNamespace v6 extraído de un entorno Windows compatible. Si el archivo no es válido, puedes elegir otro aquí sin volver a cargar los módulos PE. No selecciones apisetschema.dll: el DLL no es, por sí solo, el bloque de datos que espera el PEB.",
                    12f, MUTED, false
                ), spaced(0, 4))
            }
            if (result.startsWith("BOOTSTRAP DEL PROCESO INVITADO COMPLETADO")) {
                pageHost.addView(actionButton("INTENTAR INICIAR EL EJECUTABLE") {
                    runGuestExecutable(resume = false)
                }, spaced(0, 8))
            }
            if (result.contains("alcanzó el límite de instrucciones") || result.contains("se puede reanudar otra vez")) {
                pageHost.addView(actionButton("REANUDAR EL HILO INVITADO") {
                    runGuestExecutable(resume = true)
                }, spaced(0, 8))
            }
            pageHost.addView(actionButton("Copiar registro de arranque") {
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("SurrounDead experimental launch", result))
                Toast.makeText(this, "Registro copiado", Toast.LENGTH_SHORT).show()
            }, spaced(0, 8))
        }

        val status = panel()
        status.addView(label("ESTADO DEL PROYECTO", 11f, ACCENT, true))
        status.addView(label("La aplicación de investigación está funcionando", 17f, TEXT, true), spaced(8, 4))
        status.addView(label("Esta versión prepara módulos PE y permite un intento experimental y limitado del entry point x64. Todavía no ofrece compatibilidad completa con Windows ni inicia una partida jugable.", 13f, MUTED, false), spaced(4, 0))
        status.addView(pill("Archivos originales: acceso de solo lectura", ACCENT), spaced(14, 0))
        pageHost.addView(status, spaced(0, 14))

        val device = panel()
        device.addView(label("DISPOSITIVO OBJETIVO", 11f, GREEN, true))
        device.addView(label("POCO C71", 21f, TEXT, true), spaced(8, 2))
        device.addView(label("Unisoc T7250  ·  Mali-G57  ·  Android 15", 13f, MUTED, false))
        device.addView(label("Memoria física objetivo: 3 GB", 13f, MUTED, false), spaced(4, 0))
        pageHost.addView(device, spaced(0, 14))

        val plan = panel()
        plan.addView(label("QUÉ ESTAMOS CONSTRUYENDO", 11f, ACCENT, true))
        plan.addView(bullet("Interfaz clara en español, fácil para principiantes."))
        plan.addView(bullet("Perfiles gráficos para priorizar fluidez o calidad."))
        plan.addView(bullet("Controles táctiles y compatibilidad con mandos."))
        plan.addView(bullet("Medición de memoria, temperatura y estabilidad."))
        plan.addView(bullet("Inicio local del juego original, si la ruta técnica lo permite."))
        pageHost.addView(plan, spaced(0, 14))

        val next = panel()
        next.addView(label("SIGUIENTE TRABAJO", 11f, GREEN, true))
        next.addView(label("Identificar y demostrar la ruta gráfica real de SurrounDead antes de implementar el renderizador Android.", 16f, TEXT, true), spaced(8, 5))
        next.addView(label("SurrounDead está empaquetado para Windows y exige DirectX 12 según sus requisitos publicados. Aún no hemos demostrado qué ruta gráfica exacta usa dentro de Unreal ni una traducción funcional a Vulkan en Android.", 13f, MUTED, false))
        pageHost.addView(next, spaced(0, 8))
    }


    private fun showPlan() {
        pageHost.removeAllViews()
        pageHost.addView(label("Cómo queremos que funcione", 23f, TEXT, true))
        pageHost.addView(label("Estos son los perfiles que estamos diseñando. Todavía son una propuesta: no cambian los gráficos del juego hasta que conectemos un motor compatible.", 14f, MUTED, false), spaced(8, 16))

        pageHost.addView(plannedCard("Seguro", "Para iniciar con la menor carga posible. Reduciría resolución y efectos opcionales para priorizar estabilidad.", "Perfil por implementar"), spaced(0, 10))
        pageHost.addView(plannedCard("3 GB — prioridad estabilidad", "Objetivo inicial de trabajo: mantener el proceso alrededor de 1 GB de PSS, comenzar con un pool de texturas de 64 MB y cargar el mundo por zonas. Son metas por validar, no ajustes activos todavía.", "Perfil de memoria por implementar"), spaced(0, 10))
        pageHost.addView(plannedCard("Fluido", "Buscaría una imagen más sencilla y tiempos de cuadro estables, evitando picos de carga y cierres por memoria.", "Perfil por implementar"), spaced(0, 10))
        pageHost.addView(plannedCard("Equilibrado", "Intentaría conservar detalles visibles sin exigir demasiado a la GPU Mali-G57 y a la memoria del teléfono.", "Perfil por implementar"), spaced(0, 10))
        pageHost.addView(plannedCard("Calidad", "Activaría más detalle solo si las pruebas demuestran que el teléfono puede mantenerlo sin calentarse ni perder estabilidad.", "Perfil por implementar"), spaced(0, 10))

        val note = panel()
        note.addView(label("¿Por qué no están activos todavía?", 16f, TEXT, true))
        note.addView(label("Porque primero debemos conseguir que el juego original arranque. Después comprobaremos qué ajustes puede controlar realmente el motor o la capa de compatibilidad. No queremos botones decorativos que no hagan nada.", 13f, MUTED, false), spaced(6, 0))
        pageHost.addView(note, spaced(0, 8))
    }

    private fun plannedCard(title: String, description: String, status: String): View {
        val card = panel()
        card.addView(label(title, 18f, TEXT, true))
        card.addView(label(description, 13f, MUTED, false), spaced(5, 8))
        card.addView(pill(status, ACCENT))
        return card
    }

    private fun showDiagnostics() {
        pageHost.removeAllViews()
        pageHost.addView(label("Diagnóstico del teléfono", 23f, TEXT, true))
        pageHost.addView(label("Esta pantalla consulta información del dispositivo. No instala nada ni cambia los controladores.", 14f, MUTED, false), spaced(8, 16))
        val info = panel()
        info.addView(label("¿Para qué sirve?", 16f, TEXT, true))
        info.addView(label("Nos ayuda a conocer la memoria disponible y las funciones gráficas reales del POCO C71. Así evitamos elegir ajustes que el teléfono no soporte.", 13f, MUTED, false), spaced(6, 0))
        pageHost.addView(info, spaced(0, 12))

        val details = TextView(this).apply {
            text = report
            textSize = 12f
            setTextColor(TEXT)
            typeface = Typeface.MONOSPACE
            setTextIsSelectable(true)
            setPadding(dp(14), dp(14), dp(14), dp(14))
            background = rounded(SURFACE, 16)
        }
        pageHost.addView(details, spaced(0, 12))
        pageHost.addView(actionButton("Analizar carpeta del juego (solo lectura)") {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION)
            }
            startActivityForResult(intent, REQUEST_GAME_FOLDER)
        }, spaced(0, 8))
        val rememberedFolder = GameFolderAccess.remembered(this)
        if (rememberedFolder != null) {
            pageHost.addView(actionButton("Volver a analizar la carpeta guardada") {
                startGameFolderScan(rememberedFolder.selectedTreeUri())
            }, spaced(0, 8))
            pageHost.addView(actionButton("Desvincular carpeta guardada") {
                GameFolderAccess.forget(this)
                gameFolderReport = null
                Toast.makeText(this, "Permiso de carpeta revocado", Toast.LENGTH_SHORT).show()
                showDiagnostics()
            }, spaced(0, 8))
        }
        gameFolderReport?.let { result ->
            val gameDetails = TextView(this).apply {
                text = result
                textSize = 12f
                setTextColor(TEXT)
                typeface = Typeface.MONOSPACE
                setTextIsSelectable(true)
                setPadding(dp(14), dp(14), dp(14), dp(14))
                background = rounded(SURFACE, 16)
            }
            pageHost.addView(gameDetails, spaced(0, 12))
            pageHost.addView(actionButton("Copiar informe del juego") {
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("SurrounDead package inventory", result))
                Toast.makeText(this, "Informe del juego copiado", Toast.LENGTH_SHORT).show()
            }, spaced(0, 8))
        }
        pageHost.addView(actionButton("Actualizar diagnóstico") {
            report = buildDeviceReport() + "\n\n" + buildNativeVulkanReport()
            showDiagnostics()
        }, spaced(0, 8))
        pageHost.addView(actionButton("Copiar informe") {
            val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            clipboard.setPrimaryClip(ClipData.newPlainText("SurrounDead Android device report", report))
            Toast.makeText(this, "Informe copiado", Toast.LENGTH_SHORT).show()
        }, spaced(0, 8))
    }

    @Deprecated("Deprecated in Android API; retained for broad device compatibility")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_API_SET_DUMP && resultCode == RESULT_OK) {
            val uri: Uri = data?.data ?: return
            startApiSetBootstrap(uri)
            return
        }
        if (requestCode == REQUEST_GAME_FOLDER && resultCode == RESULT_OK) {
            val uri: Uri = data?.data ?: return
            try {
                GameFolderAccess.remember(this, uri)
                if (launchRequested) {
                    launchRequested = false
                    startRuntimePreflight(GameFolderAccess.remembered(this)!!)
                } else {
                    startGameFolderScan(uri)
                }
            } catch (error: Exception) {
                gameFolderReport = "No se pudo acceder a la carpeta: ${error.message}"
                showDiagnostics()
            }
        }
    }

    private fun startRuntimePreflight(folder: GameFolderAccess) {
        launchReport = "PREPARACIÓN DEL RUNTIME EN CURSO\n\nInventariando el ejecutable y sus DLL desde la carpeta original, sin copiar ni modificar archivos..."
        showHome()
        scanExecutor.execute {
            val result = try {
                val preflight = RuntimePreflight.scan(folder)
                val preflightReport = RuntimePreflight.format(preflight)
                val peLoadReport = preflight.root?.let { root ->
                    if (!nativeProbeAvailable) {
                        "CARGADOR PE RUST: biblioteca JNI no disponible."
                    } else {
                        synchronized(runtimeLock) {
                            if (runtimeHandle != 0L) {
                                nativeDestroyRuntime(runtimeHandle)
                                runtimeHandle = 0L
                            }
                            runtimeHandle = nativeCreateRuntime()
                            if (runtimeHandle == 0L) {
                                "CARGADOR PE RUST: no se pudo crear la sesión persistente."
                            } else {
                                val closure = preflight.modules
                                val descriptors = ArrayList<ParcelFileDescriptor>()
                                try {
                                    val names = ArrayList<String>(closure.size)
                                    val sizes = LongArray(closure.size)
                                    var totalBytes = 0L
                                    for ((index, module) in closure.withIndex()) {
                                        val descriptor = folder.openReadOnly(module.path)
                                        descriptors += descriptor
                                        val size = descriptor.statSize
                                        if (size < 256L || size > 256L * 1024L * 1024L) {
                                            error("Tamaño no permitido para ${module.path}: $size bytes")
                                        }
                                        totalBytes = Math.addExact(totalBytes, size)
                                        if (totalBytes > 256L * 1024L * 1024L) {
                                            error("El conjunto PE/DLL supera el límite seguro de 256 MiB para esta prueba.")
                                        }
                                        names += module.path.substringAfterLast('/')
                                        sizes[index] = size
                                    }
                                    val rootName = root.path.substringAfterLast('/')
                                    if (closure.isEmpty() || closure.size > 256 ||
                                        names.none { it.equals(rootName, ignoreCase = true) }) {
                                        error("El inventario de dependencias no contiene un conjunto raíz válido.")
                                    }
                                    nativeLoadModuleSet(
                                        runtimeHandle,
                                        rootName,
                                        names.toTypedArray(),
                                        IntArray(descriptors.size) { descriptors[it].fd },
                                        sizes
                                    )
                                } finally {
                                    descriptors.forEach { descriptor ->
                                        try { descriptor.close() } catch (_: Exception) { }
                                    }
                                }
                            }
                        }
                    }
                } ?: "CARGADOR PE RUST: no se encontró un ejecutable raíz para mapear."
                preflightReport + "\n\n" + peLoadReport + "\n\n" +
                    GamePackageInspector.inspect(contentResolver, folder.selectedTreeUri())
            } catch (error: Exception) {
                "ERROR EN LA PREPARACIÓN: ${error.javaClass.simpleName}: ${error.message}"
            }
            runOnUiThread {
                if (!isFinishing) {
                    launchReport = result
                    showHome()
                }
            }
        }
    }

    private fun startApiSetBootstrap(uri: Uri) {
        launchReport = "VALIDANDO VOLCADO API-SET...\n\nSe comprobará el formato y se intentará crear el PEB/TEB, la pila y el TLS del hilo inicial. No se ejecutará el juego."
        showHome()
        scanExecutor.execute {
            val result = try {
                val apiSetBytes = contentResolver.openInputStream(uri)?.use { input ->
                    val output = java.io.ByteArrayOutputStream()
                    val buffer = ByteArray(8192)
                    var total = 0
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        total += count
                        if (total > 16 * 1024 * 1024) {
                            error("El volcado API-set supera el límite de 16 MiB.")
                        }
                        output.write(buffer, 0, count)
                    }
                    output.toByteArray()
                } ?: error("No se pudo abrir el archivo seleccionado.")
                if (apiSetBytes.size < 16) {
                    error("El volcado API-set debe contener al menos 16 bytes.")
                }
                synchronized(runtimeLock) {
                    if (runtimeHandle == 0L) {
                        "ERROR: la sesión PE ya no está disponible. Vuelve a preparar el runtime."
                    } else {
                        val bootstrapResult = nativeBootstrapProcess(runtimeHandle, apiSetBytes)
                        if (bootstrapResult.startsWith("API_SET_INVALID:")) {
                            bootstrapResult
                        } else if (!bootstrapResult.startsWith("BOOTSTRAP DEL PROCESO INVITADO COMPLETADO")) {
                            nativeDestroyRuntime(runtimeHandle)
                            runtimeHandle = 0L
                            bootstrapResult + "\n\nLa sesión se cerró para evitar reutilizar un bootstrap fallido. Vuelve a preparar el conjunto PE antes de otro intento."
                        } else {
                            bootstrapResult
                        }
                    }
                }
            } catch (error: Exception) {
                "ERROR AL CREAR EL PROCESO INVITADO: ${error.javaClass.simpleName}: ${error.message}"
            }
            runOnUiThread {
                if (!isFinishing) {
                    launchReport = result
                    showHome()
                }
            }
        }
    }

    private fun runGuestExecutable(resume: Boolean) {
        launchReport = if (resume) "REANUDANDO EL HILO INVITADO..." else "INICIANDO EL ENTRY POINT DEL EJECUTABLE..."
        showHome()
        scanExecutor.execute {
            val result = try {
                synchronized(runtimeLock) {
                    if (runtimeHandle == 0L) {
                        "ERROR: la sesión del runtime ya no está disponible."
                    } else if (resume) {
                        nativeResumeProcess(runtimeHandle, 250_000L)
                    } else {
                        nativeStartProcess(runtimeHandle, 250_000L)
                    }
                }
            } catch (error: Exception) {
                "ERROR AL EJECUTAR EL ENTRY POINT: ${error.javaClass.simpleName}: ${error.message}"
            }
            runOnUiThread {
                if (!isFinishing) {
                    launchReport = result
                    showHome()
                }
            }
        }
    }

    private fun startGameFolderScan(uri: Uri) {
        val generation = ++scanGeneration
        gameFolderReport = "ANÁLISIS EN CURSO\n\nLa carpeta se está examinando en segundo plano. Puedes dejar esta pantalla abierta; la interfaz no debería bloquearse.\n\nNo se ejecuta ni modifica ningún archivo."
        showDiagnostics()
        scanExecutor.execute {
            val result = try {
                GamePackageInspector.inspect(contentResolver, uri)
            } catch (error: Exception) {
                "No se pudo analizar la carpeta: ${error.message}"
            }
            runOnUiThread {
                if (!isFinishing && generation == scanGeneration) {
                    gameFolderReport = result
                    showDiagnostics()
                }
            }
        }
    }

    override fun onDestroy() {
        scanGeneration++
        scanExecutor.shutdownNow()
        synchronized(runtimeLock) {
            if (runtimeHandle != 0L) {
                nativeDestroyRuntime(runtimeHandle)
                runtimeHandle = 0L
            }
        }
        super.onDestroy()
    }

    private fun panel() = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(16), dp(16), dp(16), dp(16))
        background = rounded(SURFACE, 18)
    }

    private fun pill(value: String, color: Int) = label(value, 11f, color, true).apply {
        background = rounded(SURFACE_ALT, 18)
        setPadding(dp(11), dp(8), dp(11), dp(8))
    }

    private fun bullet(value: String): View {
        val line = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.TOP
            setPadding(0, dp(7), 0, dp(2))
        }
        line.addView(label("•", 17f, ACCENT, true), LinearLayout.LayoutParams(dp(20), -2))
        line.addView(label(value, 13f, MUTED, false), LinearLayout.LayoutParams(0, -2, 1f))
        return line
    }

    private fun actionButton(title: String, action: () -> Unit) = Button(this).apply {
        text = title
        isAllCaps = false
        textSize = 14f
        setTextColor(BG)
        background = rounded(ACCENT, 14)
        setPadding(dp(10), dp(6), dp(10), dp(6))
        setOnClickListener { action() }
    }

    private fun label(value: String, size: Float, color: Int, bold: Boolean) = TextView(this).apply {
        text = value
        textSize = size
        setTextColor(color)
        if (bold) typeface = Typeface.DEFAULT_BOLD
        setLineSpacing(dp(2).toFloat(), 1f)
    }

    private fun rounded(color: Int, radius: Int) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
    }

    private fun spaced(top: Int, bottom: Int) = LinearLayout.LayoutParams(-1, -2).apply {
        topMargin = dp(top)
        bottomMargin = dp(bottom)
    }

    private fun dp(value: Int) = (value * resources.displayMetrics.density).toInt()

    private fun buildNativeVulkanReport(): String {
        if (!nativeProbeAvailable) return "VULKAN NATIVE ENUMERATION\nNative Vulkan library was not loaded."
        return try {
            nativeVulkanReport()
        } catch (error: UnsatisfiedLinkError) {
            "VULKAN NATIVE ENUMERATION\nNative probe unavailable: " + error.message
        } catch (error: Exception) {
            "VULKAN NATIVE ENUMERATION\nProbe failed: " + error.message
        }
    }

    private external fun nativeVulkanReport(): String
    private external fun nativeCreateRuntime(): Long
    private external fun nativeDestroyRuntime(runtimeHandle: Long)
    private external fun nativeAttemptLoadPe(runtimeHandle: Long, fd: Int, fileSize: Long): String
    private external fun nativeLoadModuleSet(runtimeHandle: Long, rootName: String, moduleNames: Array<String>, fileDescriptors: IntArray, fileSizes: LongArray): String
    private external fun nativeBootstrapProcess(runtimeHandle: Long, apiSetData: ByteArray): String
    // Explicit bounded startup entry; not invoked by process bootstrap.
    private external fun nativeStartProcess(runtimeHandle: Long, instructionBudget: Long): String
    private external fun nativeResumeProcess(runtimeHandle: Long, instructionBudget: Long): String

    private fun buildDeviceReport(): String {
        val activityManager = getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val memory = ActivityManager.MemoryInfo().also(activityManager::getMemoryInfo)
        val powerManager = getSystemService(Context.POWER_SERVICE) as PowerManager
        val thermalStatus = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            when (powerManager.currentThermalStatus) {
                PowerManager.THERMAL_STATUS_NONE -> "None"
                PowerManager.THERMAL_STATUS_LIGHT -> "Light"
                PowerManager.THERMAL_STATUS_MODERATE -> "Moderate"
                PowerManager.THERMAL_STATUS_SEVERE -> "Severe"
                PowerManager.THERMAL_STATUS_CRITICAL -> "Critical"
                PowerManager.THERMAL_STATUS_EMERGENCY -> "Emergency"
                PowerManager.THERMAL_STATUS_SHUTDOWN -> "Shutdown"
                else -> "Unknown"
            }
        } else "Not available before Android 10"
        val batteryIntent = registerReceiver(null, android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED))
        val batteryTemperature = batteryIntent?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1) ?: -1
        val batteryTemperatureText = if (batteryTemperature >= 0) String.format(Locale.US, "%.1f C", batteryTemperature / 10.0) else "Not reported"
        val features = packageManager.systemAvailableFeatures.orEmpty()
        val glFeature = features.firstOrNull { it.name == null }
        val glVersion = glFeature?.reqGlEsVersion?.let { encoded -> "${encoded ushr 16}.${encoded and 0xffff}" } ?: "Not reported"
        val vulkanVersion = features.firstOrNull { it.name == "android.hardware.vulkan.version" }?.version?.let(::formatVulkanVersion) ?: "Not reported"
        val vulkanLevel = features.firstOrNull { it.name == "android.hardware.vulkan.level" }?.version?.toString() ?: "Not reported"
        fun mb(bytes: Long) = String.format(Locale.US, "%.0f MB", bytes / (1024.0 * 1024.0))

        return buildString {
            appendLine("DEVICE")
            appendLine("Manufacturer: ${Build.MANUFACTURER}")
            appendLine("Model: ${Build.MODEL}")
            appendLine("Device: ${Build.DEVICE}")
            appendLine()
            appendLine("ANDROID")
            appendLine("Release: ${Build.VERSION.RELEASE}")
            appendLine("API level: ${Build.VERSION.SDK_INT}")
            appendLine("Supported ABIs: ${Build.SUPPORTED_ABIS.joinToString()}")
            appendLine()
            appendLine("MEMORY")
            appendLine("Total RAM reported by OS: ${mb(memory.totalMem)}")
            appendLine("Available RAM at capture: ${mb(memory.availMem)}")
            appendLine("Low-memory state: ${memory.lowMemory}")
            appendLine("App memory class: ${activityManager.memoryClass} MB")
            appendLine("Large app memory class: ${activityManager.largeMemoryClass} MB")
            appendLine("Device reports low-RAM class: ${activityManager.isLowRamDevice}")
            appendLine()
            appendLine("THERMAL SNAPSHOT")
            appendLine("Android thermal status: $thermalStatus")
            appendLine("Battery temperature: $batteryTemperatureText")
            appendLine()
            appendLine("GRAPHICS CAPABILITIES (ANDROID FEATURE FLAGS)")
            appendLine("OpenGL ES: $glVersion")
            appendLine("Vulkan hardware version: $vulkanVersion")
            appendLine("Vulkan hardware level: $vulkanLevel")
            appendLine()
            appendLine("LIMITATIONS")
            appendLine("Native graphics section queries EGL/OpenGL ES and Vulkan device capabilities where available.")
            appendLine("This snapshot does not measure frame rate, sustained thermals, or SurrounDead compatibility.")
        } + "\n\n" + MemoryBudgetPlanner.buildReport(this)
    }

    private fun formatVulkanVersion(encoded: Int): String {
        val major = (encoded ushr 22) and 0x7f
        val minor = (encoded ushr 12) and 0x3ff
        val patch = encoded and 0xfff
        return "$major.$minor.$patch"
    }
}
