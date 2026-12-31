// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import kotlinx.coroutines.delay

/// The peak a bar holds of `value`, as the desktop's smeter_peak_step holds it: a higher reading at
/// once, held `holdMs` from the last time the reading was there, then the reading of that moment;
/// at `floor` while `clear` (a transmission) and again in a new `session`. The one hold of the
/// phone's bars: the S meter's and the audio level's.
@Composable
fun rememberHeldPeak(value: Float, holdMs: Long, floor: Float, session: ULong = 0u, clear: Boolean = false): Float {
    var peak by remember(session) { mutableFloatStateOf(floor) }
    // When the reading was last at the peak, and whether it still was at the last frame: not states,
    // so that keeping them causes no new frame.
    val since = remember(session) { longArrayOf(0L) }
    val atPeak = remember(session) { booleanArrayOf(false) }
    val reading by rememberUpdatedState(value)

    // A reading that stays the same gives no frame, so the last time it was at the peak is the frame
    // in which it first is lower.
    if (!clear) {
        if (value >= peak) {
            if (value > peak) peak = value
            since[0] = System.currentTimeMillis()
            atPeak[0] = true
        } else if (atPeak[0]) {
            since[0] = System.currentTimeMillis()
            atPeak[0] = false
        }
    }
    // On the clock and not on a new reading, so that a reading that stays the same lets the peak go
    // as well; the hold is reckoned from `since`, so a peak reached again holds again.
    LaunchedEffect(session, clear) {
        if (clear) {
            peak = floor
            return@LaunchedEffect
        }
        while (true) {
            val left = since[0] + holdMs - System.currentTimeMillis()
            if (left >= 0) {
                delay(left + 1)
            } else {
                peak = reading
                since[0] = System.currentTimeMillis()
                atPeak[0] = true
            }
        }
    }
    return peak
}
