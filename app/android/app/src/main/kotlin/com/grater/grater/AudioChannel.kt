package com.grater.grater

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import android.util.Log
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Instance-scoped offline WAV playback for the sound-effects toggle.
 * Lazily initializes and preloads on a background executor (zero cost when off).
 */
class AudioChannel(context: Context, messenger: BinaryMessenger) {
    companion object {
        private const val TAG = "AudioChannel"
        private const val CHANNEL = "com.grater.grater/audio"
        private val ALLOWED_SOUNDS = listOf("tap", "success")
    }

    private val appContext = context.applicationContext
    private val channel = MethodChannel(messenger, CHANNEL)
    private val executor = Executors.newSingleThreadExecutor()
    private val released = AtomicBoolean(false)
    private val lock = Any()

    private var pool: SoundPool? = null
    private var initStarted = false
    private val soundIds = mutableMapOf<String, Int>()
    private val readyIds = mutableSetOf<Int>()
    private val pendingPlayIds = mutableSetOf<Int>()
    private val pendingPlayNames = mutableSetOf<String>()

    init {
        channel.setMethodCallHandler { call, result ->
            if (call.method != "play") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            val name = call.argument<String>("name") ?: "tap"
            if (name !in ALLOWED_SOUNDS) {
                result.error("INVALID_SOUND", "Unknown sound name: $name", null)
                return@setMethodCallHandler
            }
            if (released.get()) {
                result.error("AUDIO_UNAVAILABLE", "Audio channel released", null)
                return@setMethodCallHandler
            }
            val playedOrQueued = playOrQueue(name)
            if (playedOrQueued) {
                result.success(null)
            } else {
                result.error("AUDIO_UNAVAILABLE", "Sound '$name' is not available", null)
            }
        }
    }

    private fun playOrQueue(name: String): Boolean {
        val shouldStartInit = synchronized(lock) {
            if (released.get()) return false
            val activePool = pool
            val sampleId = soundIds[name]
            if (activePool != null && sampleId != null) {
                if (sampleId in readyIds) {
                    activePool.play(sampleId, 0.7f, 0.7f, 1, 0, 1f)
                } else {
                    pendingPlayIds.add(sampleId)
                }
                return true
            }
            pendingPlayNames.add(name)
            if (!initStarted) {
                initStarted = true
                true
            } else {
                false
            }
        }
        if (shouldStartInit) {
            executor.execute { initAndPreload() }
        }
        return true
    }

    private fun initAndPreload() {
        if (released.get()) return
        val newPool = SoundPool.Builder()
            .setMaxStreams(2)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build(),
            )
            .build()

        newPool.setOnLoadCompleteListener { sp, sampleId, status ->
            synchronized(lock) {
                if (released.get() || sp !== pool) return@setOnLoadCompleteListener
                val shouldPlay = if (status == 0) {
                    readyIds.add(sampleId)
                    pendingPlayIds.remove(sampleId)
                } else {
                    pendingPlayIds.remove(sampleId)
                    Log.w(TAG, "SoundPool failed to load sampleId=$sampleId status=$status")
                    false
                }
                if (shouldPlay) {
                    sp.play(sampleId, 0.7f, 0.7f, 1, 0, 1f)
                }
            }
        }

        val loaded = mutableMapOf<String, Int>()
        for (name in ALLOWED_SOUNDS) {
            if (released.get()) {
                newPool.release()
                return
            }
            try {
                appContext.assets.openFd("flutter_assets/assets/sounds/$name.wav").use { afd ->
                    val id = newPool.load(afd, 1)
                    if (id != 0) {
                        loaded[name] = id
                    } else {
                        Log.w(TAG, "SoundPool.load returned 0 for $name")
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "Failed to preload sound asset '$name'", e)
            }
        }

        synchronized(lock) {
            if (released.get()) {
                newPool.release()
                return
            }
            pool = newPool
            soundIds.putAll(loaded)
            for (name in pendingPlayNames) {
                val id = soundIds[name] ?: continue
                if (id in readyIds) {
                    newPool.play(id, 0.7f, 0.7f, 1, 0, 1f)
                } else {
                    pendingPlayIds.add(id)
                }
            }
            pendingPlayNames.clear()
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        channel.setMethodCallHandler(null)
        val old = synchronized(lock) {
            soundIds.clear()
            readyIds.clear()
            pendingPlayIds.clear()
            pendingPlayNames.clear()
            val p = pool
            pool = null
            p
        }
        old?.release()
        executor.shutdown()
    }
}
