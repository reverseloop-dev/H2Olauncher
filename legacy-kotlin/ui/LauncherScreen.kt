package com.dove6.launcher.ui

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.dove6.launcher.LauncherViewModel
import com.dove6.launcher.data.AppInfo
import com.dove6.launcher.ui.theme.Accent
import com.dove6.launcher.ui.theme.AccentSoft
import com.dove6.launcher.ui.theme.Panel
import com.dove6.launcher.ui.theme.PanelSoft
import com.dove6.launcher.ui.theme.TextPrimary
import com.dove6.launcher.ui.theme.TextSecondary
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.Collator
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt

private sealed interface LauncherPage {
    data object Home : LauncherPage
    data object Favorites : LauncherPage
    data class Folder(val letter: Char, val apps: List<AppInfo>) : LauncherPage
}

@Composable
fun LauncherScreen(viewModel: LauncherViewModel) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    val apps by viewModel.apps.collectAsStateWithLifecycle()
    val favorites by viewModel.favorites.collectAsStateWithLifecycle()
    val usageCounts by viewModel.usageCounts.collectAsStateWithLifecycle()
    val columns by viewModel.columns.collectAsStateWithLifecycle()
    val iconScale by viewModel.iconScale.collectAsStateWithLifecycle()
    val loading by viewModel.loading.collectAsStateWithLifecycle()
    val homeRequest by viewModel.homeRequest.collectAsStateWithLifecycle()

    var selectedApp by remember { mutableStateOf<AppInfo?>(null) }
    var showSettings by remember { mutableStateOf(false) }

    val grouped = remember(apps) {
        apps.groupBy { it.letter }
            .toSortedMap(compareBy<Char> { if (it == '#') 1 else 0 }.thenBy { it })
    }

    val pages = remember(grouped) {
        buildList<LauncherPage> {
            add(LauncherPage.Home)
            add(LauncherPage.Favorites)
            grouped.forEach { (letter, list) ->
                add(LauncherPage.Folder(letter, list))
            }
        }
    }

    val pagerState = rememberPagerState(initialPage = 0) { pages.size }

    LaunchedEffect(pages.size) {
        if (pagerState.currentPage > pages.lastIndex) {
            pagerState.scrollToPage(pages.lastIndex)
        }
    }

    LaunchedEffect(homeRequest) {
        if (homeRequest > 0) {
            pagerState.animateScrollToPage(0)
        }
    }

    BackHandler(enabled = pagerState.currentPage > 0) {
        scope.launch { pagerState.animateScrollToPage(0) }
    }

    val topApps = remember(apps, usageCounts) {
        val collator = Collator.getInstance(Locale.getDefault())
        apps.sortedWith(
            compareByDescending<AppInfo> { usageCounts[it.packageName] ?: 0 }
                .thenBy(collator) { it.label }
        ).take(4)
    }

    val favoriteApps = remember(apps, favorites) {
        favorites.mapNotNull { packageName ->
            apps.firstOrNull { it.packageName == packageName }
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        // Light scrim: the system wallpaper stays visible behind the launcher.
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        0f to Color.Black.copy(alpha = 0.45f),
                        0.45f to Color.Black.copy(alpha = 0.12f),
                        1f to Color.Black.copy(alpha = 0.62f)
                    )
                )
        )

        HorizontalPager(
            state = pagerState,
            modifier = Modifier.fillMaxSize(),
            beyondViewportPageCount = 1,
            key = { index ->
                when (val page = pages[index]) {
                    LauncherPage.Home -> "home"
                    LauncherPage.Favorites -> "favorites"
                    is LauncherPage.Folder -> "folder-${page.letter}"
                }
            }
        ) { index ->
            when (val page = pages[index]) {
                LauncherPage.Home -> HomePage(
                    topApps = topApps,
                    onLaunch = viewModel::launch,
                    onLongPress = { selectedApp = it }
                )

                LauncherPage.Favorites -> FavoritesPage(
                    favorites = favoriteApps,
                    columns = columns,
                    iconScale = iconScale,
                    onLaunch = viewModel::launch,
                    onLongPress = { selectedApp = it },
                    onOpenSettings = { showSettings = true }
                )

                is LauncherPage.Folder -> FolderPage(
                    letter = page.letter,
                    apps = page.apps,
                    columns = columns,
                    iconScale = iconScale,
                    onLaunch = viewModel::launch,
                    onLongPress = { selectedApp = it }
                )
            }
        }

        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .padding(bottom = 10.dp)
                .clip(RoundedCornerShape(50))
                .background(Color.Black.copy(alpha = 0.35f))
        ) {
            PageIndicator(
                pagerState = pagerState,
                pageCount = pages.size,
                modifier = Modifier.widthIn(max = 260.dp)
            )
        }

        if (loading && apps.isEmpty()) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.25f)),
                contentAlignment = Alignment.Center
            ) {
                CircularProgressIndicator(color = Accent)
            }
        }
    }

    selectedApp?.let { app ->
        AppActionsDialog(
            app = app,
            isFavorite = favorites.contains(app.packageName),
            onLaunch = {
                viewModel.launch(app)
                selectedApp = null
            },
            onToggleFavorite = {
                viewModel.toggleFavorite(app.packageName)
            },
            onAppInfo = {
                val intent = Intent(
                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.fromParts("package", app.packageName, null)
                ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                runCatching { context.startActivity(intent) }
                selectedApp = null
            },
            onDismiss = { selectedApp = null }
        )
    }

    if (showSettings) {
        SettingsDialog(
            columns = columns,
            iconScale = iconScale,
            onColumnsChange = viewModel::setColumns,
            onIconScaleChange = viewModel::setIconScale,
            onDismiss = { showSettings = false }
        )
    }
}

@Composable
private fun HomePage(
    topApps: List<AppInfo>,
    onLaunch: (AppInfo) -> Unit,
    onLongPress: (AppInfo) -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .padding(horizontal = 20.dp),
        verticalArrangement = Arrangement.SpaceBetween
    ) {
        Column {
            Spacer(modifier = Modifier.height(32.dp))
            ClockWidget()
        }

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(28.dp))
                .background(PanelSoft)
                .padding(horizontal = 12.dp, vertical = 16.dp)
        ) {
            Text(
                text = "PIÙ USATE",
                style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 2.sp),
                color = TextSecondary,
                modifier = Modifier.padding(start = 8.dp)
            )
            Spacer(modifier = Modifier.height(12.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                topApps.forEach { app ->
                    AppTile(
                        app = app,
                        iconSize = 62.dp,
                        labelSize = 12.sp,
                        modifier = Modifier.weight(1f),
                        onClick = { onLaunch(app) },
                        onLongClick = { onLongPress(app) }
                    )
                }
                repeat(4 - topApps.size) {
                    Spacer(modifier = Modifier.weight(1f))
                }
            }
            if (topApps.isEmpty()) {
                Text(
                    text = "Nessuna app trovata",
                    color = TextSecondary,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(8.dp)
                )
            }
        }

        Spacer(modifier = Modifier.height(72.dp))
    }
}

@Composable
private fun ClockWidget() {
    var now by remember { mutableStateOf(LocalDateTime.now()) }

    LaunchedEffect(Unit) {
        while (true) {
            now = LocalDateTime.now()
            delay(1000L)
        }
    }

    val timeFormatter = remember { DateTimeFormatter.ofPattern("HH:mm") }
    val dateFormatter = remember { DateTimeFormatter.ofPattern("EEEE d MMMM", Locale.getDefault()) }

    Column {
        Text(
            text = now.format(timeFormatter),
            style = TextStyle(
                fontSize = 76.sp,
                lineHeight = 80.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = (-2).sp,
                shadow = Shadow(
                    color = Color.Black.copy(alpha = 0.55f),
                    offset = Offset(0f, 2f),
                    blurRadius = 12f
                )
            ),
            color = TextPrimary
        )
        Text(
            text = now.format(dateFormatter).replaceFirstChar {
                if (it.isLowerCase()) it.titlecase(Locale.getDefault()) else it.toString()
            },
            style = MaterialTheme.typography.titleMedium,
            color = TextSecondary
        )
    }
}

@Composable
private fun FavoritesPage(
    favorites: List<AppInfo>,
    columns: Int,
    iconScale: Float,
    onLaunch: (AppInfo) -> Unit,
    onLongPress: (AppInfo) -> Unit,
    onOpenSettings: () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 20.dp, end = 12.dp, top = 16.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = "Preferiti",
                    style = MaterialTheme.typography.headlineMedium,
                    color = TextPrimary
                )
                Text(
                    text = "${favorites.size} app · griglia $columns colonne",
                    style = MaterialTheme.typography.bodySmall,
                    color = TextSecondary
                )
            }
            IconButton(onClick = onOpenSettings) {
                Icon(
                    imageVector = Icons.Default.Settings,
                    contentDescription = "Impostazioni griglia",
                    tint = TextPrimary
                )
            }
        }

        if (favorites.isEmpty()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(32.dp),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = "Nessuna app preferita.\nTieni premuta un'app nelle cartelle per aggiungerla.",
                    textAlign = TextAlign.Center,
                    color = TextSecondary,
                    style = MaterialTheme.typography.bodyMedium
                )
            }
        } else {
            LazyVerticalGrid(
                columns = GridCells.Fixed(columns),
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 88.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                items(favorites, key = { it.key }) { app ->
                    AppTile(
                        app = app,
                        iconSize = (54 * iconScale).dp,
                        labelSize = 12.sp,
                        onClick = { onLaunch(app) },
                        onLongClick = { onLongPress(app) }
                    )
                }
            }
        }
    }
}

@Composable
private fun FolderPage(
    letter: Char,
    apps: List<AppInfo>,
    columns: Int,
    iconScale: Float,
    onLaunch: (AppInfo) -> Unit,
    onLongPress: (AppInfo) -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .statusBarsPadding()
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp, vertical = 16.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            Box(
                modifier = Modifier
                    .size(56.dp)
                    .clip(RoundedCornerShape(18.dp))
                    .background(AccentSoft),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = letter.toString(),
                    fontSize = 28.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = Accent
                )
            }
            Spacer(modifier = Modifier.width(14.dp))
            Column {
                Text(
                    text = "Cartella $letter",
                    style = MaterialTheme.typography.headlineSmall,
                    color = TextPrimary
                )
                Text(
                    text = "${apps.size} app",
                    style = MaterialTheme.typography.bodySmall,
                    color = TextSecondary
                )
            }
        }

        LazyVerticalGrid(
            columns = GridCells.Fixed(columns),
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 88.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp)
        ) {
            items(apps, key = { it.key }) { app ->
                AppTile(
                    app = app,
                    iconSize = (54 * iconScale).dp,
                    labelSize = 12.sp,
                    onClick = { onLaunch(app) },
                    onLongClick = { onLongPress(app) }
                )
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun AppTile(
    app: AppInfo,
    iconSize: Dp,
    labelSize: TextUnit,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
    onLongClick: () -> Unit
) {
    Column(
        modifier = modifier
            .clip(RoundedCornerShape(20.dp))
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
            .padding(vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Image(
            bitmap = app.icon,
            contentDescription = app.label,
            modifier = Modifier
                .size(iconSize)
                .clip(RoundedCornerShape(percent = 26))
        )
        Spacer(modifier = Modifier.height(6.dp))
        Text(
            text = app.label,
            color = TextPrimary,
            fontSize = labelSize,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth()
        )
    }
}

@Composable
private fun PageIndicator(
    pagerState: PagerState,
    pageCount: Int,
    modifier: Modifier = Modifier
) {
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()

    LaunchedEffect(pagerState.currentPage) {
        listState.animateScrollToItem(pagerState.currentPage)
    }

    LazyRow(
        state = listState,
        modifier = modifier.height(28.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
        contentPadding = PaddingValues(horizontal = 12.dp)
    ) {
        items(pageCount) { index ->
            val selected = index == pagerState.currentPage
            Box(
                modifier = Modifier
                    .height(6.dp)
                    .width(if (selected) 20.dp else 6.dp)
                    .clip(CircleShape)
                    .background(if (selected) Accent else Color.White.copy(alpha = 0.35f))
                    .clickable {
                        scope.launch { pagerState.animateScrollToPage(index) }
                    }
            )
        }
    }
}

@Composable
private fun AppActionsDialog(
    app: AppInfo,
    isFavorite: Boolean,
    onLaunch: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAppInfo: () -> Unit,
    onDismiss: () -> Unit
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        icon = {
            Image(
                bitmap = app.icon,
                contentDescription = null,
                modifier = Modifier
                    .size(56.dp)
                    .clip(RoundedCornerShape(16.dp))
            )
        },
        title = { Text(text = app.label, textAlign = TextAlign.Center) },
        text = {
            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                Text(
                    text = app.packageName,
                    style = MaterialTheme.typography.bodySmall,
                    color = TextSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
                Spacer(modifier = Modifier.height(12.dp))
                TextButton(
                    onClick = onToggleFavorite,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Text(
                        text = if (isFavorite) "Rimuovi dai preferiti" else "Aggiungi ai preferiti"
                    )
                }
                TextButton(
                    onClick = onAppInfo,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Text(text = "Info app")
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onLaunch) { Text(text = "Apri") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(text = "Chiudi") }
        },
        containerColor = Panel
    )
}

@Composable
private fun SettingsDialog(
    columns: Int,
    iconScale: Float,
    onColumnsChange: (Int) -> Unit,
    onIconScaleChange: (Float) -> Unit,
    onDismiss: () -> Unit
) {
    var localColumns by remember { mutableIntStateOf(columns) }
    var localScale by remember { mutableFloatStateOf(iconScale) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(text = "Personalizza griglia") },
        text = {
            Column {
                Text(
                    text = "Colonne: $localColumns",
                    style = MaterialTheme.typography.bodyMedium
                )
                Slider(
                    value = localColumns.toFloat(),
                    onValueChange = {
                        val value = it.roundToInt()
                        if (value != localColumns) {
                            localColumns = value
                            onColumnsChange(value)
                        }
                    },
                    valueRange = 3f..6f,
                    steps = 2
                )
                Spacer(modifier = Modifier.height(16.dp))
                Text(
                    text = "Dimensione icone: ${(localScale * 100).roundToInt()}%",
                    style = MaterialTheme.typography.bodyMedium
                )
                Slider(
                    value = localScale,
                    onValueChange = {
                        localScale = it
                        onIconScaleChange(it)
                    },
                    valueRange = 0.8f..1.4f,
                    steps = 5
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text(text = "Fatto") }
        },
        containerColor = Panel
    )
}
