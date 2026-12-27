package io.github.ladysharkyshark.curiosa

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.ladysharkyshark.curiosa.ui.CuriosaTheme
import io.github.ladysharkyshark.curiosa.ui.MeasureScreen

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val bars = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        // The list of recent apps never shows what someone was watching.
        setRecentsScreenshotEnabled(false)
        setContent { CuriosaTheme { MeasureScreen() } }
    }
}
