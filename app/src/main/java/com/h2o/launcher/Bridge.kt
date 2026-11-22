package com.h2o.launcher

import android.app.Activity
import android.app.ActivityManager
import android.app.AppOpsManager
import android.app.WallpaperManager
import android.app.admin.DevicePolicyManager
import android.app.usage.UsageStatsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.net.TrafficStats
import android.os.BatteryManager
import android.os.Build
import android.os.Debug
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.provider.Settings
import android.util.Log
import android.view.WindowInsets
import org.json.JSONArray
import org.json.JSONObject
import org.vosk.Model
import org.vosk.Recognizer
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.text.Collator
import java.text.Normalizer
import java.text.SimpleDateFormat
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Date
import java.util.Locale

/**
 * Minimal platform bridge called from Rust through JNI.
 * Everything UI/state related lives in Rust; this class only exposes Android APIs.
 */
object Bridge {

    private const val TAG = "H2O"
    @Volatile private var homeRequests = 0L
    private var recorder: MediaRecorder? = null
    private var recorderFile: File? = null
    private var player: MediaPlayer? = null
    private var playingName: String? = null
    private var preparingName: String? = null
    @Volatile private var transcriptionStatus = 0
    @Volatile private var transcriptionText = ""
    @Volatile private var transcriptionError: String? = null
    private var voskModel: Model? = null
    private val voskLock = Any()
    private val mainHandler = Handler(Looper.getMainLooper())

    @JvmStatic
    fun loadApps(context: Context): String {
        val pm = context.packageManager
        val seen = LinkedHashMap<String, JSONObject>()

        fun add(packageName: String, activityName: String, label: String) {
            val key = "$packageName/$activityName"
            if (seen.containsKey(key)) return
            seen[key] = JSONObject()
                .put("label", label)
                .put("package", packageName)
                .put("activity", activityName)
                .put("letter", letterOf(label).toString())
        }

        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)

        val queried = runCatching { pm.queryIntentActivities(intent, 0) }
        queried.exceptionOrNull()?.let { Log.e(TAG, "queryIntentActivities failed", it) }
        val resolved = queried.getOrNull().orEmpty()
        Log.i(TAG, "queryIntentActivities=${resolved.size}")

        resolved.forEach { resolveInfo ->
                val activityInfo = resolveInfo.activityInfo ?: return@forEach
                val packageName = activityInfo.packageName ?: return@forEach
                val activityName = activityInfo.name ?: return@forEach
                if (packageName == context.packageName) return@forEach
                val label = runCatching { resolveInfo.loadLabel(pm)?.toString() }
                    .getOrNull()
                    ?.trim()
                    ?.takeIf { it.isNotEmpty() }
                    ?: packageName
                add(packageName, activityName, label)
            }

        // Fallback for OEMs / Android 11+ package visibility edge cases.
        if (seen.isEmpty()) {
            val installed = runCatching { pm.getInstalledPackages(0) }
            installed.exceptionOrNull()?.let { Log.e(TAG, "getInstalledPackages failed", it) }
            val packages = installed.getOrNull().orEmpty()
            Log.i(TAG, "fallback installedPackages=${packages.size}")
            packages.forEach { packageInfo ->
                    val packageName = packageInfo.packageName ?: return@forEach
                    if (packageName == context.packageName) return@forEach
                    val launchIntent = runCatching { pm.getLaunchIntentForPackage(packageName) }
                        .getOrNull()
                        ?: return@forEach
                    val component = launchIntent.component ?: return@forEach
                    val appInfo = packageInfo.applicationInfo ?: return@forEach
                    val label = runCatching {
                        pm.getApplicationLabel(appInfo).toString()
                    }.getOrNull()
                        ?.trim()
                        ?.takeIf { it.isNotEmpty() }
                        ?: packageName
                    add(component.packageName, component.className, label)
                }
        }

        val items = seen.values.sortedWith(
            compareBy(Collator.getInstance(Locale.getDefault())) { it.getString("label") }
        )
        Log.i(TAG, "apps=${items.size}")
        return JSONArray(items).toString()
    }

    @JvmStatic
    fun iconPng(context: Context, packageName: String, activityName: String): ByteArray? =
        runCatching {
            val drawable: Drawable = context.packageManager
                .getActivityIcon(ComponentName(packageName, activityName))
            val size = 128
            val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            drawable.setBounds(0, 0, size, size)
            drawable.draw(canvas)
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            bitmap.recycle()
            out.toByteArray()
        }.getOrNull()

    @JvmStatic
    fun wallpaperPng(context: Context): ByteArray? =
        runCatching {
            val drawable = WallpaperManager.getInstance(context).drawable ?: return@runCatching null
            val maxSide = 1080
            val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: 1080
            val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: 1920
            val scale = minOf(1f, maxSide.toFloat() / maxOf(w, h))
            val bw = (w * scale).toInt().coerceAtLeast(1)
            val bh = (h * scale).toInt().coerceAtLeast(1)
            val bitmap = Bitmap.createBitmap(bw, bh, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            drawable.setBounds(0, 0, bw, bh)
            drawable.draw(canvas)
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.JPEG, 88, out)
            bitmap.recycle()
            out.toByteArray()
        }.getOrNull()

    @JvmStatic
    fun launch(context: Context, packageName: String, activityName: String): Boolean =
        runCatching {
            val intent = Intent(Intent.ACTION_MAIN).apply {
                addCategory(Intent.CATEGORY_LAUNCHER)
                component = ComponentName(packageName, activityName)
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED
            }
            context.startActivity(intent)
            true
        }.getOrDefault(false)

    @JvmStatic
    fun timeString(): String {
        val now = LocalDateTime.now()
        val time = now.format(DateTimeFormatter.ofPattern("HH:mm"))
        val date = now
            .format(DateTimeFormatter.ofPattern("dd MMM yy", Locale.getDefault()))
            .uppercase(Locale.getDefault())
        return "$time|$date"
    }

    @JvmStatic
    fun insets(context: Context): String {
        val activity = context as? Activity ?: return "0,0,0,0"
        val decor = activity.window?.decorView ?: return "0,0,0,0"
        val insets = decor.rootWindowInsets ?: return "0,0,0,0"
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return "0,0,0,0"

        val top = if (insets.isVisible(WindowInsets.Type.statusBars())) {
            insets.getInsets(WindowInsets.Type.statusBars()).top
        } else {
            0
        }
        val bottom = if (insets.isVisible(WindowInsets.Type.navigationBars())) {
            insets.getInsets(WindowInsets.Type.navigationBars()).bottom
        } else {
            0
        }
        return "0,$top,0,$bottom"
    }

    @JvmStatic
    fun keyboardInset(context: Context): Int {
        val activity = context as? Activity ?: return 0
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return 0
        val insets = activity.window?.decorView?.rootWindowInsets ?: return 0
        return if (insets.isVisible(WindowInsets.Type.ime())) {
            insets.getInsets(WindowInsets.Type.ime()).bottom
        } else {
            0
        }
    }

    @JvmStatic
    fun pickBackground(context: Context) {
        val activity = context as? Activity ?: return
        MainActivity.pickBackground(activity)
    }

    @JvmStatic
    fun customBackground(context: Context): ByteArray? =
        runCatching {
            java.io.File(context.filesDir, "background.img").readBytes()
        }.getOrNull()

    @JvmStatic
    fun backgroundStamp(context: Context): Long =
        runCatching {
            java.io.File(context.filesDir, "background.stamp").lastModified()
        }.getOrDefault(0L)

    @JvmStatic
    fun applyBuiltinBackground(context: Context, name: String): Boolean {
        if (name !in builtinWallpapers) return false
        val app = context.applicationContext
        Thread {
            runCatching {
                val bytes = app.assets.open("wallpapers/$name").use { input ->
                    val output = ByteArrayOutputStream()
                    input.copyTo(output)
                    output.toByteArray()
                }
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
                    return@runCatching
                }
                var sample = 1
                while (bounds.outWidth / sample > 2048 || bounds.outHeight / sample > 2048) {
                    sample *= 2
                }
                val decoded = BitmapFactory.decodeByteArray(
                    bytes,
                    0,
                    bytes.size,
                    BitmapFactory.Options().apply { inSampleSize = sample },
                ) ?: return@runCatching
                val maxSide = maxOf(decoded.width, decoded.height)
                val scaled = if (maxSide > 2048) {
                    val width = (decoded.width * 2048.0 / maxSide).toInt().coerceAtLeast(1)
                    val height = (decoded.height * 2048.0 / maxSide).toInt().coerceAtLeast(1)
                    Bitmap.createScaledBitmap(decoded, width, height, true)
                } else {
                    decoded
                }
                FileOutputStream(File(app.filesDir, "background.img")).use { output ->
                    scaled.compress(Bitmap.CompressFormat.JPEG, 90, output)
                }
                if (scaled !== decoded) scaled.recycle()
                decoded.recycle()
                File(app.filesDir, "background.stamp")
                    .writeText(System.currentTimeMillis().toString())
            }.onFailure { Log.e(TAG, "applyBuiltinBackground failed", it) }
        }.start()
        return true
    }

    private val builtinWallpapers = setOf(
        "acqua.jpg",
        "arcobaleno.jpg",
        "mare.jpg",
        "spiaggia.jpg",
        "tramonto.jpg",
    )

    private var cpuLastTotal = 0L
    private var cpuLastIdle = 0L
    private val cpuLock = Any()
    private var netLastTx = -1L
    private var netLastRx = -1L
    private var netLastTime = 0L
    private val netLock = Any()

    @JvmStatic
    fun resourceSnapshot(context: Context): String {
        val app = context.applicationContext
        val result = JSONObject()

        var cpu = 0.0
        runCatching {
            val line = File("/proc/stat").readLines().firstOrNull { it.startsWith("cpu ") }
            val parts = line?.trim()?.split(Regex("\\s+")) ?: emptyList()
            val counters = parts.drop(1).take(8).mapNotNull { it.toLongOrNull() }
            if (counters.size == 8) {
                val idle = counters[3] + counters[4] // idle + iowait
                val total = counters.sum()
                synchronized(cpuLock) {
                    val totalDelta = total - cpuLastTotal
                    val idleDelta = idle - cpuLastIdle
                    if (totalDelta > 0 && cpuLastTotal > 0) {
                        cpu = (1.0 - idleDelta.toDouble() / totalDelta).coerceIn(0.0, 1.0) * 100.0
                    }
                    cpuLastTotal = total
                    cpuLastIdle = idle
                }
            }
        }
        result.put("cpu", cpu)

        runCatching {
            val tx = TrafficStats.getTotalTxBytes()
            val rx = TrafficStats.getTotalRxBytes()
            var up = 0.0
            var down = 0.0
            if (tx >= 0L && rx >= 0L) {
                val nowMs = System.currentTimeMillis()
                synchronized(netLock) {
                    if (netLastTime > 0L && nowMs > netLastTime) {
                        val seconds = (nowMs - netLastTime) / 1000.0
                        up = ((tx - netLastTx).coerceAtLeast(0L)) / seconds
                        down = ((rx - netLastRx).coerceAtLeast(0L)) / seconds
                    }
                    netLastTx = tx
                    netLastRx = rx
                    netLastTime = nowMs
                }
            }
            result.put("upBps", up)
            result.put("downBps", down)
        }.onFailure {
            result.put("upBps", 0.0)
            result.put("downBps", 0.0)
        }

        runCatching {
            val manager = app.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            val info = ActivityManager.MemoryInfo()
            manager.getMemoryInfo(info)
            result.put("memTotal", info.totalMem)
            result.put("memAvail", info.availMem)
            result.put("lowMemory", info.lowMemory)
        }

        runCatching {
            val stat = StatFs(app.filesDir.absolutePath)
            result.put("storageTotal", stat.blockCountLong * stat.blockSizeLong)
            result.put("storageFree", stat.availableBlocksLong * stat.blockSizeLong)
            result.put("cacheSize", directorySize(app.cacheDir))
        }

        runCatching {
            val info = Debug.MemoryInfo()
            Debug.getMemoryInfo(info)
            result.put("ownPss", info.totalPss.toLong() * 1024L)
        }

        runCatching {
            val intent = app.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            val level = intent?.getIntExtra(BatteryManager.EXTRA_LEVEL, -1) ?: -1
            val scale = intent?.getIntExtra(BatteryManager.EXTRA_SCALE, 100) ?: 100
            val temperature = (intent?.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, 0) ?: 0) / 10.0
            val status = intent?.getIntExtra(BatteryManager.EXTRA_STATUS, -1) ?: -1
            result.put("batteryLevel", if (scale > 0) level * 100.0 / scale else -1.0)
            result.put("batteryTemp", temperature)
            result.put(
                "charging",
                status == BatteryManager.BATTERY_STATUS_CHARGING ||
                    status == BatteryManager.BATTERY_STATUS_FULL,
            )
        }

        runCatching {
            val audio = app.getSystemService(Context.AUDIO_SERVICE) as AudioManager
            result.put("micMuted", audio.isMicrophoneMute)
        }.onFailure { result.put("micMuted", false) }

        runCatching {
            val policy = app.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
            val admin = ComponentName(app, H2ODeviceAdmin::class.java)
            val active = policy.isAdminActive(admin)
            result.put("cameraAdmin", active)
            result.put("cameraDisabled", if (active) policy.getCameraDisabled(admin) else false)
        }.onFailure {
            result.put("cameraAdmin", false)
            result.put("cameraDisabled", false)
        }

        runCatching {
            val power = app.getSystemService(Context.POWER_SERVICE) as PowerManager
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                result.put("thermal", power.currentThermalStatus)
            }
        }

        val usageGranted = runCatching {
            val appOps = app.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
            appOps.checkOpNoThrow(
                AppOpsManager.OPSTR_GET_USAGE_STATS,
                android.os.Process.myUid(),
                app.packageName,
            ) == AppOpsManager.MODE_ALLOWED
        }.getOrDefault(false)
        result.put("usageGranted", usageGranted)

        var topAppLabel = ""
        runCatching {
            val usage = app.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
            val now = System.currentTimeMillis()
            val stats = usage.queryUsageStats(
                UsageStatsManager.INTERVAL_DAILY,
                now - 24L * 60L * 60L * 1000L,
                now,
            ) ?: emptyList()
            val recent = stats
                .filter {
                    it.totalTimeInForeground > 0L &&
                        it.packageName != app.packageName
                }
                .sortedByDescending { it.totalTimeInForeground }
                .take(5)
            topAppLabel = recent.firstOrNull()?.let {
                appLabel(app, it.packageName)
            } ?: ""
            val apps = JSONArray()
            for (stat in recent) {
                val label = appLabel(app, stat.packageName)
                apps.put(
                    JSONObject()
                        .put("label", label)
                        .put("package", stat.packageName)
                        .put("ms", stat.totalTimeInForeground),
                )
            }
            result.put("apps", apps)
        }.onFailure {
            result.put("apps", JSONArray())
        }
        result.put("currentApp", topAppLabel)

        return result.toString()
    }

    private fun appLabel(context: Context, packageName: String): String {
        return runCatching {
            val info = context.packageManager.getApplicationInfo(packageName, 0)
            context.packageManager.getApplicationLabel(info).toString()
        }.getOrDefault(packageName)
    }

    private fun directorySize(directory: File): Long {
        if (!directory.exists()) return 0L
        var total = 0L
        var visited = 0
        directory.walkTopDown()
            .onEnter { visited++; visited < 5000 }
            .forEach { file ->
                if (file.isFile) total += file.length()
            }
        return total
    }

    @JvmStatic
    fun setMicrophoneMute(context: Context, mute: Boolean): Boolean {
        val app = context.applicationContext
        val audio = app.getSystemService(Context.AUDIO_SERVICE) as AudioManager
        return runCatching {
            audio.isMicrophoneMute = mute
            audio.isMicrophoneMute == mute
        }.getOrElse {
            Log.w(TAG, "setMicrophoneMute failed", it)
            false
        }
    }

    @JvmStatic
    fun setCameraDisabled(context: Context, disabled: Boolean): Boolean {
        val app = context.applicationContext
        val policy = app.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
        val admin = ComponentName(app, H2ODeviceAdmin::class.java)
        if (!policy.isAdminActive(admin)) return false
        return runCatching {
            policy.setCameraDisabled(admin, disabled)
            policy.getCameraDisabled(admin) == disabled
        }.getOrElse {
            Log.w(TAG, "setCameraDisabled failed", it)
            false
        }
    }

    @JvmStatic
    fun requestCameraAdmin(context: Context) {
        val admin = ComponentName(context, H2ODeviceAdmin::class.java)
        val intent = Intent(DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN).apply {
            putExtra(DevicePolicyManager.EXTRA_DEVICE_ADMIN, admin)
            putExtra(
                DevicePolicyManager.EXTRA_ADD_EXPLANATION,
                "Serve a H2O per bloccare la fotocamera dal pannello Risorse.",
            )
        }
        cameraAdminPending = true
        runCatching {
            if (context is Activity) {
                context.startActivity(intent)
            } else {
                context.startActivity(
                    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
        }.onFailure {
            cameraAdminPending = false
            Log.w(TAG, "requestCameraAdmin failed", it)
        }
    }

    @Volatile private var cameraAdminPending = false

    @JvmStatic
    fun isCameraAdminPending(): Boolean = cameraAdminPending

    @JvmStatic
    fun clearCameraAdminPending() {
        cameraAdminPending = false
    }

    @JvmStatic
    fun openUsageAccess(context: Context) {
        val activity = context as? Activity ?: return
        runCatching {
            activity.startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
        }.onFailure { Log.w(TAG, "openUsageAccess failed", it) }
    }

    @JvmStatic
    fun openCameraPrivacy(context: Context) {
        val activity = context as? Activity ?: return
        val intent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            Intent(Settings.ACTION_PRIVACY_SETTINGS)
        } else {
            Intent(Settings.ACTION_SECURITY_SETTINGS)
        }
        runCatching { activity.startActivity(intent) }
            .onFailure { Log.w(TAG, "openCameraPrivacy failed", it) }
    }

    @JvmStatic
    fun removeH2OAdminIfActive(context: Context) {
        val app = context.applicationContext
        runCatching {
            val policy =
                app.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
            val admin = ComponentName(app, H2ODeviceAdmin::class.java)
            if (policy.isAdminActive(admin)) {
                policy.removeActiveAdmin(admin)
            }
        }.onFailure { Log.w(TAG, "removeH2OAdminIfActive failed", it) }
    }

    @JvmStatic
    fun transcribeAudioNote(context: Context, name: String): Boolean {
        if (transcriptionStatus == 1) return false
        val app = context.applicationContext
        val file = File(app.filesDir, "notes/$name")
        if (!file.exists() || file.length() == 0L) {
            transcriptionStatus = 3
            transcriptionError = "File audio non valido"
            return false
        }

        transcriptionStatus = 1
        transcriptionText = ""
        transcriptionError = null
        Thread {
            var recognizer: Recognizer? = null
            try {
                val model = ensureVoskModel(app)
                recognizer = Recognizer(model, 16_000.0f)
                val pcm = decodeToPcm16k(file)
                val buffer = ShortArray(4096)
                var offset = 0
                while (offset < pcm.size && transcriptionStatus == 1) {
                    val count = minOf(buffer.size, pcm.size - offset)
                    System.arraycopy(pcm, offset, buffer, 0, count)
                    recognizer.acceptWaveForm(buffer, count)
                    offset += count
                }
                if (transcriptionStatus == 1) {
                    val text = JSONObject(recognizer.finalResult)
                        .optString("text", "")
                        .trim()
                    transcriptionText = text
                    finishTranscription(if (text.isBlank()) 3 else 2)
                }
            } catch (error: Throwable) {
                Log.e(TAG, "transcribeAudioNote failed", error)
                transcriptionError = "Trascrizione non riuscita: ${error.message ?: "errore"}"
                finishTranscription(3)
            } finally {
                runCatching { recognizer?.close() }
            }
        }.start()
        return true
    }

    private fun ensureVoskModel(context: Context): Model {
        synchronized(voskLock) {
            voskModel?.let { return it }
            val target = File(context.filesDir, "vosk-model-it")
            if (!File(target, "am/final.mdl").exists()) {
                target.deleteRecursively()
                copyAssetDir(context, "model-it", target)
            }
            val model = Model(target.absolutePath)
            voskModel = model
            return model
        }
    }

    private fun copyAssetDir(context: Context, assetPath: String, target: File) {
        val children = context.assets.list(assetPath) ?: emptyArray()
        if (children.isEmpty()) {
            target.parentFile?.mkdirs()
            context.assets.open(assetPath).use { input ->
                target.outputStream().use { output -> input.copyTo(output) }
            }
            return
        }
        target.mkdirs()
        for (child in children) {
            copyAssetDir(context, "$assetPath/$child", File(target, child))
        }
    }

    private fun decodeToPcm16k(file: File): ShortArray {
        val extractor = MediaExtractor()
        extractor.setDataSource(file.absolutePath)
        var trackIndex = -1
        var format: MediaFormat? = null
        for (index in 0 until extractor.trackCount) {
            val candidate = extractor.getTrackFormat(index)
            val mime = candidate.getString(MediaFormat.KEY_MIME) ?: continue
            if (mime.startsWith("audio/")) {
                trackIndex = index
                format = candidate
                break
            }
        }
        if (trackIndex < 0 || format == null) {
            extractor.release()
            throw IllegalStateException("Traccia audio assente")
        }
        extractor.selectTrack(trackIndex)
        val mime = format.getString(MediaFormat.KEY_MIME)!!
        val codec = MediaCodec.createDecoderByType(mime)
        codec.configure(format, null, null, 0)
        codec.start()

        var sampleRate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
        val pcmBytes = ByteArrayOutputStream()
        val info = MediaCodec.BufferInfo()
        var inputDone = false
        var outputDone = false
        try {
            while (!outputDone) {
                if (!inputDone) {
                    val inputIndex = codec.dequeueInputBuffer(10_000)
                    if (inputIndex >= 0) {
                        val buffer = codec.getInputBuffer(inputIndex)!!
                        val size = extractor.readSampleData(buffer, 0)
                        if (size < 0) {
                            codec.queueInputBuffer(
                                inputIndex,
                                0,
                                0,
                                0,
                                MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                            )
                            inputDone = true
                        } else {
                            codec.queueInputBuffer(
                                inputIndex,
                                0,
                                size,
                                extractor.sampleTime,
                                0,
                            )
                            extractor.advance()
                        }
                    }
                }
                val outputIndex = codec.dequeueOutputBuffer(info, 10_000)
                if (outputIndex >= 0) {
                    if (info.size > 0) {
                        val buffer = codec.getOutputBuffer(outputIndex)!!
                        buffer.position(info.offset)
                        buffer.limit(info.offset + info.size)
                        val chunk = ByteArray(info.size)
                        buffer.get(chunk)
                        pcmBytes.write(chunk)
                    }
                    codec.releaseOutputBuffer(outputIndex, false)
                    if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                        outputDone = true
                    }
                } else if (outputIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    val outputFormat = codec.outputFormat
                    sampleRate = outputFormat.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                    channels = outputFormat.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                }
            }
        } finally {
            runCatching { codec.stop() }
            codec.release()
            extractor.release()
        }

        val bytes = pcmBytes.toByteArray()
        val frameCount = bytes.size / 2 / channels
        if (frameCount == 0) throw IllegalStateException("Audio vuoto")
        val mono = ShortArray(frameCount)
        var byteIndex = 0
        for (frame in 0 until frameCount) {
            var accumulator = 0
            for (channel in 0 until channels) {
                val low = bytes[byteIndex].toInt() and 0xFF
                val high = bytes[byteIndex + 1].toInt()
                accumulator += (high shl 8) or low
                byteIndex += 2
            }
            mono[frame] = (accumulator / channels).toShort()
        }
        if (sampleRate == 16_000) return mono

        val outLength = (frameCount.toLong() * 16_000 / sampleRate)
            .toInt()
            .coerceAtLeast(1)
        val out = ShortArray(outLength)
        for (index in 0 until outLength) {
            val position = index.toDouble() * sampleRate / 16_000.0
            val first = position.toInt().coerceIn(0, frameCount - 1)
            val second = (first + 1).coerceAtMost(frameCount - 1)
            val fraction = position - first
            out[index] =
                (mono[first] * (1.0 - fraction) + mono[second] * fraction).toInt().toShort()
        }
        return out
    }

    private fun finishTranscription(state: Int) {
        transcriptionStatus = if (state == 2 && transcriptionText.isBlank()) 3 else state
        if (transcriptionStatus == 3 && transcriptionError == null) {
            transcriptionError = "Trascrizione vuota"
        }
    }

    @JvmStatic
    fun speechTranscriptionState(): Int = transcriptionStatus

    @JvmStatic
    fun transcriptionResult(): String? =
        if (transcriptionStatus == 2) transcriptionText else null

    @JvmStatic
    fun transcriptionError(): String? =
        if (transcriptionStatus == 3) transcriptionError else null

    @JvmStatic
    fun clearTranscription() {
        transcriptionStatus = 0
        transcriptionText = ""
        transcriptionError = null
    }

    @JvmStatic
    fun filesDir(context: Context): String = context.filesDir.absolutePath

    @JvmStatic
    fun requestHome() {
        homeRequests++
    }

    @JvmStatic
    fun homeRequestCount(): Long = homeRequests

    @JvmStatic
    fun startAudioRecording(context: Context): String? {
        if (context.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)
            != PackageManager.PERMISSION_GRANTED
        ) {
            (context as? Activity)?.requestPermissions(
                arrayOf(android.Manifest.permission.RECORD_AUDIO),
                5001,
            )
            return null
        }

        val directory = File(context.filesDir, "notes").apply { mkdirs() }
        val name = "audio_${System.currentTimeMillis()}.m4a"
        val file = File(directory, name)

        return runCatching {
            val mediaRecorder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                MediaRecorder(context)
            } else {
                @Suppress("DEPRECATION")
                MediaRecorder()
            }
            mediaRecorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            mediaRecorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            mediaRecorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            mediaRecorder.setAudioEncodingBitRate(96_000)
            mediaRecorder.setAudioSamplingRate(44_100)
            mediaRecorder.setOutputFile(file.absolutePath)
            mediaRecorder.prepare()
            mediaRecorder.start()
            recorder = mediaRecorder
            recorderFile = file
            name
        }.getOrElse { error ->
            Log.e(TAG, "startAudioRecording failed", error)
            runCatching { recorder?.release() }
            recorder = null
            recorderFile = null
            file.delete()
            null
        }
    }

    @JvmStatic
    fun stopAudioRecording(): String? {
        val file = recorderFile ?: return null
        val name = runCatching {
            recorder?.stop()
            file.name
        }.getOrElse { error ->
            Log.e(TAG, "stopAudioRecording failed", error)
            file.delete()
            null
        }
        runCatching { recorder?.release() }
        recorder = null
        recorderFile = null
        return name
    }

    @JvmStatic
    fun listAudioNotes(context: Context): String {
        val directory = File(context.filesDir, "notes")
        val formatter = SimpleDateFormat("dd MMM HH:mm", Locale.getDefault())
        val items = JSONArray()
        directory.listFiles()
            ?.filter { it.isFile && it.name.endsWith(".m4a") }
            ?.sortedByDescending { it.lastModified() }
            ?.forEach { file ->
                items.put(
                    JSONObject()
                        .put("name", file.name)
                        .put("label", formatter.format(Date(file.lastModified())))
                )
            }
        return items.toString()
    }

    @JvmStatic
    fun toggleAudioNote(context: Context, name: String): Int {
        val file = File(context.filesDir, "notes/$name")
        if (!file.exists() || file.length() == 0L) {
            Log.e(TAG, "toggleAudioNote: missing/empty ${file.absolutePath}")
            return 0
        }

        val current = player
        if (playingName == name && preparingName == name) {
            return 1
        }
        if (playingName == name && current != null) {
            return runCatching {
                if (current.isPlaying) {
                    current.pause()
                    2
                } else {
                    current.start()
                    1
                }
            }.getOrElse {
                Log.e(TAG, "toggleAudioNote pause/resume failed", it)
                0
            }
        }

        releasePlayer()
        playingName = name
        preparingName = name
        return runCatching {
            val mediaPlayer = MediaPlayer()
            mediaPlayer.setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build()
            )
            mediaPlayer.setDataSource(file.absolutePath)
            mediaPlayer.setOnPreparedListener { prepared ->
                if (player !== prepared) {
                    return@setOnPreparedListener
                }
                preparingName = null
                runCatching { prepared.start() }.onFailure {
                    Log.e(TAG, "MediaPlayer start failed", it)
                    releasePlayer()
                }
            }
            mediaPlayer.setOnCompletionListener {
                releasePlayer()
            }
            mediaPlayer.setOnErrorListener { failed, what, extra ->
                Log.e(TAG, "MediaPlayer error what=$what extra=$extra")
                releasePlayer()
                true
            }
            mediaPlayer.prepareAsync()
            player = mediaPlayer
            1
        }.getOrElse {
            Log.e(TAG, "toggleAudioNote failed", it)
            releasePlayer()
            0
        }
    }

    private fun releasePlayer() {
        val current = player
        player = null
        playingName = null
        preparingName = null
        if (current != null) {
            runCatching {
                current.setOnPreparedListener(null)
                current.setOnCompletionListener(null)
                current.setOnErrorListener(null)
                current.release()
            }.onFailure { Log.e(TAG, "MediaPlayer release failed", it) }
        }
    }

    @JvmStatic
    fun audioPlaybackState(name: String): Int {
        val mediaPlayer = player ?: return 0
        if (playingName != name) return 0
        if (preparingName == name) return 1
        return if (mediaPlayer.isPlaying) 1 else 2
    }

    @JvmStatic
    fun pauseAudioForLifecycle() {
        runCatching {
            if (player?.isPlaying == true) player?.pause()
        }
    }

    @JvmStatic
    fun isAudioRecording(): Boolean = recorder != null

    @JvmStatic
    fun deleteAudioNote(context: Context, name: String): Boolean =
        runCatching {
            if (playingName == name || preparingName == name) {
                releasePlayer()
            }
            File(context.filesDir, "notes/$name").delete()
        }.getOrDefault(false)

    private fun letterOf(label: String): Char {
        val first = Normalizer.normalize(label.trim(), Normalizer.Form.NFD)
            .firstOrNull()
            ?.uppercaseChar()
            ?: '#'
        return if (first in 'A'..'Z') first else '#'
    }
}
