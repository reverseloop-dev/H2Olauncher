package com.dove6.launcher.data

import androidx.compose.ui.graphics.ImageBitmap

/**
 * A single launchable activity discovered on the device.
 */
data class AppInfo(
    val label: String,
    val packageName: String,
    val activityName: String,
    val icon: ImageBitmap,
    val letter: Char
) {
    val key: String = "$packageName/$activityName"
}
