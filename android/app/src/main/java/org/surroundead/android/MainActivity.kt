package org.surroundead.android

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.BatteryManager
import android.os.PowerManager
import android.os.Bundle
import android.app.ActivityManager
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.util.Locale

class MainActivity : Activity() {
    companion object {
        private val nativeProbeAvailable: Boolean = try {
            System.loadLibrary("deviceprobe")
            true
        } catch (_: UnsatisfiedLinkError) {
            false
        }
    }

    private lateinit var report: String

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        report = buildDeviceReport() + "\n\n" + buildNativeVulkanReport()

        val content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 28, 24, 28)
        }

        val title = TextView(this).apply {
            text = "SurrounDead Android — Device Probe"
            textSize = 22f
            gravity = Gravity.CENTER
        }

        val status = TextView(this).apply {
            text = "Research build only. This app is not the game and does not contain Unreal Engine."
            textSize = 14f
            gravity = Gravity.CENTER
            setPadding(0, 12, 0, 20)
        }

        val details = TextView(this).apply {
            text = report
            textSize = 13f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextIsSelectable(true)
        }

        val refresh = Button(this).apply {
            text = "Refresh device report"
            setOnClickListener {
                report = buildDeviceReport() + "\\n\\n" + buildNativeVulkanReport()
                details.text = report
            }
        }

        val copy = Button(this).apply {
            text = "Copy device report"
            setOnClickListener {
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText("SurrounDead Android device report", report))
                Toast.makeText(this@MainActivity, "Device report copied", Toast.LENGTH_SHORT).show()
            }
        }

        content.addView(title)
        content.addView(status)
        content.addView(details)
        content.addView(refresh)
        content.addView(copy)

        setContentView(ScrollView(this).apply {
            isFillViewport = true
            addView(content)
        })
    }

    private fun buildNativeVulkanReport(): String {
        if (!nativeProbeAvailable) {
            return "VULKAN NATIVE ENUMERATION\nNative Vulkan library was not loaded."
        }
        return try {
            nativeVulkanReport()
        } catch (error: UnsatisfiedLinkError) {
            "VULKAN NATIVE ENUMERATION\nNative probe unavailable: " + error.message
        } catch (error: Exception) {
            "VULKAN NATIVE ENUMERATION\nProbe failed: " + error.message
        }
    }

    private external fun nativeVulkanReport(): String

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
        } else {
            "Not available before Android 10"
        }
        val batteryIntent = registerReceiver(null, android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED))
        val batteryTemperature = batteryIntent?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, -1) ?: -1
        val batteryTemperatureText = if (batteryTemperature >= 0) {
            String.format(Locale.US, "%.1f C", batteryTemperature / 10.0)
        } else {
            "Not reported"
        }
        val features = packageManager.systemAvailableFeatures.orEmpty()

        val glFeature = features.firstOrNull { it.name == null }
        val glVersion = glFeature?.reqGlEsVersion?.let { encoded ->
            "${encoded ushr 16}.${encoded and 0xffff}"
        } ?: "Not reported"

        val vulkanVersion = features.firstOrNull {
            it.name == "android.hardware.vulkan.version"
        }?.version?.let(::formatVulkanVersion) ?: "Not reported"

        val vulkanLevel = features.firstOrNull {
            it.name == "android.hardware.vulkan.level"
        }?.version?.toString() ?: "Not reported"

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
            appendLine("The native graphics section queries EGL/OpenGL ES vendor, renderer, version and extensions, plus Vulkan physical-device name, vendor, API/driver version, memory heaps, core limits, queue families and device extensions when drivers are available.")
            appendLine("The report does not measure frame rate, sustained thermals, or SurrounDead compatibility.")
            appendLine("This report is a capability snapshot, not proof that SurrounDead or Unreal Engine runs.")
        }
    }

    private fun formatVulkanVersion(encoded: Int): String {
        val major = (encoded ushr 22) and 0x7f
        val minor = (encoded ushr 12) and 0x3ff
        val patch = encoded and 0xfff
        return "$major.$minor.$patch"
    }
}
