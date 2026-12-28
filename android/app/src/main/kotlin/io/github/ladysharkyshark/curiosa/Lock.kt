package io.github.ladysharkyshark.curiosa

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import android.os.SystemClock
import io.github.ladysharkyshark.curiosa.core.Level
import io.github.ladysharkyshark.curiosa.core.logLine
import kotlin.time.Duration.Companion.minutes
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** Long enough to choose a file or to share something. */
private val AWAY = 1.minutes

/** Asks for the fingerprint or the PIN of the phone before it shows anything. It encrypts nothing. */
class Lock(private val curiosa: Curiosa) {
    private val _isLocked = MutableStateFlow(curiosa.core.settings().lock)
    val isLocked: StateFlow<Boolean> = _isLocked
    private var left: Long? = null

    /** Someone doesn't see the app any more, or only the video in Android's small window. */
    fun leave() {
        if (left == null) left = SystemClock.elapsedRealtime()
    }

    fun comeBack() {
        val away = left?.let { SystemClock.elapsedRealtime() - it } ?: return
        left = null
        if (away >= AWAY.inWholeMilliseconds && curiosa.core.settings().lock) {
            curiosa.player.open.value?.pause()
            _isLocked.value = true
        }
    }

    fun unlock(activity: Activity) {
        // Someone can have removed it since then. There is nothing left to ask for.
        if (!hasScreenLock(activity)) _isLocked.value = false
        else ask(activity) { _isLocked.value = false }
    }
}

/** Whether the phone has a PIN, a pattern or a password. */
fun hasScreenLock(context: Context) = context.getSystemService(KeyguardManager::class.java).isDeviceSecure

/** Android's own question. */
fun ask(activity: Activity, onRight: () -> Unit) {
    val answer =
        object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = onRight()

            override fun onAuthenticationError(code: Int, words: CharSequence) =
                logLine(Level.INFO, "nobody unlocked it: error $code")
        }
    BiometricPrompt.Builder(activity)
        .setTitle(labels.unlock)
        .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
        .setConfirmationRequired(false)
        .build()
        .authenticate(CancellationSignal(), activity.mainExecutor, answer)
}
