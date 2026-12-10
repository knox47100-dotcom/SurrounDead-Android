package org.surroundead.android.probe

import android.app.ActivityManager
import android.content.Context
import android.os.Debug
import java.util.Locale

/**
 * Read-only memory snapshot and a conservative first-playable target for low-RAM devices.
 * The target is a profiling goal, not an enforced Android process limit.
 */
object MemoryBudgetPlanner {
    fun buildReport(context: Context): String {
        val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val system = ActivityManager.MemoryInfo().also(manager::getMemoryInfo)
        val process = Debug.MemoryInfo().also(Debug::getMemoryInfo)
        val runtime = Runtime.getRuntime()
        val totalMiB = system.totalMem / MIB
        val availableMiB = system.availMem / MIB
        val pssMiB = process.totalPss
        val javaUsedMiB = (runtime.totalMemory() - runtime.freeMemory()) / MIB
        val javaMaxMiB = runtime.maxMemory() / MIB
        val nativeHeapMiB = Debug.getNativeHeapAllocatedSize() / MIB
        val lowRam = manager.isLowRamDevice || totalMiB <= 3584L

        // This is an initial engineering target for profiling, not a guaranteed safe limit.
        val firstPlayablePssTargetMiB = if (lowRam) 1024 else 1536
        val texturePoolStartingPointMiB = if (lowRam) 64 else 128

        return buildString {
            appendLine("MEMORY BUDGET SNAPSHOT")
            appendLine("Physical RAM: $totalMiB MiB")
            appendLine("Currently available system RAM: $availableMiB MiB")
            appendLine("Android low-RAM device flag: ${manager.isLowRamDevice}")
            appendLine("Android app memory class: ${manager.memoryClass} MiB (Java heap guidance, not total native-process limit)")
            appendLine("Android large memory class: ${manager.largeMemoryClass} MiB")
            appendLine("Current process PSS: $pssMiB MiB")
            appendLine("Current Java heap used/max: $javaUsedMiB / $javaMaxMiB MiB")
            appendLine("Current native heap allocated: $nativeHeapMiB MiB")
            appendLine()
            appendLine("LOW-RAM PROFILE TARGET (PROVISIONAL)")
            appendLine("First playable process PSS target: <= $firstPlayablePssTargetMiB MiB")
            appendLine("Initial texture streaming pool target: $texturePoolStartingPointMiB MiB")
            appendLine("Render target to test first: 960x540, then 1280x720 only if stable")
            appendLine("World texture LOD target: 512-1024 px where asset quality allows")
            appendLine("Disable expensive optional effects first: real-time global illumination, ray tracing, high-cost shadows and motion blur")
            appendLine()
            appendLine("IMPORTANT")
            appendLine("These are profiling targets for a future native runtime, not settings applied to the Windows game.")
            appendLine("The current PSS value belongs to this diagnostics app, not SurrounDead.")
            appendLine("GPU allocations and driver memory may not be fully represented by Java heap or native heap counters.")
            appendLine("A stable 3 GB result must be measured during world loading, traversal, combat and long sessions.")
        }
    }

    private const val MIB = 1024L * 1024L
}
