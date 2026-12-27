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
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.net.TrafficStats
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Debug
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.StatFs
import android.provider.DocumentsContract
import android.provider.Settings
import android.util.Log
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import com.google.android.gms.tasks.Tasks
import com.google.mlkit.vision.common.InputImage
import com.google.mlkit.vision.label.ImageLabeler
import com.google.mlkit.vision.label.ImageLabeling
import com.google.mlkit.vision.label.defaults.ImageLabelerOptions
import com.google.mlkit.vision.text.TextRecognition
import com.google.mlkit.vision.text.TextRecognizer
import com.google.mlkit.vision.text.latin.TextRecognizerOptions
import java.net.HttpURLConnection
import java.net.URL
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.text.Collator
import java.text.Normalizer
import java.security.MessageDigest
import java.text.SimpleDateFormat
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Date
import java.util.Locale
import java.util.concurrent.TimeUnit

/**
 * Minimal platform bridge called from Rust through JNI.
 * Everything UI/state related lives in Rust; this class only exposes Android APIs.
 */
object Bridge {

    private const val TAG = "H2O"
    @Volatile private var homeRequests = 0L
    private var recorder: MediaRecorder? = null
    private var recorderFile: File? = null
    private var dictationRecorder: AudioRecord? = null
    private var dictationThread: Thread? = null
    private var dictationStream: FileOutputStream? = null
    private var dictationFile: File? = null
    @Volatile private var dictationActive = false
    private val dictationLock = Any()
    private var dictationPcmName: String? = null
    private val analyzeLock = Any()
    @Volatile private var imageLabeler: ImageLabeler? = null
    @Volatile private var textRecognizer: TextRecognizer? = null
    private var player: MediaPlayer? = null
    private var playingName: String? = null
    private var preparingName: String? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private val searchFolderLock = Any()
    private var pickedSearchFolder: String? = null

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
    fun hasAllFilesAccess(context: Context): Boolean = runCatching {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            context.checkSelfPermission(android.Manifest.permission.READ_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
        }
    }.getOrDefault(false)

    @JvmStatic
    fun requestAllFilesAccess(context: Context) {
        runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:${context.packageName}"),
                )
                val activity = context as? Activity
                if (activity != null) {
                    activity.startActivity(intent)
                } else {
                    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }
            } else {
                (context as? Activity)?.requestPermissions(
                    arrayOf(android.Manifest.permission.READ_EXTERNAL_STORAGE),
                    5002,
                )
            }
        }.onFailure { error ->
            Log.w(TAG, "requestAllFilesAccess failed", error)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                runCatching {
                    val fallback =
                        Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
                    val activity = context as? Activity
                    if (activity != null) {
                        activity.startActivity(fallback)
                    } else {
                        fallback.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                        context.startActivity(fallback)
                    }
                }.onFailure { Log.w(TAG, "requestAllFilesAccess fallback failed", it) }
            }
        }
    }

    @JvmStatic
    fun storageRoot(context: Context): String = runCatching {
        Environment.getExternalStorageDirectory().absolutePath
    }.getOrElse { "/storage/emulated/0" }

    @JvmStatic
    fun pickSearchFolder(context: Context) {
        val activity = context as? Activity ?: return
        runCatching {
            val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE).apply {
                addFlags(
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or
                        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
                )
            }
            activity.startActivityForResult(intent, MainActivity.REQUEST_SEARCH_FOLDER)
        }.onFailure {
            Log.w(TAG, "pickSearchFolder failed", it)
            setPickedSearchFolder("")
        }
    }

    @JvmStatic
    fun takePickedSearchFolder(): String? = synchronized(searchFolderLock) {
        val value = pickedSearchFolder
        pickedSearchFolder = null
        value
    }

    @JvmStatic
    fun setPickedSearchFolderFromUri(context: Context, uri: Uri?) {
        if (uri == null) {
            setPickedSearchFolder("")
            return
        }
        val path = runCatching {
            runCatching {
                context.contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }.onFailure { Log.w(TAG, "takePersistableUriPermission failed", it) }
            val treeId = DocumentsContract.getTreeDocumentId(uri)
            val parts = treeId.split(':', limit = 2)
            val volume = parts[0]
            val rel = if (parts.size > 1) parts[1] else ""
            val base = if (volume.equals("primary", ignoreCase = true)) {
                Environment.getExternalStorageDirectory()
            } else {
                File("/storage", volume)
            }
            val candidate = if (rel.isEmpty()) base else File(base, rel)
            if (candidate.isDirectory) candidate.absolutePath else ""
        }.getOrElse {
            Log.w(TAG, "setPickedSearchFolderFromUri failed", it)
            ""
        }
        setPickedSearchFolder(path)
    }

    private fun setPickedSearchFolder(value: String) {
        synchronized(searchFolderLock) {
            pickedSearchFolder = value
        }
    }

    @JvmStatic
    fun openFileFolder(context: Context, path: String): Boolean = runCatching {
        val parent = File(path).parentFile ?: return@runCatching false
        val parentPath = parent.absolutePath
        val externalRoot = Environment.getExternalStorageDirectory().absolutePath
        val docId = when {
            parentPath.startsWith(externalRoot) -> {
                val rel = parentPath.removePrefix(externalRoot).trimStart('/')
                if (rel.isEmpty()) "primary:" else "primary:$rel"
            }
            parentPath.startsWith("/storage/") -> {
                val rel = parentPath.removePrefix("/storage/").trimStart('/')
                val parts = rel.split('/', limit = 2)
                val volume = parts.getOrNull(0).orEmpty()
                if (volume.isEmpty()) return@runCatching false
                val sub = parts.getOrNull(1).orEmpty()
                if (sub.isEmpty()) "$volume:" else "$volume:$sub"
            }
            else -> return@runCatching false
        }
        val uri = DocumentsContract.buildDocumentUri(
            "com.android.externalstorage.documents",
            docId,
        )
        val intent = Intent(Intent.ACTION_VIEW).setDataAndType(
            uri,
            DocumentsContract.Document.MIME_TYPE_DIR,
        )
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        if (context !is Activity) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
        true
    }.getOrElse {
        Log.w(TAG, "openFileFolder failed", it)
        false
    }

    @JvmStatic
    fun customBackground(context: Context): ByteArray? =
        runCatching {
            java.io.File(context.filesDir, "background.img").readBytes()
        }.getOrNull()

    @JvmStatic
    fun backgroundStamp(context: Context): Long =
        runCatching {
            val file = java.io.File(context.filesDir, "background.stamp")
            file.readText().trim().toLongOrNull() ?: file.lastModified()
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
        "mare.jpg",
        "spiaggia.jpg",
        "tramonto.jpg",
        "tema_rosso.jpg",
        "tema_blu.jpg",
        "tema_verde.jpg",
        "ink_paper_1.jpg",
        "ink_paper_2.jpg",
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
            val controllable = canControlCamera(app, policy, admin)
            result.put("cameraAdmin", active)
            result.put("cameraControllable", controllable)
            result.put(
                "cameraDisabled",
                if (controllable) {
                    runCatching { policy.getCameraDisabled(admin) }.getOrDefault(false)
                } else {
                    false
                },
            )
        }.onFailure {
            result.put("cameraAdmin", false)
            result.put("cameraControllable", false)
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

    private fun canControlCamera(
        app: Context,
        policy: DevicePolicyManager,
        admin: ComponentName,
    ): Boolean = runCatching {
        policy.isDeviceOwnerApp(app.packageName) ||
            policy.isProfileOwnerApp(app.packageName) ||
            (
                Build.VERSION.SDK_INT >= 34 &&
                    app.checkSelfPermission("android.permission.MANAGE_DEVICE_POLICY_CAMERA") ==
                    PackageManager.PERMISSION_GRANTED
                ) ||
            (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q && policy.isAdminActive(admin))
    }.getOrDefault(false)

    @JvmStatic
    fun setCameraDisabled(context: Context, disabled: Boolean): Boolean {
        val app = context.applicationContext
        val policy = app.getSystemService(Context.DEVICE_POLICY_SERVICE) as DevicePolicyManager
        val admin = ComponentName(app, H2ODeviceAdmin::class.java)
        val allowed = runCatching {
            policy.isAdminActive(admin) && canControlCamera(app, policy, admin)
        }.getOrDefault(false)
        if (!allowed) return false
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
    fun audioNotePcm(context: Context, name: String): ByteArray? {
        val app = context.applicationContext
        val file = File(app.filesDir, "notes/$name")
        if (!file.exists() || file.length() == 0L) return null
        if (file.length() > 30L * 1024 * 1024) return null
        return runCatching {
            val pcm = decodeToPcm16k(file)
            val out = ByteArray(pcm.size * 2)
            for (index in pcm.indices) {
                val value = pcm[index].toInt()
                out[index * 2] = (value and 0xFF).toByte()
                out[index * 2 + 1] = ((value shr 8) and 0xFF).toByte()
            }
            out
        }.getOrElse {
            Log.e(TAG, "audioNotePcm failed", it)
            null
        }
    }

    private val tinyAsrLock = Any()

    @JvmStatic
    fun ensureTinyAsr(context: Context): String? {
        val app = context.applicationContext
        val dir = File(app.filesDir, "tinyasr")
        return try {
            dir.mkdirs()
            synchronized(tinyAsrLock) {
                val assets = listOf(
                    "en-es-it-pt.tzf",
                    "silero_vad.onnx",
                    "tinypar.tpar",
                )
                for (asset in assets) {
                    val target = File(dir, asset)
                    if (target.exists() && target.length() > 0L) continue
                    val temp = File(dir, asset + ".part")
                    app.assets.open("tinyasr/$asset").use { input ->
                        temp.outputStream().use { output ->
                            input.copyTo(output)
                        }
                    }
                    if (temp.length() > 0L) {
                        if (target.exists()) target.delete()
                        if (!temp.renameTo(target)) {
                            temp.delete()
                            throw IllegalStateException("Rinomina $asset non riuscita")
                        }
                    } else {
                        temp.delete()
                    }
                }
            }
            dir.absolutePath
        } catch (error: Throwable) {
            Log.e(TAG, "ensureTinyAsr failed", error)
            null
        }
    }

    private val embeddingModelLock = Any()

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(65536)
            while (true) {
                val count = input.read(buffer)
                if (count <= 0) break
                digest.update(buffer, 0, count)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xFF) }
    }

    @JvmStatic
    fun downloadEmbeddingModel(context: Context): Boolean {
        val base = context.getExternalFilesDir(null) ?: return false
        val dir = File(base, "search/model")
        val files = listOf(
            Triple(
                "model_quantized.onnx",
                "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/onnx/model_quantized.onnx",
                "f80102d3f2a1229f387d3c81909990d8945513e347b0eab049f7de3c6f98c193",
            ),
            Triple(
                "tokenizer.json",
                "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/tokenizer.json",
                "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
            ),
            Triple(
                "config.json",
                "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/config.json",
                "cb99455288675345e1a4f411438d5d0adbba5fbd3a67ea4fb03c015433b996c1",
            ),
            Triple(
                "tokenizer_config.json",
                "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/tokenizer_config.json",
                "a1d6bc8734a6f635dc158508bef000f8e2e5a759c7d92f984b2c86e5ff53425b",
            ),
            Triple(
                "special_tokens_map.json",
                "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/special_tokens_map.json",
                "d05497f1da52c5e09554c0cd874037a083e1dc1b9cfd48034d1c717f1afc07a7",
            ),
        )
        return try {
            dir.mkdirs()
            synchronized(embeddingModelLock) {
                for ((name, url, expected) in files) {
                    val target = File(dir, name)
                    if (target.exists() && sha256(target) == expected) continue
                    val part = File(dir, name + ".part")
                    part.delete()
                    val connection = (URL(url).openConnection() as HttpURLConnection).apply {
                        instanceFollowRedirects = true
                        connectTimeout = 20000
                        readTimeout = 30000
                        setRequestProperty("Accept", "*/*")
                    }
                    try {
                        connection.inputStream.use { input ->
                            part.outputStream().use { output ->
                                val buffer = ByteArray(65536)
                                while (true) {
                                    val count = input.read(buffer)
                                    if (count <= 0) break
                                    output.write(buffer, 0, count)
                                }
                            }
                        }
                    } finally {
                        connection.disconnect()
                    }
                    val actual = sha256(part)
                    if (actual != expected) {
                        part.delete()
                        Log.e(TAG, "downloadEmbeddingModel checksum mismatch for $name: $actual")
                        return@synchronized false
                    }
                    if (target.exists()) target.delete()
                    if (!part.renameTo(target)) {
                        part.delete()
                        Log.e(TAG, "downloadEmbeddingModel rename failed for $name")
                        return@synchronized false
                    }
                }
                true
            }
        } catch (error: Throwable) {
            Log.e(TAG, "downloadEmbeddingModel failed", error)
            false
        }
    }

    private val whisperModelLock = Any()

    @JvmStatic
    fun ensureWhisperModel(context: Context): String? {
        val base = context.getExternalFilesDir(null) ?: return null
        val dir = File(base, "whisper")
        val target = File(dir, "ggml-base-q5_1.bin")
        val expected = "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898"
        val url =
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base-q5_1.bin"
        return try {
            dir.mkdirs()
            File(dir, "ggml-small-q5_1.bin").delete()
            synchronized(whisperModelLock) {
                if (target.exists() && sha256(target) == expected) {
                    return@synchronized target.absolutePath
                }
                if (target.exists()) target.delete()
                val part = File(dir, target.name + ".part")
                part.delete()
                val connection = (URL(url).openConnection() as HttpURLConnection).apply {
                    instanceFollowRedirects = true
                    connectTimeout = 30000
                    readTimeout = 60000
                    setRequestProperty("Accept", "*/*")
                    setRequestProperty("User-Agent", "H2O-Launcher")
                }
                try {
                    connection.inputStream.use { input ->
                        part.outputStream().use { output ->
                            val buffer = ByteArray(65536)
                            while (true) {
                                val count = input.read(buffer)
                                if (count <= 0) break
                                output.write(buffer, 0, count)
                            }
                        }
                    }
                } finally {
                    connection.disconnect()
                }
                val actual = sha256(part)
                if (actual != expected) {
                    part.delete()
                    Log.e(TAG, "ensureWhisperModel checksum mismatch: $actual")
                    return@synchronized null
                }
                if (target.exists()) target.delete()
                if (!part.renameTo(target)) {
                    part.delete()
                    Log.e(TAG, "ensureWhisperModel rename failed")
                    return@synchronized null
                }
                target.absolutePath
            }
        } catch (error: Throwable) {
            Log.e(TAG, "ensureWhisperModel failed", error)
            null
        }
    }

    @JvmStatic
    fun startDictationPcm(context: Context): String? {
        val app = context.applicationContext
        if (context.checkSelfPermission(android.Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            (context as? Activity)?.requestPermissions(
                arrayOf(android.Manifest.permission.RECORD_AUDIO),
                5001,
            )
            return null
        }
        synchronized(dictationLock) {
            if (dictationActive || dictationRecorder != null) return null
            var recorder: AudioRecord? = null
            var stream: FileOutputStream? = null
            var file: File? = null
            return try {
                val minBuffer = AudioRecord.getMinBufferSize(
                    16_000,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                )
                val bufferSize = maxOf(4096, if (minBuffer > 0) minBuffer * 2 else 4096)
                val createdRecorder = AudioRecord(
                    android.media.MediaRecorder.AudioSource.MIC,
                    16_000,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    bufferSize,
                )
                recorder = createdRecorder
                if (createdRecorder.state != AudioRecord.STATE_INITIALIZED) {
                    createdRecorder.release()
                    return null
                }
                val notesDir = File(app.filesDir, "notes")
                notesDir.mkdirs()
                val name = "dict_${System.currentTimeMillis()}.pcm"
                val createdFile = File(notesDir, name)
                file = createdFile
                val createdStream = FileOutputStream(createdFile)
                stream = createdStream
                createdRecorder.startRecording()
                val activeRecorder = createdRecorder
                val activeStream = createdStream
                dictationRecorder = activeRecorder
                dictationStream = activeStream
                dictationFile = file
                dictationPcmName = name
                dictationActive = true
                val thread = Thread {
                    val shortBuffer = ShortArray(1600)
                    val byteBuffer = ByteArray(3200)
                    try {
                        while (dictationActive) {
                            val count = activeRecorder.read(shortBuffer, 0, shortBuffer.size)
                            if (count <= 0) {
                                if (!dictationActive) break
                                continue
                            }
                            for (index in 0 until count) {
                                val value = shortBuffer[index].toInt()
                                byteBuffer[index * 2] = (value and 0xFF).toByte()
                                byteBuffer[index * 2 + 1] = ((value shr 8) and 0xFF).toByte()
                            }
                            activeStream.write(byteBuffer, 0, count * 2)
                            activeStream.flush()
                        }
                    } catch (error: Throwable) {
                        Log.e(TAG, "dictation pcm read failed", error)
                    }
                }
                thread.name = "dictation-pcm"
                dictationThread = thread
                thread.start()
                name
            } catch (error: Throwable) {
                Log.e(TAG, "startDictationPcm failed", error)
                runCatching { recorder?.release() }
                runCatching { stream?.close() }
                runCatching { file?.delete() }
                dictationRecorder = null
                dictationThread = null
                dictationStream = null
                dictationFile = null
                dictationPcmName = null
                dictationActive = false
                null
            }
        }
    }

    @JvmStatic
    fun stopDictationPcm(): String? {
        synchronized(dictationLock) {
            val recorder = dictationRecorder
            val thread = dictationThread
            val stream = dictationStream
            val file = dictationFile
            val name = dictationPcmName
            if (recorder == null && thread == null && stream == null) return null
            dictationActive = false
            runCatching { recorder?.stop() }
            if (thread != null && thread !== Thread.currentThread()) {
                runCatching { thread.join(1500) }
            }
            runCatching { recorder?.release() }
            runCatching { stream?.close() }
            dictationRecorder = null
            dictationThread = null
            dictationStream = null
            dictationFile = null
            dictationPcmName = null
            dictationActive = false
            return if (file != null && file.exists()) name else null
        }
    }

    @JvmStatic
    fun setSystemBarsLight(context: Context, light: Boolean) {
        val activity = context as? Activity ?: return
        runCatching {
            val window = activity.window
            if (Build.VERSION.SDK_INT >= 30) {
                val controller = window.insetsController ?: return@runCatching
                val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                controller.setSystemBarsAppearance(if (light) mask else 0, mask)
            } else {
                @Suppress("DEPRECATION")
                val flags = if (light) {
                    View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or
                        View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
                } else {
                    0
                }
                @Suppress("DEPRECATION")
                window.decorView.systemUiVisibility = flags
            }
        }.onFailure {
            Log.w(TAG, "setSystemBarsLight failed", it)
        }
    }

    @JvmStatic
    fun analyzeImage(context: Context, path: String): String? {
        val original = runCatching { BitmapFactory.decodeFile(path) }.getOrNull() ?: return null
        var bitmap = original
        return try {
            val maxSide = maxOf(original.width, original.height)
            if (maxSide > 1024) {
                val scale = 1024.0 / maxSide
                val width = (original.width * scale).toInt().coerceAtLeast(1)
                val height = (original.height * scale).toInt().coerceAtLeast(1)
                bitmap = Bitmap.createScaledBitmap(original, width, height, true)
            }
            val input = InputImage.fromBitmap(bitmap, 0)
            val width = bitmap.width
            val height = bitmap.height
            synchronized(analyzeLock) {
                val labels = runCatching {
                    val labeler = imageLabeler ?: ImageLabeling.getClient(
                        ImageLabelerOptions.Builder()
                            .setConfidenceThreshold(0.35f)
                            .build(),
                    ).also { imageLabeler = it }
                    val result = Tasks.await(labeler.process(input), 30, TimeUnit.SECONDS)
                    result
                        .sortedByDescending { it.confidence }
                        .map { it.text }
                        .filter { it.isNotBlank() }
                        .distinct()
                        .joinToString(", ")
                }.getOrElse {
                    Log.e(TAG, "image labeling failed", it)
                    ""
                }
                val ocr = runCatching {
                    val recognizer = textRecognizer ?: TextRecognition.getClient(
                        TextRecognizerOptions.DEFAULT_OPTIONS,
                    ).also { textRecognizer = it }
                    val result = Tasks.await(recognizer.process(input), 30, TimeUnit.SECONDS)
                    result.text.take(4000)
                }.getOrElse {
                    Log.e(TAG, "text recognition failed", it)
                    ""
                }
                JSONObject()
                    .put("labels", labels)
                    .put("ocr", ocr)
                    .put("width", width)
                    .put("height", height)
                    .toString()
            }
        } catch (error: Throwable) {
            Log.e(TAG, "analyzeImage failed", error)
            null
        } finally {
            if (bitmap !== original) runCatching { bitmap.recycle() }
            runCatching { original.recycle() }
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

    @JvmStatic
    fun filesDir(context: Context): String = context.filesDir.absolutePath

    @JvmStatic
    fun externalFilesDir(context: Context): String? =
        context.getExternalFilesDir(null)?.absolutePath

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
