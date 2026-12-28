package io.github.ladysharkyshark.curiosa.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.ladysharkyshark.curiosa.Lock
import io.github.ladysharkyshark.curiosa.labels

/** Hides everything until someone unlocks it. */
@Composable
fun LockPage(lock: Lock) {
    val activity = LocalActivity.current ?: return
    // Android only asks while the app is visible.
    LifecycleResumeEffect(lock) {
        lock.unlock(activity)
        onPauseOrDispose {}
    }
    Column(
        Modifier.fillMaxSize(),
        Arrangement.spacedBy(32.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        Text(
            "Curiosa",
            color = MaterialTheme.colorScheme.primary,
            fontFamily = nameFont,
            fontSize = 64.sp,
        )
        BigButton(labels.unlock) { lock.unlock(activity) }
    }
}
