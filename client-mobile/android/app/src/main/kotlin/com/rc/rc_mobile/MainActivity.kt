package com.rc.rc_mobile

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private var audioTrack: AudioTrack? = null
    private val audioLock = Any()

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            "com.rc.rc_mobile/audio"
        ).setMethodCallHandler { call, result ->
            when (call.method) {
                "start" -> {
                    val sampleRate = call.argument<Int>("sampleRate") ?: 24000
                    startAudioTrack(sampleRate)
                    result.success(true)
                }
                "write" -> {
                    val bytes = call.argument<ByteArray>("pcm")
                    if (bytes != null && bytes.isNotEmpty()) {
                        writeAudioPcm(bytes)
                    }
                    result.success(true)
                }
                "stop" -> {
                    stopAudioTrack()
                    result.success(true)
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun startAudioTrack(sampleRate: Int) {
        synchronized(audioLock) {
            if (audioTrack != null) return
            val minBuf = AudioTrack.getMinBufferSize(
                sampleRate,
                AudioFormat.CHANNEL_OUT_MONO,
                AudioFormat.ENCODING_PCM_16BIT
            ).coerceAtLeast(3840)
            val track = AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build()
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(sampleRate)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                        .build()
                )
                .setBufferSizeInBytes(minBuf * 2)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .build()
            track.play()
            audioTrack = track
        }
    }

    private fun writeAudioPcm(bytes: ByteArray) {
        synchronized(audioLock) {
            val track = audioTrack ?: return
            try {
                track.write(bytes, 0, bytes.size, AudioTrack.WRITE_NON_BLOCKING)
            } catch (_: Throwable) {
                // Ignore transient AudioTrack write errors on device route switch
            }
        }
    }

    private fun stopAudioTrack() {
        synchronized(audioLock) {
            val track = audioTrack ?: return
            audioTrack = null
            try {
                track.pause()
                track.flush()
                track.stop()
                track.release()
            } catch (_: Throwable) {
            }
        }
    }

    override fun onDestroy() {
        stopAudioTrack()
        super.onDestroy()
    }
}
