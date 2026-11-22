package com.dove6.launcher.data

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.graphics.drawable.toBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.text.Collator
import java.text.Normalizer
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

/**
 * Reads the launchable activities from PackageManager and caches their icons.
 */
class AppRepository(private val context: Context) {

    private val iconCache = ConcurrentHashMap<String, ImageBitmap>()
    private val collator: Collator = Collator.getInstance(Locale.getDefault())

    suspend fun loadApps(): List<AppInfo> = withContext(Dispatchers.IO) {
        val pm = context.packageManager
        val intent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)

        @Suppress("DEPRECATION")
        val resolved = pm.queryIntentActivities(intent, 0)
        val result = LinkedHashMap<String, AppInfo>()

        for (resolveInfo in resolved) {
            val activityInfo = resolveInfo.activityInfo ?: continue
            val packageName = activityInfo.packageName ?: continue
            if (packageName == context.packageName) continue

            val activityName = activityInfo.name ?: continue
            val key = "$packageName/$activityName"
            if (result.containsKey(key)) continue

            val label = runCatching { resolveInfo.loadLabel(pm)?.toString() }
                .getOrNull()
                ?.trim()
                ?.takeIf { it.isNotEmpty() }
                ?: packageName

            val icon = iconCache.getOrPut(key) {
                runCatching {
                    pm.getActivityIcon(ComponentName(packageName, activityName))
                        .toBitmap(144, 144)
                        .asImageBitmap()
                }.getOrElse {
                    Bitmap.createBitmap(144, 144, Bitmap.Config.ARGB_8888).apply {
                        eraseColor(0xFF2A3140.toInt())
                    }.asImageBitmap()
                }
            }

            result[key] = AppInfo(
                label = label,
                packageName = packageName,
                activityName = activityName,
                icon = icon,
                letter = letterOf(label)
            )
        }

        result.values.sortedWith(compareBy(collator) { it.label })
    }

    private fun letterOf(label: String): Char {
        val first = Normalizer.normalize(label.trim(), Normalizer.Form.NFD)
            .firstOrNull()
            ?.uppercaseChar()
            ?: '#'
        return if (first in 'A'..'Z') first else '#'
    }
}
