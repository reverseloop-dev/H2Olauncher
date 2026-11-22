package com.dove6.launcher

import android.app.Application
import android.content.ComponentName
import android.content.Intent
import android.widget.Toast
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.dove6.launcher.data.AppInfo
import com.dove6.launcher.data.AppRepository
import com.dove6.launcher.data.LauncherPrefs
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

class LauncherViewModel(application: Application) : AndroidViewModel(application) {

    private val repository = AppRepository(application)
    private val prefs = LauncherPrefs(application)
    private var refreshJob: Job? = null

    private val _apps = MutableStateFlow<List<AppInfo>>(emptyList())
    val apps: StateFlow<List<AppInfo>> = _apps.asStateFlow()

    private val _favorites = MutableStateFlow(prefs.favorites)
    val favorites: StateFlow<List<String>> = _favorites.asStateFlow()

    private val _usageCounts = MutableStateFlow(prefs.usageCounts())
    val usageCounts: StateFlow<Map<String, Int>> = _usageCounts.asStateFlow()

    private val _columns = MutableStateFlow(prefs.columns)
    val columns: StateFlow<Int> = _columns.asStateFlow()

    private val _iconScale = MutableStateFlow(prefs.iconScale)
    val iconScale: StateFlow<Float> = _iconScale.asStateFlow()

    private val _loading = MutableStateFlow(true)
    val loading: StateFlow<Boolean> = _loading.asStateFlow()

    private val _homeRequest = MutableStateFlow(0)
    val homeRequest: StateFlow<Int> = _homeRequest.asStateFlow()

    init {
        refresh()
    }

    fun refresh() {
        if (refreshJob?.isActive == true) return
        refreshJob = viewModelScope.launch {
            val loaded = repository.loadApps()
            _apps.value = loaded

            if (!prefs.favoritesInitialized) {
                prefs.favorites = loaded.take(8).map { it.packageName }
                prefs.markFavoritesInitialized()
            }

            _favorites.value = prefs.favorites
            _usageCounts.value = prefs.usageCounts()
            _loading.value = false
        }
    }

    fun launch(app: AppInfo) {
        prefs.incrementUsage(app.packageName)
        _usageCounts.value = prefs.usageCounts()

        val intent = Intent(Intent.ACTION_MAIN).apply {
            addCategory(Intent.CATEGORY_LAUNCHER)
            component = ComponentName(app.packageName, app.activityName)
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED
        }

        runCatching { getApplication<Application>().startActivity(intent) }
            .onFailure {
                Toast.makeText(
                    getApplication(),
                    "Impossibile aprire ${app.label}",
                    Toast.LENGTH_SHORT
                ).show()
            }
    }

    fun isFavorite(packageName: String): Boolean =
        _favorites.value.contains(packageName)

    fun toggleFavorite(packageName: String) {
        val current = _favorites.value
        val updated = if (current.contains(packageName)) {
            current - packageName
        } else {
            current + packageName
        }
        prefs.favorites = updated
        _favorites.value = prefs.favorites
    }

    fun setColumns(value: Int) {
        prefs.columns = value
        _columns.value = prefs.columns
    }

    fun setIconScale(value: Float) {
        prefs.iconScale = value
        _iconScale.value = prefs.iconScale
    }

    fun requestHome() {
        _homeRequest.value += 1
    }
}
