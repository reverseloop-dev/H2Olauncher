package com.h2o.launcher

import android.app.NativeActivity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import android.util.Log
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream

class MainActivity : NativeActivity() {

    private var firstResume = true

    private external fun nativeRequestExit()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Log.i(TAG, "onCreate")
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (
            intent.getBooleanExtra("h2o_recreate", false) &&
            (applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0
        ) {
            recreate()
            return
        }
        Bridge.requestHome()
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        Log.i(TAG, "onUserLeaveHint")
    }

    override fun onResume() {
        super.onResume()
        Log.i(TAG, "onResume")
        firstResume = false
        Bridge.clearCameraAdminPending()
    }

    override fun onPause() {
        Log.i(TAG, "onPause")
        Bridge.stopAudioRecording()
        Bridge.pauseAudioForLifecycle()
        super.onPause()
    }

    override fun onStop() {
        Log.i(TAG, "onStop changing=${isChangingConfigurations} finishing=$isFinishing")
        super.onStop()
    }

    override fun onDestroy() {
        Log.i(TAG, "onDestroy changing=${isChangingConfigurations} finishing=$isFinishing")
        runCatching { nativeRequestExit() }
            .onFailure { Log.w(TAG, "nativeRequestExit unavailable", it) }
        Bridge.stopAudioRecording()
        // winit 0.30 ignores MainEvent::Destroy, so the native event loop never
        // exits and android-activity blocks in onDestroy (black screen + ANR).
        // A watchdog restarts the process cleanly instead of hanging forever.
        Thread {
            Thread.sleep(700)
            Log.w(TAG, "watchdog: riavvio processo dopo onDestroy")
            Runtime.getRuntime().exit(0)
        }.start()
        super.onDestroy()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQUEST_SEARCH_FOLDER) {
            val uri = if (resultCode == RESULT_OK) data?.data else null
            Bridge.setPickedSearchFolderFromUri(this, uri)
            return
        }
        if (requestCode != REQUEST_BACKGROUND) return
        if (resultCode != RESULT_OK) {
            Bridge.requestHome()
            return
        }
        val uri = data?.data ?: run {
            Bridge.requestHome()
            return
        }

        Thread {
            runCatching {
                val bytes = contentResolver.openInputStream(uri)?.use { input ->
                    val output = ByteArrayOutputStream()
                    val buffer = ByteArray(64 * 1024)
                    var total = 0
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        total += read
                        if (total > 30 * 1024 * 1024) {
                            throw IllegalStateException("background too large")
                        }
                        output.write(buffer, 0, read)
                    }
                    output.toByteArray()
                } ?: return@runCatching
                if (bytes.size > 30 * 1024 * 1024) {
                    Log.w(TAG, "background too large: ${bytes.size} bytes")
                    return@runCatching
                }

                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                    Log.w(TAG, "background decode bounds failed")
                    return@runCatching
                }

                var sample = 1
                while (bounds.outWidth / sample > 2048 || bounds.outHeight / sample > 2048) {
                    sample *= 2
                }

                val options = BitmapFactory.Options().apply { inSampleSize = sample }
                val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
                    ?: return@runCatching

                val maxSide = maxOf(decoded.width, decoded.height)
                val scaled = if (maxSide > 2048) {
                    val width = (decoded.width * 2048.0 / maxSide).toInt().coerceAtLeast(1)
                    val height = (decoded.height * 2048.0 / maxSide).toInt().coerceAtLeast(1)
                    Bitmap.createScaledBitmap(decoded, width, height, true)
                } else {
                    decoded
                }

                val image = File(filesDir, "background.img")
                FileOutputStream(image).use { output ->
                    scaled.compress(Bitmap.CompressFormat.JPEG, 90, output)
                }
                if (scaled !== decoded) scaled.recycle()
                decoded.recycle()

                File(filesDir, "background.stamp")
                    .writeText(System.currentTimeMillis().toString())
                Log.i(TAG, "background saved: ${image.length()} bytes")
            }.onFailure { Log.e(TAG, "background pick failed", it) }
        }.start()
    }

    companion object {
        private const val TAG = "H2O"
        const val REQUEST_BACKGROUND = 4242
        const val REQUEST_SEARCH_FOLDER = 4243

        init {
            runCatching { System.loadLibrary("h2o") }
                .onFailure { Log.w(TAG, "libh2o load failed", it) }
        }

        @JvmStatic
        fun pickBackground(activity: android.app.Activity) {
            val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                Intent(MediaStore.ACTION_PICK_IMAGES).setType("image/*")
            } else {
                Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "image/*"
                }
            }
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            runCatching {
                activity.startActivityForResult(intent, REQUEST_BACKGROUND)
            }.onFailure {
                Log.e(TAG, "background picker unavailable", it)
            }
        }
    }
}
