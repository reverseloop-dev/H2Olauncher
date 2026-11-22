package com.dove6.launcher.data

import android.content.Context

/**
 * Local persistence for favorites, grid customization and launch counters.
 */
class LauncherPrefs(context: Context) {

    private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private val usagePrefs = context.getSharedPreferences(USAGE_PREFS, Context.MODE_PRIVATE)

    var favorites: List<String>
        get() = prefs.getString(KEY_FAVORITES, null)
            ?.split(SEPARATOR)
            ?.filter { it.isNotBlank() }
            ?: emptyList()
        set(value) {
            prefs.edit()
                .putString(KEY_FAVORITES, value.distinct().joinToString(SEPARATOR))
                .apply()
        }

    val favoritesInitialized: Boolean
        get() = prefs.getBoolean(KEY_FAVORITES_INIT, false)

    fun markFavoritesInitialized() {
        prefs.edit().putBoolean(KEY_FAVORITES_INIT, true).apply()
    }

    var columns: Int
        get() = prefs.getInt(KEY_COLUMNS, DEFAULT_COLUMNS).coerceIn(MIN_COLUMNS, MAX_COLUMNS)
        set(value) {
            prefs.edit().putInt(KEY_COLUMNS, value.coerceIn(MIN_COLUMNS, MAX_COLUMNS)).apply()
        }

    var iconScale: Float
        get() = prefs.getFloat(KEY_ICON_SCALE, 1f).coerceIn(MIN_ICON_SCALE, MAX_ICON_SCALE)
        set(value) {
            prefs.edit().putFloat(KEY_ICON_SCALE, value.coerceIn(MIN_ICON_SCALE, MAX_ICON_SCALE)).apply()
        }

    fun incrementUsage(packageName: String) {
        usagePrefs.edit()
            .putInt(packageName, usagePrefs.getInt(packageName, 0) + 1)
            .apply()
    }

    fun usageCounts(): Map<String, Int> =
        usagePrefs.all.mapNotNull { (key, value) ->
            (value as? Int)?.let { key to it }
        }.toMap()

    companion object {
        private const val PREFS = "dove6_prefs"
        private const val USAGE_PREFS = "dove6_usage"
        private const val KEY_FAVORITES = "favorites"
        private const val KEY_FAVORITES_INIT = "favorites_initialized"
        private const val KEY_COLUMNS = "grid_columns"
        private const val KEY_ICON_SCALE = "icon_scale"
        private const val SEPARATOR = "|"

        const val DEFAULT_COLUMNS = 4
        const val MIN_COLUMNS = 3
        const val MAX_COLUMNS = 6
        const val MIN_ICON_SCALE = 0.8f
        const val MAX_ICON_SCALE = 1.4f
    }
}
