// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.components

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import android.content.Context
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import com.sdrremote.R
import uniffi.sdr_remote.filterStep
import uniffi.sdr_remote.filterWidthLabel
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt
import kotlinx.coroutines.delay
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.nativeCanvas

// ControlId constants matching protocol.rs
private const val CONTROL_POWER = 0x02
private const val CONTROL_NR = 0x04
private const val CONTROL_ANF = 0x05
private const val CONTROL_TX_PROFILE = 0x03
private const val CONTROL_DRIVE = 0x06
private const val CONTROL_NB = 0x38
private const val CONTROL_DIVERSITY = 0x40

@Composable
fun RadioControls(
    powerOn: Boolean,
    thetisStarting: Boolean,
    radioTakesPower: Boolean,
    // The long hold on Power that shuts the program down.
    radioTakesShutdown: Boolean,
    radioTakesThetisAutostart: Boolean,
    // The radio software's name for the autostart line ("hpsdr" or "Thetis").
    radioSoftwareName: String = "Thetis",
    radioTakesDiversity: Boolean,
    thetisTuneShown: Boolean,
    thetisTuneWaiting: Boolean,
    thetisTuneCanPress: Boolean,
    onThetisTune: () -> Unit,
    thetisNotRunning: Boolean,
    connected: Boolean,
    nrLevel: Int,
    anfOn: Boolean,
    nbLevel: Int,  // 0=off, 1=NB1, 2=NB2
    diversityEnabled: Boolean,
    diversityPhase: Float,
    diversityGainRx1: Float,
    diversityGainRx2: Float,
    diversityRef: Int,
    diversityAutonullResult: Int,
    agcEnabled: Boolean,
    txProfile: Int,
    txProfiles: List<Pair<Int, String>>,
    serverTxProfileNames: List<String>,
    driveLevel: Int,
    onControl: (Int, Int) -> Unit,
    onAgcToggle: (Boolean) -> Unit,
) {
    // Stable callback for DriveSlider: prevents recomposition during polling
    val onDriveChange: (Int) -> Unit = remember { { onControl(CONTROL_DRIVE, it) } }

    // rememberUpdatedState keeps values current inside pointerInput/LaunchedEffect
    // (pointerInput(Unit) captures by value at first composition, so without this
    // the gesture handler would use stale powerOn/thetisStarting after recomposition)
    val currentPowerOn by rememberUpdatedState(powerOn)
    val currentThetisStarting by rememberUpdatedState(thetisStarting)
    val currentTakesPower by rememberUpdatedState(radioTakesPower)
    val currentTakesShutdown by rememberUpdatedState(radioTakesShutdown)

    Column(modifier = Modifier.fillMaxWidth()) {
        // Power, NR, ANF row
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            // Power toggle with long-press shutdown (2s hold = shutdown_ex)
            var holdingPower by remember { mutableStateOf(false) }
            var shuttingDown by remember { mutableStateOf(false) }
            var shutdownSent by remember { mutableStateOf(false) }
            var holdStartMs by remember { mutableLongStateOf(0L) }
            // Whether this press's hold shuts down, decided when it starts: a
            // flag that changes mid-press neither starts nor stops a shutdown.
            var holdTakesShutdown by remember { mutableStateOf(false) }

            // Timer: when holding 2s, trigger the shutdown.
            // Where the shutdown is taken it works in both power on and power off
            // state (a shutdown when already off is harmless), and a long press
            // on red does not toggle power on. Where it is not taken, a hold
            // sends nothing and its release is a click.
            // Keyed on radioTakesPower too: a press that began before the button
            // went grey (the flag comes with the first heartbeat after
            // connecting) loses its gesture loop, so holdingPower would stay
            // true and this timer would still send the shutdown. Today both
            // programs take Power; the gate stays for one that does not.
            LaunchedEffect(holdingPower, radioTakesPower) {
                if (!radioTakesPower) {
                    holdingPower = false
                    shuttingDown = false
                } else if (holdingPower && holdTakesShutdown) {
                    delay(2000L)
                    shuttingDown = true
                    if (!shutdownSent) {
                        shutdownSent = true
                        onControl(CONTROL_POWER, 2) // value 2 = shutdown (shutdown_ex)
                    }
                }
            }

            val holdShown = holdingPower && holdTakesShutdown
            val powerColor = when {
                shuttingDown && holdShown -> Color(0xFF960000)
                holdShown -> Color(0xFFB48200)
                thetisStarting -> Color(0xFFB48200)
                powerOn -> Color(0xFF009600)
                else -> Color(0xFF960000)
            }
            val powerText = when {
                shuttingDown && holdShown -> stringResource(R.string.radio_power_shutdown)
                holdShown -> stringResource(R.string.radio_power_hold)
                thetisStarting -> stringResource(R.string.radio_power_starting)
                powerOn -> stringResource(R.string.radio_power_on)
                else -> stringResource(R.string.radio_power_off)
            }

            // Greyed out, and deaf to presses, when the radio software behind
            // the server does not take it (today both do).
            Button(
                onClick = { }, // handled by pointerInput
                enabled = radioTakesPower,
                colors = ButtonDefaults.buttonColors(containerColor = powerColor),
                modifier = if (!radioTakesPower) Modifier else Modifier.pointerInput(Unit) {
                    awaitEachGesture {
                        awaitFirstDown(requireUnconsumed = false)
                        holdStartMs = System.currentTimeMillis()
                        holdTakesShutdown = currentTakesShutdown
                        holdingPower = true
                        shuttingDown = false
                        shutdownSent = false
                        // Wait for release
                        while (true) {
                            val event = awaitPointerEvent()
                            event.changes.forEach { it.consume() }
                            if (event.changes.all { !it.pressed }) break
                        }
                        val wasShutdown = shutdownSent
                        val holdMs = System.currentTimeMillis() - holdStartMs
                        holdingPower = false
                        shuttingDown = false
                        // Short click (<1.5s) = toggle power, long hold = ignore;
                        // without the shutdown (as decided at the start) every
                        // release is a click.
                        if (currentTakesPower && !wasShutdown && (holdMs < 1500 || !holdTakesShutdown) && !currentThetisStarting) {
                            val newVal = if (currentPowerOn) 0 else 1
                            onControl(CONTROL_POWER, newVal)
                        }
                    }
                },
            ) {
                Text(
                    text = powerText,
                    color = Color.White,
                    fontWeight = FontWeight.Bold,
                )
            }

            // NR cycle: OFF -> NR1 -> NR2 -> NR3 -> NR4 -> OFF
            val nrLabel = if (nrLevel == 0) "NR" else "NR$nrLevel"
            Button(
                onClick = {
                    val newVal = if (nrLevel >= 4) 0 else nrLevel + 1
                    onControl(CONTROL_NR, newVal)
                },
                colors = if (nrLevel > 0) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text(nrLabel, color = Color.White, fontWeight = if (nrLevel > 0) FontWeight.Bold else FontWeight.Normal)
            }

            // ANF toggle
            Button(
                onClick = {
                    val newVal = if (anfOn) 0 else 1
                    onControl(CONTROL_ANF, newVal)
                },
                colors = if (anfOn) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text("ANF", color = Color.White, fontWeight = if (anfOn) FontWeight.Bold else FontWeight.Normal)
            }

            // AGC toggle
            Button(
                onClick = { onAgcToggle(!agcEnabled) },
                colors = if (agcEnabled) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text("AGC", color = Color.White, fontWeight = if (agcEnabled) FontWeight.Bold else FontWeight.Normal)
            }
        }

        // Thetis autostart: opt-in for what a short press on the power button
        // above does. This is the setting only - SdrViewModel.syncThetisAutostart()
        // hands it to the engine, which decides the launch (the same rule as the
        // desktop).
        val context = LocalContext.current
        val prefs = remember { context.getSharedPreferences(com.sdrremote.prefs.LocalAudioPrefs.STORE, Context.MODE_PRIVATE) }
        var autostart by remember { mutableStateOf(prefs.getBoolean("thetis_autostart", false)) }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Checkbox(
                checked = autostart,
                enabled = radioTakesThetisAutostart,
                onCheckedChange = {
                    autostart = it
                    prefs.edit().putBoolean("thetis_autostart", it).apply()
                },
            )
            Text(
                stringResource(R.string.radio_thetis_autostart, radioSoftwareName),
                fontSize = 13.sp,
                color = if (radioTakesThetisAutostart) Color.Unspecified else Color.Gray,
            )
        }

        // Row 2: NB cycle (OFF → NB1 → NB2 → OFF)
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            val nbLabel = when (nbLevel) { 1 -> "NB1"; 2 -> "NB2"; else -> "NB" }
            Button(
                onClick = {
                    val newVal = if (nbLevel >= 2) 0 else nbLevel + 1
                    onControl(CONTROL_NB, newVal)
                },
                colors = if (nbLevel > 0) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text(nbLabel, color = Color.White, fontWeight = if (nbLevel > 0) FontWeight.Bold else FontWeight.Normal)
            }

            // Diversity toggle
            Button(
                onClick = {
                    onControl(CONTROL_DIVERSITY, if (diversityEnabled) 0 else 1)
                },
                enabled = radioTakesDiversity,
                colors = if (diversityEnabled) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text("DIV", color = Color.White, fontWeight = if (diversityEnabled) FontWeight.Bold else FontWeight.Normal)
            }
        }

        // Diversity circle plot (visible when diversity enabled)
        // Not while the radio software does not take diversity: a state left by
        // an earlier program would otherwise open a live null search under a
        // grey DIV.
        AnimatedVisibility(visible = diversityEnabled && radioTakesDiversity) {
            DiversityCirclePlot(
                phase = diversityPhase,
                gainRx1 = diversityGainRx1,
                gainRx2 = diversityGainRx2,
                ref = diversityRef,
                autonullResult = diversityAutonullResult,
                onControl = onControl,
            )
        }

        Spacer(Modifier.height(8.dp))

        // TX Profile dropdown: uses server names (TCI) or manual config (CAT)
        val effectiveProfiles = if (serverTxProfileNames.isNotEmpty()) {
            serverTxProfileNames.mapIndexed { i, name -> i to name }
        } else {
            txProfiles
        }
        if (effectiveProfiles.isNotEmpty()) {
            var profileExpanded by remember { mutableStateOf(false) }
            val profileNames = effectiveProfiles.toMap()
            val currentName = profileNames[txProfile] ?: "?"
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(stringResource(R.string.radio_tx_profile))
                Box {
                    Button(
                        onClick = { profileExpanded = true },
                        colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4)),
                    ) {
                        Text(currentName, fontWeight = FontWeight.Bold)
                    }
                    DropdownMenu(
                        expanded = profileExpanded,
                        onDismissRequest = { profileExpanded = false },
                    ) {
                        effectiveProfiles.forEach { (idx, name) ->
                            DropdownMenuItem(
                                text = { Text(name, fontWeight = if (idx == txProfile) FontWeight.Bold else FontWeight.Normal) },
                                onClick = {
                                    onControl(CONTROL_TX_PROFILE, idx)
                                    profileExpanded = false
                                },
                            )
                        }
                    }
                }
            }
        }

        // TUNE button (Thetis carrier with PA bypass). What it shows, the PA to
        // standby and back, and a TUNE that ended elsewhere: the bridge's
        // machine (sdr_remote_logic::tune_button, the desktop's), which lives
        // in the ViewModel and not in this screen (2.13.3 build 4).
        if (connected && powerOn) {
            Spacer(Modifier.height(4.dp))
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val tuneColor = when {
                    thetisTuneShown -> Color(0xFFDC3C3C)
                    thetisTuneWaiting -> Color(0xFFB48200)
                    else -> Color(0xFF505050)
                }
                Button(
                    enabled = thetisTuneCanPress,
                    onClick = onThetisTune,
                    colors = ButtonDefaults.buttonColors(containerColor = tuneColor),
                ) {
                    Text(
                        when {
                            thetisTuneShown -> "TUNE ON"
                            thetisTuneWaiting -> "PA STBY..."
                            else -> "TUNE"
                        },
                        color = Color.White,
                        fontWeight = if (thetisTuneShown) FontWeight.Bold else FontWeight.Normal,
                    )
                }
                if (thetisTuneShown) {
                    Text(stringResource(R.string.radio_carrier_on), color = Color(0xFFFF6464))
                }
            }
        }

        Spacer(Modifier.height(4.dp))

        // Drive level slider
        DriveSlider(driveLevel = driveLevel, onDriveChange = onDriveChange)
    }
}

private val SliderNestedScrollConnection = object : NestedScrollConnection {
    override fun onPreScroll(available: Offset, source: androidx.compose.ui.input.nestedscroll.NestedScrollSource): Offset {
        return Offset(0f, available.y)
    }
}

@Composable
private fun DriveSlider(driveLevel: Int, onDriveChange: (Int) -> Unit) {
    // Back to the drive Thetis reports after the release: a PA in Operate holds
    // its own, and a value it sets back did not change the server's.
    val drive = rememberFollowingValue(driveLevel.toFloat())

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .nestedScroll(SliderNestedScrollConnection),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(R.string.radio_drive), modifier = Modifier.weight(0.2f))
        Slider(
            value = drive.value,
            onValueChange = { drive.drag(it) },
            onValueChangeFinished = {
                onDriveChange(drive.value.toInt())
                drive.release()
            },
            valueRange = 0f..100f,
            modifier = Modifier.weight(0.6f),
        )
        Text("${drive.value.toInt()}%", modifier = Modifier.weight(0.2f))
    }
}

// Filter width buttons. The rule - which width comes next, where the edges go,
// what the label says - lives in sdr-remote-logic (filter_width) and is shared
// with the desktop. Compose had its own copy until build 47: it kept the low
// edge and added the width, showed the nearest step instead of the real width,
// and that copy is the one a reported lock-up happened in.
@Composable
fun FilterBandwidthControl(
    filterLowHz: Int,
    filterHighHz: Int,
    mode: Int,
    onFilterChange: (low: Int, high: Int) -> Unit,
) {
    val m = mode.toUByte()
    val narrower = remember(m, filterLowHz, filterHighHz) { filterStep(m, filterLowHz, filterHighHz, false) }
    val wider = remember(m, filterLowHz, filterHighHz) { filterStep(m, filterLowHz, filterHighHz, true) }
    val label = remember(m, filterLowHz, filterHighHz) { filterWidthLabel(m, filterLowHz, filterHighHz) }

    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Button(
            onClick = { narrower?.let { onFilterChange(it.lowHz, it.highHz) } },
            enabled = narrower != null,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF404040)),
        ) {
            Text("-", fontWeight = FontWeight.Bold, fontSize = 18.sp)
        }

        Spacer(Modifier.width(12.dp))

        Text(
            text = label,
            fontWeight = FontWeight.Bold,
            fontSize = 16.sp,
            textAlign = TextAlign.Center,
            // Wide enough for "2.42 kHz": the label is the real width now, not a step.
            modifier = Modifier.width(96.dp),
        )

        Spacer(Modifier.width(12.dp))

        Button(
            onClick = { wider?.let { onFilterChange(it.lowHz, it.highHz) } },
            enabled = wider != null,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF404040)),
        ) {
            Text("+", fontWeight = FontWeight.Bold, fontSize = 18.sp)
        }
    }
}

// ── Diversity circle plot ──────────────────────────────────────────────

private const val CONTROL_DIVERSITY_PHASE = 0x45
private const val CONTROL_DIVERSITY_GAIN_RX1 = 0x43
private const val CONTROL_DIVERSITY_GAIN_RX2 = 0x44
private const val CONTROL_DIVERSITY_AUTONULL = 0x4A

@Composable
private fun DiversityCirclePlot(
    phase: Float,
    gainRx1: Float,
    gainRx2: Float,
    ref: Int,
    autonullResult: Int,
    onControl: (Int, Int) -> Unit,
) {
    val gainMax = 5f
    val nonRefGain = if (ref == 1) gainRx2 else gainRx1

    Column(
        modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // Circle plot
        val plotSize = 180f
        Canvas(modifier = Modifier.size(plotSize.dp)) {
            val cx = size.width / 2f
            val cy = size.height / 2f
            val radius = (size.width / 2f) * 0.9f

            val gridColor = Color(0xFF444466)
            val axisColor = Color(0xFF555588)
            val vectorColor = Color(0xFF00CC88)

            // Concentric gain circles
            for (i in 1..4) {
                val r = radius * i / 4f
                drawCircle(gridColor, r, center = Offset(cx, cy), style = Stroke(1f))
            }
            // Cross axes
            drawLine(axisColor, Offset(cx - radius, cy), Offset(cx + radius, cy), strokeWidth = 1f)
            drawLine(axisColor, Offset(cx, cy - radius), Offset(cx, cy + radius), strokeWidth = 1f)

            // Phase vector
            val phaseRad = Math.toRadians(phase.toDouble()).toFloat()
            val gainNorm = (nonRefGain / gainMax).coerceIn(0f, 1f)
            val tipX = cx + cos(phaseRad) * radius * gainNorm
            val tipY = cy - sin(phaseRad) * radius * gainNorm

            // Vector line
            drawLine(vectorColor, Offset(cx, cy), Offset(tipX, tipY), strokeWidth = 3f)
            // Tip circle
            drawCircle(vectorColor, 6f, center = Offset(tipX, tipY))
        }

        // Readout
        Text(
            text = stringResource(R.string.radio_phase_gain, phase, nonRefGain),
            color = Color(0xFFC8C8DC),
            fontSize = 12.sp,
        )

        Spacer(Modifier.height(4.dp))

        // Smart Auto Null button with result display
        var autoNullActive by remember { mutableStateOf(false) }
        var seenZero by remember { mutableStateOf(false) }
        var improvementDb by remember { mutableStateOf<Float?>(null) }

        // Detect done via 0→result transition:
        // Server resets to 0 at start, then sets result when done
        if (autoNullActive) {
            if (autonullResult == 0) {
                seenZero = true
            } else if (seenZero) {
                val improvement = (autonullResult - 32000).toFloat() / 10f
                improvementDb = improvement
                autoNullActive = false
                seenZero = false
            }
        }

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(
                onClick = {
                    if (!autoNullActive) {
                        autoNullActive = true
                        seenZero = false
                        improvementDb = null
                        onControl(CONTROL_DIVERSITY_AUTONULL, 1)
                    }
                },
                colors = if (autoNullActive) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF5078B4))
                } else {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF404040))
                },
            ) {
                Text(
                    if (autoNullActive) stringResource(R.string.radio_smart_null_active) else stringResource(R.string.radio_smart_null),
                    color = Color.White,
                )
            }

            // Show improvement result
            improvementDb?.let { db ->
                val color = if (db > 0.5f) Color(0xFF00CC00) else Color(0xFFCC6600)
                Text(
                    "%+.1f dB".format(db),
                    color = color,
                    fontSize = 14.sp,
                )
            }
        }

        // Timeout after 60s
        LaunchedEffect(autoNullActive) {
            if (autoNullActive) {
                delay(60000)
                autoNullActive = false
            }
        }
    }
}
