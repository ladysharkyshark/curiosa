package io.github.ladysharkyshark.curiosa

import android.app.Application
import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.MainScope

/** Holds what lives as long as the process. */
class CuriosaApp : Application() {
    /** For work that should outlive the screen that started it. */
    val scope: CoroutineScope = MainScope()
    val measurements by lazy { Measurements(this) }
}

val Context.curiosa: CuriosaApp
    get() = applicationContext as CuriosaApp
