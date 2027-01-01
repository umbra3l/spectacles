package com.umbra3l.spectacles.nativeapp

import android.content.Context
import com.umbra3l.spectacles.core.SpectaclesCore

/**
 * Holds the single [SpectaclesCore] for the process, opening it on first use so
 * the disk work never happens on the main thread. All core methods block; call
 * them from `Dispatchers.IO`.
 */
class CoreHolder(context: Context) {
    private val dataDir = context.applicationContext.dataDir.absolutePath
    private val lock = Any()

    @Volatile
    private var core: SpectaclesCore? = null

    fun get(): SpectaclesCore =
        core ?: synchronized(lock) { core ?: SpectaclesCore(dataDir).also { core = it } }
}
