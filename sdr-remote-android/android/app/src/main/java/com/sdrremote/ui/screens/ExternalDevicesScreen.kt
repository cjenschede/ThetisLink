// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.screens

import com.sdrremote.prefs.YaesuTxPrefs
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.text.font.FontFamily
import com.sdrremote.ui.components.Fold
import com.sdrremote.ui.components.rememberFollowingValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Constraints
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.sdrremote.R
import com.sdrremote.SdrUiState
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt
import uniffi.sdr_remote.yaesuSMeterDbm

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ExternalDevicesScreen(
    state: SdrUiState,
    onSetSwitchA: (Int) -> Unit,
    onSetSwitchB: (Int) -> Unit,
    onSpeOperate: () -> Unit = {},
    onSpeTune: () -> Unit = {},
    onSpeAntenna: () -> Unit = {},
    onSpeInput: () -> Unit = {},
    onSpePower: () -> Unit = {},
    onSpeOff: () -> Unit = {},
    onSpePowerOn: () -> Unit = {},
    onSpeDriveDown: () -> Unit = {},
    onSpeDriveUp: () -> Unit = {},
    onTunerTune: () -> Unit = {},
    onTunerAbort: () -> Unit = {},
    onTunerSetting: (UByte, UByte, Float) -> Unit = { _, _, _ -> },
    onRf2kOperate: (Boolean) -> Unit = {},
    onRf2kTune: () -> Unit = {},
    onRf2kAnt1: () -> Unit = {},
    onRf2kAnt2: () -> Unit = {},
    onRf2kAnt3: () -> Unit = {},
    onRf2kAnt4: () -> Unit = {},
    onRf2kAntExt: () -> Unit = {},
    onRf2kErrorReset: () -> Unit = {},
    onRf2kClose: () -> Unit = {},
    onRf2kDriveUp: () -> Unit = {},
    onRf2kDriveDown: () -> Unit = {},
    onRf2kTunerMode: (UByte) -> Unit = {},
    onRf2kTunerBypass: (Boolean) -> Unit = {},
    onRf2kTunerReset: () -> Unit = {},
    onRf2kTunerStore: () -> Unit = {},
    onRf2kTunerLUp: () -> Unit = {},
    onRf2kTunerLDown: () -> Unit = {},
    onRf2kTunerCUp: () -> Unit = {},
    onRf2kTunerCDown: () -> Unit = {},
    onRf2kTunerK: () -> Unit = {},
    onUbRetract: () -> Unit = {},
    onUbSetFrequency: (Int, Int) -> Unit = { _, _ -> },
    onUbReadElements: () -> Unit = {},
    onRotorGoTo: (Int) -> Unit = {},
    onRotorStop: () -> Unit = {},
    onRotorCw: () -> Unit = {},
    onRotorCcw: () -> Unit = {},
    onYaesuEnable: (Boolean) -> Unit = {},
    onYaesuPowerOnOff: (Boolean) -> Unit = {},
    onYaesuPtt: (Boolean) -> Unit = {},
    onYaesuVolume: (Float) -> Unit = {},
    onYaesuSelectVfo: (Int) -> Unit = {},
    onYaesuMode: (Int) -> Unit = {},
    onYaesuButton: (Int) -> Unit = {},
    onYaesuRecallMemory: (Int) -> Unit = {},
    onYaesuControl: (Int, Int) -> Unit = { _, _ -> }, // (controlId, value)
    onYaesuFreq: (Long) -> Unit = {},
    onYaesuSelectRadio: (Int) -> Unit = {},
    onYaesuDspControl: (Int, Int) -> Unit = { _, _ -> },
    onYaesuEqBand: (Int, Float) -> Unit = { _, _ -> },
    onYaesuEqEnabled: (Boolean) -> Unit = {},
    onYaesuCompressor: (Int) -> Unit = {},
    onYaesuTxAgc: (Boolean) -> Unit = {},
    onYaesuTxGain: (Float) -> Unit = {},
    onYaesuChoosePreset: (String) -> Unit = {},
    yaesuTxLoad: com.sdrremote.viewmodel.YaesuTxLoad? = null,
    yaesuActive: Boolean = false,
    selectedTab: Int = 0,
    onTabChange: (Int) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val hasAmplitec = state.amplitecConnected || state.amplitecSwitchA > 0
    val hasTuner = state.tunerConnected
    val hasSpe = state.speAvailable && state.speActive
    val hasRf2k = state.rf2kAvailable && state.rf2kActive
    val hasUltraBeam = state.ubAvailable
    val hasRotor = state.rotorAvailable
    val hasYaesu = state.yaesu.yaesuConnected || state.yaesu.yaesu2Connected

    if (!hasAmplitec && !hasTuner && !hasSpe && !hasRf2k && !hasUltraBeam && !hasRotor && !hasYaesu) {
        Column(
            modifier = modifier
                .fillMaxSize()
                .padding(16.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Text(stringResource(R.string.dev_no_devices), style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(8.dp))
            Text(
                stringResource(R.string.dev_configure_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        return
    }

    // Build tab list based on available devices
    val tabs = remember(hasAmplitec, hasTuner, hasSpe, hasRf2k, hasUltraBeam, hasRotor, hasYaesu) {
        buildList {
            if (hasAmplitec) add("Amplitec" to 0)
            if (hasTuner) add("JC-Xs" to 1)
            if (hasSpe) add("SPE" to 2)
            if (hasRf2k) add("RF2K-S" to 3)
            if (hasUltraBeam) add("UBeam" to 4)
            if (hasRotor) add("Rotor" to 5)
            if (hasYaesu) add("Yaesu" to 6)
        }
    }

    // Ensure selected tab is valid
    val validTab = tabs.firstOrNull { it.second == selectedTab } ?: tabs.firstOrNull()
    if (validTab != null && validTab.second != selectedTab) {
        onTabChange(validTab.second)
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(16.dp),
    ) {
        // Tab selector (2 rows of 3)
        if (tabs.size > 1) {
            val row1 = tabs.take(3)
            val row2 = tabs.drop(3)
            SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                row1.forEachIndexed { index, (label, id) ->
                    SegmentedButton(
                        selected = selectedTab == id,
                        onClick = { onTabChange(id) },
                        shape = SegmentedButtonDefaults.itemShape(index = index, count = row1.size),
                    ) { Text(label, fontSize = 11.sp, maxLines = 1) }
                }
            }
            if (row2.isNotEmpty()) {
                Spacer(Modifier.height(2.dp))
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    row2.forEachIndexed { index, (label, id) ->
                        SegmentedButton(
                            selected = selectedTab == id,
                            onClick = { onTabChange(id) },
                            shape = SegmentedButtonDefaults.itemShape(index = index, count = row2.size),
                        ) { Text(label, fontSize = 11.sp, maxLines = 1) }
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
        }

        // Content
        when (selectedTab) {
            0 -> AmplitecTab(state, onSetSwitchA, onSetSwitchB)
            1 -> TunerTab(state, onTunerTune, onTunerAbort, onTunerSetting)
            2 -> SpeExpertTab(state, onSpeOperate, onSpeTune, onSpeAntenna, onSpeInput, onSpePower, onSpeOff, onSpePowerOn, onSpeDriveDown, onSpeDriveUp)
            3 -> Rf2kTab(state, onRf2kOperate, onRf2kTune, onRf2kAnt1, onRf2kAnt2, onRf2kAnt3, onRf2kAnt4, onRf2kAntExt, onRf2kErrorReset, onRf2kClose, onRf2kDriveUp, onRf2kDriveDown, onRf2kTunerMode, onRf2kTunerBypass, onRf2kTunerReset, onRf2kTunerStore, onRf2kTunerLUp, onRf2kTunerLDown, onRf2kTunerCUp, onRf2kTunerCDown, onRf2kTunerK)
            4 -> UltraBeamTab(state, onUbSetFrequency, onUbRetract, onUbReadElements)
            5 -> RotorTab(state, onRotorGoTo, onRotorStop, onRotorCw, onRotorCcw)
            6 -> YaesuTab(state, onYaesuEnable, onYaesuPtt, onYaesuVolume, onYaesuSelectVfo, onYaesuMode, onYaesuButton, onYaesuRecallMemory, onYaesuControl, onYaesuFreq, yaesuActive, onYaesuEqBand, onYaesuEqEnabled, onYaesuTxGain, onYaesuSelectRadio, onYaesuDspControl, onYaesuCompressor, onYaesuTxAgc, onPowerOnOff = onYaesuPowerOnOff,
                onChoosePreset = onYaesuChoosePreset, yaesuTxLoad = yaesuTxLoad)
        }
    }
}

/**
 * Whether the radio software transmits, as far as this app knows: from here, from another client or
 * at the radio PC; a Yaesu is not in it. No antenna is switched then; the server refuses it. The rule of
 * `radio_software_transmits` in the desktop client: a copy on purpose, in a second language.
 */
private fun radioSoftwareTransmits(state: SdrUiState): Boolean = state.thetisTransmitting || state.otherTx || state.radioTransmits

@Composable
private fun AmplitecTab(
    state: SdrUiState,
    onSetSwitchA: (Int) -> Unit,
    onSetSwitchB: (Int) -> Unit,
) {
    val labels = remember(state.amplitecLabels) {
        if (state.amplitecLabels.isNotEmpty()) {
            state.amplitecLabels.split(",")
        } else {
            (1..12).map { it.toString() }
        }
    }

    fun labelA(pos: Int): String = labels.getOrElse(pos - 1) { pos.toString() }
    fun labelB(pos: Int): String = labels.getOrElse(pos + 5) { pos.toString() }

    // Header
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            "Amplitec 6/2",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        StatusIndicator(state.amplitecConnected)
    }

    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

    // Port A (TX+RX)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.dev_port_a),
            fontWeight = FontWeight.Bold,
            style = MaterialTheme.typography.titleSmall,
        )
        if (state.amplitecSwitchA > 0) {
            Text(
                stringResource(R.string.dev_amplitec_current, labelA(state.amplitecSwitchA)),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    Spacer(Modifier.height(4.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (pos in 1..6) {
            // The rule of `antenna_state` (sdr-remote-theme, desktop client and server): a copy on
            // purpose, in a second language. Own first, then the other port's.
            val isActive = state.amplitecSwitchA == pos
            val isBlocked = state.amplitecSwitchB == pos
            AmplitecAntennaButton(
                pos = pos,
                alias = labelA(pos),
                enabled = state.amplitecConnected && !radioSoftwareTransmits(state),
                isActive = isActive,
                isBlocked = isBlocked,
                onClick = { onSetSwitchA(pos) },
                modifier = Modifier.weight(1f),
            )
        }
    }

    Spacer(Modifier.height(12.dp))

    // Port B (RX)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.dev_port_b),
            fontWeight = FontWeight.Bold,
            style = MaterialTheme.typography.titleSmall,
        )
        if (state.amplitecSwitchB > 0) {
            Text(
                stringResource(R.string.dev_amplitec_current, labelB(state.amplitecSwitchB)),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    Spacer(Modifier.height(4.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (pos in 1..6) {
            // The same copy of `antenna_state` as port A above, from port B's side.
            val isActive = state.amplitecSwitchB == pos
            val isBlocked = state.amplitecSwitchA == pos
            AmplitecAntennaButton(
                pos = pos,
                alias = labelB(pos),
                // Port B also not while the Yaesu on it transmits: the rule of
                // `amplitec_port_usable` in the desktop client, a copy on purpose in a second language.
                enabled = state.amplitecConnected && !radioSoftwareTransmits(state) && !state.amplitecBOnAir,
                isActive = isActive,
                isBlocked = isBlocked,
                onClick = { onSetSwitchB(pos) },
                modifier = Modifier.weight(1f),
            )
        }
    }
}

/**
 * Two-line antenna button - visually matched to the server and
 * desktop version (`antenna_button` in `amplitec.rs` / `devices.rs`).
 * Top line: `Ant<N>` (small, identifier).
 * Bottom line: alias (larger, functional name); only when the
 * alias differs from the Ant<N> default, because otherwise it visually becomes a
 * double line.
 *
 * No rename here: labels are managed server-side only.
 */
@Composable
private fun AmplitecAntennaButton(
    pos: Int,
    alias: String,
    enabled: Boolean,
    isActive: Boolean,
    isBlocked: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val posText = "Ant$pos"
    val showAlias = alias.isNotBlank() && alias != posText && alias != pos.toString()
    val colors = when {
        isActive -> ButtonDefaults.buttonColors(
            containerColor = Color(0xFF64A0E6),
            contentColor = Color.White,
        )
        isBlocked -> ButtonDefaults.outlinedButtonColors(contentColor = Color.Gray)
        else -> ButtonDefaults.outlinedButtonColors()
    }
    Button(
        onClick = onClick,
        enabled = enabled,
        colors = colors,
        contentPadding = PaddingValues(horizontal = 6.dp, vertical = 4.dp),
        modifier = modifier,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                posText,
                fontSize = 10.sp,
                fontWeight = FontWeight.Normal,
                maxLines = 1,
            )
            if (showAlias) {
                Text(
                    alias,
                    fontSize = 13.sp,
                    fontWeight = if (isActive) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun TunerTab(
    state: SdrUiState,
    onTunerTune: () -> Unit,
    onTunerAbort: () -> Unit,
    onTunerSetting: (UByte, UByte, Float) -> Unit,
) {
    val amber = Color(0xFFFFAA28)

    // Header
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            stringResource(R.string.dev_tuner_title),
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        StatusIndicator(state.tunerConnected)
    }

    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

    // Status
    val stateText = when (state.tunerState) {
        1 -> "Tuning..."
        2 -> "Tune OK"
        3 -> "Timeout"
        4 -> "Aborted"
        else -> "Idle"
    }
    val stateColor = when (state.tunerState) {
        1 -> Color(0xFF3C78DC) // Blue
        2 -> Color(0xFF32B432) // Green
        3, 4 -> amber
        else -> MaterialTheme.colorScheme.onSurfaceVariant
    }

    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(stringResource(R.string.dev_status_label))
        Text(
            stateText,
            color = stateColor,
            fontWeight = FontWeight.Bold,
            fontSize = 18.sp,
        )
    }

    Spacer(Modifier.height(16.dp))

    // Tune + Abort buttons
    val canStart = state.tunerConnected && state.tunerCanTune
            && (state.tunerState == 0 || state.tunerState == 2)
    val tuneColor = when (state.tunerState) {
        1 -> Color(0xFF3C78DC) // Tuning = blue
        2 -> Color(0xFF32B432) // Done OK = green
        3, 4 -> amber // Timeout/Aborted = amber
        else -> Color(0xFF505050) // Idle = grey
    }
    val tuneText = when (state.tunerState) {
        1 -> "Tuning..."
        2 -> "Tune OK"
        3, 4 -> "Tune X"
        else -> "Tune"
    }

    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            onClick = onTunerTune,
            enabled = canStart,
            colors = ButtonDefaults.buttonColors(containerColor = tuneColor),
            modifier = Modifier.height(48.dp).width(140.dp),
        ) {
            Text(tuneText, color = Color.White, fontWeight = FontWeight.Bold, fontSize = 16.sp)
        }

        Button(
            onClick = onTunerAbort,
            enabled = state.tunerState == 1,
            modifier = Modifier.height(48.dp),
        ) {
            Text(stringResource(R.string.dev_abort), fontSize = 14.sp)
        }
    }

    if (!state.tunerCanTune && state.tunerConnected) {
        Spacer(Modifier.height(8.dp))
        Text(
            stringResource(R.string.dev_tuner_unavailable),
            color = amber,
            fontSize = 14.sp,
        )
    }

    // Every tuner's live yellow wire and five settings, as on the server
    // screen, and adjustable from here.
    for (t in state.tunersLive) {
        Spacer(Modifier.height(12.dp))
        TunerLiveCard(t, amber, onTunerSetting)
    }
}

@Composable
private fun SpeExpertTab(
    state: SdrUiState,
    onSpeOperate: () -> Unit,
    onSpeTune: () -> Unit,
    onSpeAntenna: () -> Unit,
    onSpeInput: () -> Unit,
    onSpePower: () -> Unit,
    onSpeOff: () -> Unit,
    onSpePowerOn: () -> Unit,
    onSpeDriveDown: () -> Unit,
    onSpeDriveUp: () -> Unit,
) {
    val amber = Color(0xFFFFAA28)

    // Header
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            "SPE Expert 1.3K-FA",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        if (state.speActive) {
            Text(stringResource(R.string.dev_active), color = Color(0xFF4CAF50), fontWeight = FontWeight.Bold, fontSize = 12.sp)
        } else {
            Text(stringResource(R.string.dev_inactive), color = Color(0xFF9E9E9E), fontSize = 12.sp)
        }
        StatusIndicator(state.speConnected)
    }

    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

    // Warning / Alarm (prominent, above everything)
    if (state.speAlarm != 'N'.code && state.speAlarm != 0) {
        Text(
            "ALARM: ${state.speAlarm.toChar()}",
            color = Color(0xFFF44336),
            fontWeight = FontWeight.Bold,
            fontSize = 16.sp,
        )
        Spacer(Modifier.height(4.dp))
    } else if (state.speWarning != 'N'.code && state.speWarning != 0) {
        Text(
            "Warning: ${state.speWarning.toChar()}",
            color = amber,
            fontWeight = FontWeight.Bold,
            fontSize = 16.sp,
        )
        Spacer(Modifier.height(4.dp))
    }

    // Row 1: Power On/Off | Operate (state+color) | Tune
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Power: shows current state
        if (!state.speConnected || state.speState == 0) {
            Button(
                onClick = onSpePowerOn,
                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF787878)),
                modifier = Modifier.height(44.dp),
            ) {
                Text(stringResource(R.string.dev_power_off), color = Color.White, fontWeight = FontWeight.Bold)
            }
        } else {
            Button(
                onClick = onSpeOff,
                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF009600)),
                modifier = Modifier.height(44.dp),
            ) {
                Text(stringResource(R.string.dev_power_on), color = Color.White, fontWeight = FontWeight.Bold)
            }
        }

        // Operate/Standby: shows current state with color
        val (opText, opColor) = when (state.speState) {
            2 -> stringResource(R.string.dev_operate) to Color(0xFF32B432)
            1 -> stringResource(R.string.dev_standby) to amber
            else -> stringResource(R.string.dev_off) to Color(0xFF787878)
        }
        Button(
            onClick = onSpeOperate,
            enabled = state.speConnected,
            colors = ButtonDefaults.buttonColors(containerColor = opColor),
            modifier = Modifier.height(44.dp),
        ) {
            Text(opText, color = Color.White, fontWeight = FontWeight.Bold)
        }

        // Tune
        Button(
            onClick = onSpeTune,
            enabled = state.speConnected && state.speState == 2,
            modifier = Modifier.height(44.dp),
        ) {
            Text("Tune")
        }
    }

    Spacer(Modifier.height(8.dp))

    // Row 2: Ant{N} | In {N} | Low/Mid/High
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val bypassSuffix = if (state.speAtuBypassed) "b" else ""
        Button(
            onClick = onSpeAntenna,
            enabled = state.speConnected,
            modifier = Modifier.height(40.dp),
        ) {
            Text("Ant${state.speAntenna}$bypassSuffix")
        }

        Button(
            onClick = onSpeInput,
            enabled = state.speConnected,
            modifier = Modifier.height(40.dp),
        ) {
            Text("In ${state.speInput}")
        }

        val powerLevelText = when (state.spePowerLevel) {
            0 -> stringResource(R.string.dev_low)
            1 -> stringResource(R.string.dev_mid)
            2 -> stringResource(R.string.dev_high)
            else -> "?"
        }
        Button(
            onClick = onSpePower,
            enabled = state.speConnected,
            modifier = Modifier.height(40.dp),
        ) {
            Text(powerLevelText)
        }
    }

    Spacer(Modifier.height(4.dp))

    // Row 3: Drive -/+/%
    val driveEnabled = state.speConnected && state.speState == 2 && state.speActive
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Button(
            onClick = onSpeDriveDown,
            enabled = driveEnabled,
            modifier = Modifier.height(40.dp),
            contentPadding = PaddingValues(horizontal = 12.dp),
        ) {
            Text(stringResource(R.string.dev_drive_down))
}
        Text(
            "${state.driveLevel}%",
            fontWeight = FontWeight.Bold,
            fontSize = 16.sp,
        )
        Button(
            onClick = onSpeDriveUp,
            enabled = driveEnabled,
            modifier = Modifier.height(40.dp),
            contentPadding = PaddingValues(horizontal = 12.dp),
        ) {
            Text(stringResource(R.string.dev_drive_up))
        }
    }

    Spacer(Modifier.height(8.dp))

    // Power bar with peak hold
    // Auto-scale: L=500W, M=1000W, H=1500W
    val maxW = when (state.spePowerLevel) {
        0 -> 500f
        1 -> 1000f
        else -> 1500f
    }
    val frac = (state.spePowerW / maxW).coerceIn(0f, 1f)
    val peakFrac = (state.speHeldPowerW / maxW).coerceIn(0f, 1f)
    val barColor = when {
        frac > 0.9f -> Color(0xFFFF5050)
        frac > 0.7f -> amber
        else -> Color(0xFF32B432)
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(24.dp),
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            // Background
            drawRect(Color(0xFF323232))
            // Fill
            drawRect(barColor, size = Size(size.width * frac, size.height))
            // Peak hold marker
            if (peakFrac > 0.01f) {
                val peakX = size.width * peakFrac
                drawLine(
                    Color.White,
                    start = Offset(peakX, 0f),
                    end = Offset(peakX, size.height),
                    strokeWidth = 3f,
                )
            }
        }
        if (state.speHeldPowerW > 0) {
            Text(
                "${state.speHeldPowerW}W",
                color = Color.White,
                fontWeight = FontWeight.Bold,
                fontSize = 14.sp,
                modifier = Modifier.align(Alignment.Center),
            )
        }
    }

    // Division labels
    val divisions = when (state.spePowerLevel) {
        0 -> listOf("0", "100", "200", "300", "400", "500")
        1 -> listOf("0", "200", "400", "600", "800", "1k")
        else -> listOf("0", "300", "600", "900", "1.2k", "1.5k")
    }
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        divisions.forEach { label ->
            Text(label, fontSize = 9.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    Spacer(Modifier.height(8.dp))
    HorizontalDivider()
    Spacer(Modifier.height(8.dp))

    // Telemetry: Band | TX/RX | W | SWR | Temp | Voltage | Current
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(speBandName(state.speBand), fontWeight = FontWeight.Bold, fontSize = 16.sp)
        if (state.spePtt) {
            Text("TX", color = Color(0xFFF44336), fontWeight = FontWeight.Bold, fontSize = 16.sp)
            val swr = state.speSwrX10 / 10f
            val swrColor = when {
                swr > 3f -> Color(0xFFF44336)
                swr > 2f -> amber
                else -> MaterialTheme.colorScheme.onSurface
            }
            Text("SWR ${String.format("%.1f", swr)}", color = swrColor, fontWeight = FontWeight.Bold)
        } else {
            Text("RX", color = Color(0xFF4CAF50), fontWeight = FontWeight.Bold, fontSize = 16.sp)
        }
    }

    Spacer(Modifier.height(4.dp))

    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("${state.speTemp}\u00B0C", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text("${state.speVoltageX10 / 10f}V", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text("${String.format("%.1f", state.speCurrentX10 / 10f)}A", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun StatusIndicator(connected: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        val color = if (connected) Color(0xFF4CAF50) else Color(0xFFF44336)
        val text = if (connected) stringResource(R.string.dev_online) else stringResource(R.string.dev_offline)
        Text(text, fontSize = 14.sp, color = color, fontWeight = FontWeight.Bold)
    }
}

private fun speBandName(band: Int): String = when (band) {
    0 -> "160m"
    1 -> "80m"
    2 -> "60m"
    3 -> "40m"
    4 -> "30m"
    5 -> "20m"
    6 -> "17m"
    7 -> "15m"
    8 -> "12m"
    9 -> "10m"
    10 -> "6m"
    11 -> "4m"
    else -> "?"
}

// The server's band index (0 = 160 m up to 10 = 6 m), the same list as
// BAND_NAMES in the shared rf2k_drive module; a test there compares the two.
// Until build 204 this ran the other way round and showed 15 m for 40 m.
private fun rf2kBandName(band: Int): String = when (band) {
    0 -> "160m"
    1 -> "80m"
    2 -> "60m"
    3 -> "40m"
    4 -> "30m"
    5 -> "20m"
    6 -> "17m"
    7 -> "15m"
    8 -> "12m"
    9 -> "10m"
    10 -> "6m"
    else -> "?"
}

@Composable
private fun Rf2kTab(
    state: SdrUiState,
    onRf2kOperate: (Boolean) -> Unit,
    onRf2kTune: () -> Unit,
    onRf2kAnt1: () -> Unit,
    onRf2kAnt2: () -> Unit,
    onRf2kAnt3: () -> Unit,
    onRf2kAnt4: () -> Unit,
    onRf2kAntExt: () -> Unit,
    onRf2kErrorReset: () -> Unit,
    onRf2kClose: () -> Unit,
    onRf2kDriveUp: () -> Unit,
    onRf2kDriveDown: () -> Unit,
    onRf2kTunerMode: (UByte) -> Unit,
    onRf2kTunerBypass: (Boolean) -> Unit,
    onRf2kTunerReset: () -> Unit,
    onRf2kTunerStore: () -> Unit,
    onRf2kTunerLUp: () -> Unit,
    onRf2kTunerLDown: () -> Unit,
    onRf2kTunerCUp: () -> Unit,
    onRf2kTunerCDown: () -> Unit,
    onRf2kTunerK: () -> Unit,
) {
    val amber = Color(0xFFFFAA28)
    var showFwCloseConfirm by remember { mutableStateOf(false) }

    // Header
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        val title = if (state.rf2kDeviceName.isNotEmpty()) "RF2K-S (${state.rf2kDeviceName})" else "RF2K-S"
        Text(
            title,
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        if (state.rf2kActive) {
            Text(stringResource(R.string.dev_active), color = Color(0xFF4CAF50), fontWeight = FontWeight.Bold, fontSize = 12.sp)
        } else {
            Text(stringResource(R.string.dev_inactive), color = Color(0xFF9E9E9E), fontSize = 12.sp)
        }
        StatusIndicator(state.rf2kConnected)
    }

    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

    // Error bar
    if (state.rf2kErrorState != 0) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val errorText = state.rf2kErrorText.ifEmpty { stringResource(R.string.dev_error_state, state.rf2kErrorState) }
            Text(
                errorText,
                color = Color(0xFFF44336),
                fontWeight = FontWeight.Bold,
                fontSize = 14.sp,
            )
            Button(
                onClick = onRf2kErrorReset,
                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
            ) {
                Text(stringResource(R.string.dev_reset), color = Color.White)
            }
        }
        Spacer(Modifier.height(4.dp))
    }

    // Row 1: Operate/Standby + Tune + FW Close
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val (opText, opColor) = if (state.rf2kOperate) {
            stringResource(R.string.dev_operate) to Color(0xFF32B432)
        } else {
            stringResource(R.string.dev_standby) to amber
        }
        Button(
            onClick = { onRf2kOperate(!state.rf2kOperate) },
            enabled = state.rf2kConnected,
            colors = ButtonDefaults.buttonColors(containerColor = opColor),
            modifier = Modifier.height(44.dp),
        ) {
            Text(opText, color = Color.White, fontWeight = FontWeight.Bold)
        }

        Button(
            onClick = onRf2kTune,
            enabled = state.rf2kConnected && state.rf2kOperate,
            modifier = Modifier.height(44.dp),
        ) {
            Text("Tune")
        }

        Spacer(Modifier.weight(1f))

        Button(
            onClick = { showFwCloseConfirm = true },
            enabled = state.rf2kConnected,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
            modifier = Modifier.height(44.dp),
        ) {
            Text(stringResource(R.string.dev_fw_close), color = Color.White)
        }
    }

    // FW Close confirmation dialog
    if (showFwCloseConfirm) {
        AlertDialog(
            onDismissRequest = { showFwCloseConfirm = false },
            title = { Text(stringResource(R.string.dev_fw_close_confirm_title)) },
            text = { Text(stringResource(R.string.dev_fw_close_confirm_body)) },
            confirmButton = {
                Button(
                    onClick = {
                        onRf2kClose()
                        showFwCloseConfirm = false
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
                ) { Text(stringResource(R.string.common_yes), color = Color.White) }
            },
            dismissButton = {
                Button(onClick = { showFwCloseConfirm = false }) { Text(stringResource(R.string.common_no)) }
            },
        )
    }

    Spacer(Modifier.height(4.dp))

    // Power bar with peak hold
    // Auto-scale: 200, 500, 1000, 1500W
    val maxW = when {
        state.rf2kMaxForwardW > 1000 -> 1500f
        state.rf2kMaxForwardW > 500 -> 1000f
        state.rf2kMaxForwardW > 200 -> 500f
        else -> 200f
    }
    val frac = (state.rf2kForwardW / maxW).coerceIn(0f, 1f)
    val peakFrac = (state.rf2kHeldPowerW / maxW).coerceIn(0f, 1f)
    val barColor = when {
        frac > 0.9f -> Color(0xFFFF5050)
        frac > 0.7f -> amber
        else -> Color(0xFF32B432)
    }

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(24.dp),
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            drawRect(Color(0xFF323232))
            drawRect(barColor, size = Size(size.width * frac, size.height))
            if (peakFrac > 0.01f) {
                val peakX = size.width * peakFrac
                drawLine(
                    Color.White,
                    start = Offset(peakX, 0f),
                    end = Offset(peakX, size.height),
                    strokeWidth = 3f,
                )
            }
        }
        if (state.rf2kHeldPowerW > 0) {
            Text(
                "${state.rf2kHeldPowerW}W",
                color = Color.White,
                fontWeight = FontWeight.Bold,
                fontSize = 14.sp,
                modifier = Modifier.align(Alignment.Center),
            )
        }
    }

    // Division labels
    val step = (maxW / 5).toInt()
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        for (i in 0..5) {
            val watts = step * i
            val label = if (watts >= 1000) "${watts / 1000}k" else "$watts"
            Text(label, fontSize = 9.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }

    Spacer(Modifier.height(4.dp))

    // Tuner controls
    val tunerEditEnabled = state.rf2kConnected && !state.rf2kOperate && state.rf2kForwardW < 30
    val isManual = state.rf2kTunerMode == 2
    val tunerModeText = when (state.rf2kTunerMode) {
        0 -> "OFF"
        1 -> "BYP"
        2 -> "MAN"
        3, 5 -> "TUNING"
        4 -> "AUTO"
        else -> "?"
    }
    val tunerColor = when (state.rf2kTunerMode) {
        3, 5 -> amber
        4 -> Color(0xFF32B432)
        2 -> Color(0xFF64A0FF)
        else -> MaterialTheme.colorScheme.onSurface
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(stringResource(R.string.dev_tuner_label, tunerModeText), color = tunerColor, fontWeight = FontWeight.Bold, fontSize = 13.sp)
        // MAN/AUTO toggle: shows current state
        if (state.rf2kTunerMode == 2 || state.rf2kTunerMode == 4) {
            val toggleText = if (isManual) stringResource(R.string.dev_manual) else stringResource(R.string.dev_auto)
            Button(
                onClick = { onRf2kTunerMode(if (isManual) 1u else 0u) },
                enabled = tunerEditEnabled,
                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF64A0E6)),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text(toggleText, fontSize = 11.sp, fontWeight = FontWeight.Bold, color = Color.White) }
        }
        // Bypass: shows current state with color
        val isBypass = state.rf2kTunerMode == 1 || state.rf2kTunerSetup == "BYPASS"
        val bypColor = if (isBypass) Color(0xFFFFAA28) else ButtonDefaults.buttonColors().containerColor
        Button(
            onClick = { onRf2kTunerBypass(!isBypass) },
            enabled = tunerEditEnabled,
            colors = ButtonDefaults.buttonColors(containerColor = bypColor),
            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
            modifier = Modifier.height(28.dp),
        ) {
            Text(stringResource(R.string.dev_bypass), fontSize = 11.sp,
                fontWeight = if (isBypass) FontWeight.Bold else FontWeight.Normal,
                color = if (isBypass) Color.White else Color.Unspecified)
        }
        // Reset + Store (manual only)
        Button(
            onClick = onRf2kTunerReset,
            enabled = tunerEditEnabled && isManual,
            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
            modifier = Modifier.height(28.dp),
        ) { Text(stringResource(R.string.dev_reset), fontSize = 11.sp) }
        Button(
            onClick = onRf2kTunerStore,
            enabled = tunerEditEnabled && isManual,
            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
            modifier = Modifier.height(28.dp),
        ) { Text(stringResource(R.string.dev_store), fontSize = 11.sp) }
    }

    // Manual L/C/K controls
    if (isManual) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            if (state.rf2kTunerSetup.isNotEmpty()) {
                Text(state.rf2kTunerSetup, fontSize = 12.sp)
            }
            Button(
                onClick = onRf2kTunerK,
                enabled = tunerEditEnabled,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text("K", fontSize = 11.sp) }
            Text("L:${state.rf2kTunerLNh}", fontSize = 12.sp)
            Button(
                onClick = onRf2kTunerLDown,
                enabled = tunerEditEnabled,
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text("−", fontSize = 11.sp) }
            Button(
                onClick = onRf2kTunerLUp,
                enabled = tunerEditEnabled,
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text("+", fontSize = 11.sp) }
            Text("C:${state.rf2kTunerCPf}", fontSize = 12.sp)
            Button(
                onClick = onRf2kTunerCDown,
                enabled = tunerEditEnabled,
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text("−", fontSize = 11.sp) }
            Button(
                onClick = onRf2kTunerCUp,
                enabled = tunerEditEnabled,
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 0.dp),
                modifier = Modifier.height(28.dp),
            ) { Text("+", fontSize = 11.sp) }
        }
    } else {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (state.rf2kTunerSetup.isNotEmpty()) {
                Text(state.rf2kTunerSetup, fontSize = 12.sp)
            }
            if (state.rf2kTunerLNh > 0 || state.rf2kTunerCPf > 0) {
                Text("L:${state.rf2kTunerLNh}nH C:${state.rf2kTunerCPf}pF", fontSize = 12.sp)
            }
        }
    }

    Spacer(Modifier.height(4.dp))

    // Drive row
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val modColor = when (state.rf2kModulation) {
            "SSB" -> Color(0xFF64A0FF)
            "AM" -> amber
            "CONT" -> Color(0xFF32B432)
            else -> MaterialTheme.colorScheme.onSurface
        }
        if (state.rf2kModulation.isNotEmpty()) {
            Text(state.rf2kModulation, color = modColor, fontWeight = FontWeight.Bold)
        }
        // Same row as the SPE tab: Thetis' drive in percent, which is there in
        // Standby too, instead of the PA's own watts that read 0 when it is not
        // amplifying.
        val driveEnabled = state.rf2kConnected && state.rf2kOperate && state.rf2kActive
        Button(
            onClick = onRf2kDriveDown,
            enabled = driveEnabled,
            modifier = Modifier.height(40.dp),
            contentPadding = PaddingValues(horizontal = 12.dp),
        ) {
            Text(stringResource(R.string.dev_drive_down))
        }
        Text(
            "${state.driveLevel}%",
            fontWeight = FontWeight.Bold,
            fontSize = 16.sp,
        )
        Button(
            onClick = onRf2kDriveUp,
            enabled = driveEnabled,
            modifier = Modifier.height(40.dp),
            contentPadding = PaddingValues(horizontal = 12.dp),
        ) {
            Text(stringResource(R.string.dev_drive_up))
        }
    }

    Spacer(Modifier.height(8.dp))
    HorizontalDivider()
    Spacer(Modifier.height(8.dp))

    // Telemetry
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val swr = state.rf2kSwrX100 / 100f
        val swrColor = when {
            swr > 3f -> Color(0xFFF44336)
            swr > 2f -> amber
            else -> MaterialTheme.colorScheme.onSurface
        }
        Text("SWR ${String.format("%.2f", swr)}", color = swrColor, fontWeight = FontWeight.Bold)
        Text("${String.format("%.1f", state.rf2kTemperatureX10 / 10f)}\u00B0C", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text("${String.format("%.1f", state.rf2kVoltageX10 / 10f)}V", color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text("${String.format("%.1f", state.rf2kCurrentX10 / 10f)}A", color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    if (state.rf2kReflectedW > 0) {
        Spacer(Modifier.height(4.dp))
        Text(stringResource(R.string.dev_reflected, state.rf2kReflectedW), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    Spacer(Modifier.height(12.dp))

    // Antenna selection (at bottom). Not while something transmits: the server refuses it then.
    val antennaEnabled = state.rf2kConnected && !radioSoftwareTransmits(state) && state.rf2kForwardW < 30
    Row(
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(R.string.dev_antenna_label), fontWeight = FontWeight.Bold, fontSize = 13.sp)
        val intAnt = state.rf2kAntennaType == 0
        for ((nr, onClick) in listOf(1 to onRf2kAnt1, 2 to onRf2kAnt2, 3 to onRf2kAnt3, 4 to onRf2kAnt4)) {
            val isActive = intAnt && state.rf2kAntennaNumber == nr
            Button(
                onClick = onClick,
                enabled = antennaEnabled,
                colors = if (isActive) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF32B432))
                } else {
                    ButtonDefaults.outlinedButtonColors()
                },
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
                modifier = Modifier.defaultMinSize(minHeight = 32.dp),
            ) {
                Text("$nr", fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal)
            }
        }
    }

    // Ext, the band and the frequency on a line of their own: on a phone the
    // antenna row is full at button 4, and they fell off the edge
    // (2026-10-15; Ext stayed off until build 206).
    Spacer(Modifier.height(4.dp))
    Row(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val extActive = state.rf2kAntennaType == 1
        Button(
            onClick = onRf2kAntExt,
            enabled = antennaEnabled,
            colors = if (extActive) {
                ButtonDefaults.buttonColors(containerColor = Color(0xFF32B432))
            } else {
                ButtonDefaults.outlinedButtonColors()
            },
            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 0.dp),
            modifier = Modifier.defaultMinSize(minHeight = 32.dp),
        ) {
            Text("Ext", fontWeight = if (extActive) FontWeight.Bold else FontWeight.Normal)
        }
        Text(rf2kBandName(state.rf2kBand), fontWeight = FontWeight.Bold, fontSize = 16.sp)
        if (state.rf2kFrequencyKhz > 0) {
            Text("${state.rf2kFrequencyKhz} kHz", fontSize = 14.sp)
        }
    }
}

private fun ubBandName(band: Int): String = when (band) {
    0 -> "6m"
    1 -> "10m"
    2 -> "12m"
    3 -> "15m"
    4 -> "17m"
    5 -> "20m"
    6 -> "30m"
    7 -> "40m"
    8 -> "60m"
    9 -> "80m"
    10 -> "160m"
    else -> "?"
}

@Composable
/**
 * Determine which VFO frequency to use for UltraBeam tracking,
 * based on which Amplitec port has the UltraBeam connected.
 * Returns (frequencyHz, label): e.g. (14200000, "VFO A") or (7100000, "VFO B").
 * Falls back to VFO A if no Amplitec active or UltraBeam not found in labels.
 */
private fun ubTrackVfo(state: SdrUiState): Pair<Long, String> {
    if (state.amplitecLabels.isNotEmpty()) {
        val parts = state.amplitecLabels.split(",")
        for (i in 0 until 6) {
            if (i < parts.size) {
                val lower = parts[i].lowercase()
                if ("ultrabeam" in lower || "ultra beam" in lower || "ub" in lower) {
                    val ubPos = (i + 1)
                    if (state.amplitecSwitchB == ubPos) {
                        return Pair(state.frequencyRx2Hz, "VFO B")
                    }
                    if (state.amplitecSwitchA == ubPos) {
                        return Pair(state.frequencyHz, "VFO A")
                    }
                    break
                }
            }
        }
    }
    return Pair(state.frequencyHz, "VFO A")
}

@Composable
private fun UltraBeamTab(
    state: SdrUiState,
    onUbSetFrequency: (Int, Int) -> Unit,
    onUbRetract: () -> Unit,
    onUbReadElements: () -> Unit,
) {
    var showRetractConfirm by remember { mutableStateOf(false) }
    var ubAutoTrack by remember { mutableStateOf(false) }
    var ubLastAutoKhz by remember { mutableIntStateOf(0) }

    // Auto-track: send UltraBeam frequency when VFO changes >= 25 kHz
    if (ubAutoTrack && state.ubConnected) {
        val (trackHz, _) = ubTrackVfo(state)
        val trackKhz = (trackHz / 1000).toInt()
        val diff = kotlin.math.abs(trackKhz - ubLastAutoKhz)
        if (trackKhz in 1800..54000 && diff >= 25) {
            LaunchedEffect(trackKhz) {
                ubLastAutoKhz = trackKhz
                onUbSetFrequency(trackKhz, state.ubDirection)
            }
        }
    }

    // Header
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            "UltraBeam RCU-06",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.Bold,
        )
        if (state.ubFwMajor > 0) {
            Text(
                "FW ${state.ubFwMajor}.${state.ubFwMinor}",
                fontSize = 12.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        StatusIndicator(state.ubConnected)
    }

    HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))

    // Frequency display
    if (state.ubFrequencyKhz > 0) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val freqMhz = state.ubFrequencyKhz / 1000f
            Text(
                "${String.format("%.3f", freqMhz)} MHz",
                fontSize = 28.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                ubBandName(state.ubBand),
                fontSize = 20.sp,
            )
        }
        Spacer(Modifier.height(8.dp))
    }

    // Direction buttons
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(stringResource(R.string.dev_ub_dir), fontWeight = FontWeight.Bold)
        val dirs = listOf(stringResource(R.string.dev_ub_normal) to 0, "180\u00B0" to 1, stringResource(R.string.dev_ub_bidir) to 2)
        for ((label, dir) in dirs) {
            val isActive = state.ubDirection == dir
            Button(
                onClick = { onUbSetFrequency(state.ubFrequencyKhz, dir) },
                enabled = state.ubConnected,
                colors = if (isActive) {
                    ButtonDefaults.buttonColors(containerColor = Color(0xFF32B432))
                } else {
                    ButtonDefaults.outlinedButtonColors()
                },
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
            ) {
                Text(label, fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal)
            }
        }
    }

    Spacer(Modifier.height(8.dp))

    // Sync VFO + Auto track
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        val (trackHz, trackLabel) = ubTrackVfo(state)
        val trackKhz = (trackHz / 1000).toInt()

        Button(
            onClick = {
                if (trackKhz in 1800..54000) {
                    ubLastAutoKhz = trackKhz
                    onUbSetFrequency(trackKhz, state.ubDirection)
                }
            },
            enabled = state.ubConnected && trackKhz in 1800..54000,
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
        ) {
            Text(stringResource(R.string.dev_ub_sync, trackLabel))
        }

        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(
                checked = ubAutoTrack,
                onCheckedChange = {
                    ubAutoTrack = it
                    if (it) {
                        // Initialize last auto khz to current to prevent immediate jump
                        ubLastAutoKhz = trackKhz
                    }
                },
            )
            Text(stringResource(R.string.dev_auto), fontSize = 14.sp)
        }
    }

    Spacer(Modifier.height(8.dp))

    // Frequency step buttons
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(stringResource(R.string.dev_step), fontWeight = FontWeight.Bold)
        val steps = listOf("-100" to -100, "-25" to -25, "+25" to 25, "+100" to 100)
        for ((label, step) in steps) {
            Button(
                onClick = {
                    val newKhz = (state.ubFrequencyKhz + step).coerceIn(1800, 54000)
                    onUbSetFrequency(newKhz, state.ubDirection)
                },
                enabled = state.ubConnected && state.ubFrequencyKhz > 0,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(label, fontSize = 12.sp)
            }
        }
    }

    // Per-motor moving + progress bar (only shown while moving).
    // ubMotorsMoving is a bitfield: bit 0 = motor 1, bit 1 = motor 2.
    // The progress bar is one shared value; the RCU-06 does not report separate
    // progress per motor.
    if (state.ubMotorsMoving != 0) {
        Spacer(Modifier.height(8.dp))
        val progress = (state.ubMotorCompletion / 60f).coerceIn(0f, 1f)
        val m1Active = (state.ubMotorsMoving.toInt() and 0x01) != 0
        val m2Active = (state.ubMotorsMoving.toInt() and 0x02) != 0
        val activeColor = Color(0xFFFFAA28)
        val idleColor = Color(0xFF646464)
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                "M1",
                color = if (m1Active) activeColor else idleColor,
                fontWeight = FontWeight.Bold,
            )
            Text(
                "M2",
                color = if (m2Active) activeColor else idleColor,
                fontWeight = FontWeight.Bold,
            )
            LinearProgressIndicator(
                progress = { progress },
                modifier = Modifier.weight(1f).height(12.dp),
            )
            Text("${(progress * 100).toInt()}%", fontSize = 12.sp)
        }
    }

    Spacer(Modifier.height(8.dp))

    // Band presets
    Text(stringResource(R.string.dev_band), fontWeight = FontWeight.Bold)
    Spacer(Modifier.height(4.dp))
    val presets = listOf(
        "40m" to 7100, "30m" to 10125, "20m" to 14175, "17m" to 18118,
        "15m" to 21225, "12m" to 24940, "10m" to 28500, "6m" to 50150,
    )
    // Two rows of band presets
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        for ((name, centerKhz) in presets.take(4)) {
            Button(
                onClick = { onUbSetFrequency(centerKhz, state.ubDirection) },
                enabled = state.ubConnected,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(name, fontSize = 11.sp)
            }
        }
    }
    Spacer(Modifier.height(4.dp))
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        for ((name, centerKhz) in presets.drop(4)) {
            Button(
                onClick = { onUbSetFrequency(centerKhz, state.ubDirection) },
                enabled = state.ubConnected,
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                modifier = Modifier.weight(1f),
            ) {
                Text(name, fontSize = 11.sp)
            }
        }
    }

    Spacer(Modifier.height(8.dp))

    // Retract + Read Elements
    Row(
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Button(
            onClick = { showRetractConfirm = true },
            enabled = state.ubConnected,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
        ) {
            Text(stringResource(R.string.dev_retract), color = Color.White)
}

        Button(
            onClick = onUbReadElements,
            enabled = state.ubConnected,
        ) {
            Text(stringResource(R.string.dev_read_elements))
        }
    }

    // Retract confirmation dialog
    if (showRetractConfirm) {
        AlertDialog(
            onDismissRequest = { showRetractConfirm = false },
            title = { Text(stringResource(R.string.dev_retract_confirm_title)) },
            text = { Text(stringResource(R.string.dev_retract_confirm_body)) },
            confirmButton = {
                Button(
                    onClick = {
                        onUbRetract()
                        showRetractConfirm = false
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
                ) { Text(stringResource(R.string.common_yes), color = Color.White) }
            },
            dismissButton = {
                Button(onClick = { showRetractConfirm = false }) { Text(stringResource(R.string.common_no)) }
            },
        )
    }

    // Element lengths (read-only)
    if (state.ubElementsMm.any { it > 0 }) {
        Spacer(Modifier.height(8.dp))
        HorizontalDivider()
        Spacer(Modifier.height(8.dp))
        Text(stringResource(R.string.dev_element_lengths), fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(4.dp))
        Row(
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            state.ubElementsMm.forEachIndexed { i, mm ->
                Text("E${i + 1}: $mm", fontSize = 13.sp)
            }
        }
    }
}

@Composable
private fun RotorTab(
    state: SdrUiState,
    onGoTo: (Int) -> Unit,
    onStop: () -> Unit,
    onCw: () -> Unit,
    onCcw: () -> Unit,
) {
    var gotoInput by remember { mutableStateOf("") }
    val connected = state.rotorConnected
    val angleDeg = state.rotorAngleX10 / 10f
    val targetDeg = if (state.rotorRotating) state.rotorTargetX10 / 10f else null

    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // Header
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Rotor", fontSize = 20.sp, fontWeight = FontWeight.Bold)
            Text(
                if (connected) stringResource(R.string.dev_online) else stringResource(R.string.dev_offline),
                color = if (connected) Color(0xFF4CAF50) else Color(0xFFF44336),
                fontWeight = FontWeight.Bold,
            )
        }

        Spacer(Modifier.height(12.dp))

        // Compass circle
        CompassCircle(
            angleDeg = angleDeg,
            targetDeg = targetDeg,
            connected = connected,
            onGoTo = onGoTo,
        )

        Spacer(Modifier.height(12.dp))

        // Stop + GoTo
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(
                onClick = onStop,
                enabled = connected,
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
            ) { Text(stringResource(R.string.dev_stop)) }

            Text(stringResource(R.string.dev_goto))
            OutlinedTextField(
                value = gotoInput,
                onValueChange = { gotoInput = it },
                modifier = Modifier.width(80.dp),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                singleLine = true,
            )
            Button(
                onClick = {
                    val deg = gotoInput.toFloatOrNull()
                    if (deg != null && deg in 0f..360f) {
                        onGoTo((deg * 10).toInt())
                    }
                },
                enabled = connected,
            ) { Text(stringResource(R.string.dev_go)) }
        }
    }
}

@Composable
private fun CompassCircle(
    angleDeg: Float,
    targetDeg: Float?,
    connected: Boolean,
    onGoTo: (Int) -> Unit,
) {
    val textMeasurer = rememberTextMeasurer()
    val needleColor = Color(0xFF32C832)
    val targetColor = Color(0xFFFFC828)
    val ringColor = Color(0xFF888888)
    val tickColor = Color(0xFF666666)
    val northColor = Color(0xFFFF5050)
    val labelColor = Color(0xFFAAAAAA)
    val angleTextColor = Color.White

    Canvas(
        modifier = Modifier
            .size(260.dp)
            .pointerInput(connected) {
                if (!connected) return@pointerInput
                detectTapGestures { offset ->
                    val cx = size.width / 2f
                    val cy = size.height / 2f
                    val dx = offset.x - cx
                    val dy = offset.y - cy
                    val dist = sqrt(dx * dx + dy * dy)
                    if (dist > 30f) {
                        var deg = Math.toDegrees(atan2(dy.toDouble(), dx.toDouble())).toFloat() + 90f
                        if (deg < 0f) deg += 360f
                        if (deg >= 360f) deg -= 360f
                        val angleX10 = (deg * 10f).toInt().coerceIn(0, 3600)
                        onGoTo(angleX10)
                    }
                }
            }
    ) {
        val cx = size.width / 2f
        val cy = size.height / 2f
        val radius = size.minDimension * 0.42f

        // Background circle
        drawCircle(color = Color(0xFF1A1A1A), radius = radius + 4f, center = Offset(cx, cy))
        drawCircle(
            color = ringColor,
            radius = radius,
            center = Offset(cx, cy),
            style = Stroke(width = 2f),
        )

        // Ticks every 30 degrees
        for (i in 0 until 12) {
            val deg = i * 30f
            val rad = Math.toRadians((deg - 90f).toDouble())
            val cosR = cos(rad).toFloat()
            val sinR = sin(rad).toFloat()
            val outerR = radius
            val innerR = if (deg % 90f == 0f) radius - 12f else radius - 7f
            val strokeW = if (deg % 90f == 0f) 1.5f else 0.8f
            drawLine(
                color = tickColor,
                start = Offset(cx + cosR * innerR, cy + sinR * innerR),
                end = Offset(cx + cosR * outerR, cy + sinR * outerR),
                strokeWidth = strokeW,
            )
        }

        // N/E/S/W labels
        val labels = listOf("N" to 0f, "E" to 90f, "S" to 180f, "W" to 270f)
        for ((label, deg) in labels) {
            val rad = Math.toRadians((deg - 90f).toDouble())
            val lx = cx + cos(rad).toFloat() * (radius + 18f)
            val ly = cy + sin(rad).toFloat() * (radius + 18f)
            val color = if (label == "N") northColor else labelColor
            val result = textMeasurer.measure(
                label,
                style = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.Bold, color = color),
            )
            drawText(
                result,
                topLeft = Offset(lx - result.size.width / 2f, ly - result.size.height / 2f),
            )
        }

        // Target line
        if (targetDeg != null) {
            val rad = Math.toRadians((targetDeg - 90f).toDouble())
            val cosR = cos(rad).toFloat()
            val sinR = sin(rad).toFloat()
            drawLine(
                color = targetColor,
                start = Offset(cx + cosR * radius * 0.3f, cy + sinR * radius * 0.3f),
                end = Offset(cx + cosR * (radius - 14f), cy + sinR * (radius - 14f)),
                strokeWidth = 3f,
                cap = StrokeCap.Round,
            )
        }

        // Current angle needle
        val needleRad = Math.toRadians((angleDeg - 90f).toDouble())
        val needleCos = cos(needleRad).toFloat()
        val needleSin = sin(needleRad).toFloat()
        drawLine(
            color = needleColor,
            start = Offset(cx, cy),
            end = Offset(cx + needleCos * (radius - 6f), cy + needleSin * (radius - 6f)),
            strokeWidth = 4f,
            cap = StrokeCap.Round,
        )
        drawCircle(color = needleColor, radius = 6f, center = Offset(cx, cy))

        // Angle text below center
        val angleText = "%.1f\u00B0".format(angleDeg)
        val angleResult = textMeasurer.measure(
            angleText,
            style = TextStyle(fontSize = 20.sp, fontWeight = FontWeight.Bold, color = angleTextColor),
        )
        drawText(
            angleResult,
            topLeft = Offset(cx - angleResult.size.width / 2f, cy + radius * 0.45f),
        )
    }
}

// ========== Yaesu FT-991A ==========

@Composable
private fun YaesuTab(
    fullState: SdrUiState,
    onEnable: (Boolean) -> Unit,
    onPtt: (Boolean) -> Unit,
    onVolume: (Float) -> Unit,
    onSelectVfo: (Int) -> Unit,
    onMode: (Int) -> Unit,
    onButton: (Int) -> Unit,
    onRecallMemory: (Int) -> Unit,
    onControl: (Int, Int) -> Unit, // (controlId, value)
    onFreqChange: (Long) -> Unit = {},
    yaesuActive: Boolean = false,
    onEqBand: (Int, Float) -> Unit = { _, _ -> },
    onEqEnabled: (Boolean) -> Unit = {},
    onTxGain: (Float) -> Unit = {},
    onSelectRadio: (Int) -> Unit = {},
    onDspControl: (Int, Int) -> Unit = { _, _ -> }, // typed YaesuControl channel (control, value)
    onCompressor: (Int) -> Unit = {}, // client-side speech compressor 0-100 (shared)
    onTxAgc: (Boolean) -> Unit = {},  // client-side TX AGC on/off (shared)
    onPowerOnOff: (Boolean) -> Unit = {}, // radio power on/off (CAT PS) - only clickable on the 991A
    onChoosePreset: (String) -> Unit = {}, // a preset to the selected radio: bands and TX chain
    yaesuTxLoad: com.sdrremote.viewmodel.YaesuTxLoad? = null, // the last preset load: a signal, the values are in the store
) {
    // Android works one Yaesu radio at a time. For radio 2 we show the yaesu2_* state
    // through the existing yaesu_* field, so the rest of this composable stays
    // unchanged. The on* callbacks already route to the selected radio (the ViewModel
    // *Sel functions).
    val state = if (fullState.selectedRadio == 1) fullState.copy(yaesu = fullState.yaesu.copy(
        yaesuConnected = fullState.yaesu.yaesu2Connected,
        yaesuModel = fullState.yaesu.yaesu2Model,
        yaesuTunerState = fullState.yaesu.yaesu2TunerState,
        yaesuHiSwr = fullState.yaesu.yaesu2HiSwr,
        yaesuFreqA = fullState.yaesu.yaesu2FreqA,
        yaesuFreqB = fullState.yaesu.yaesu2FreqB,
        yaesuMode = fullState.yaesu.yaesu2Mode,
        yaesuSmeter = fullState.yaesu.yaesu2Smeter,
        yaesuTxActive = fullState.yaesu.yaesu2TxActive,
        yaesuPowerOn = fullState.yaesu.yaesu2PowerOn,
        yaesuAfGain = fullState.yaesu.yaesu2AfGain,
        yaesuTxPower = fullState.yaesu.yaesu2TxPower,
        yaesuTxPowerMax = fullState.yaesu.yaesu2TxPowerMax,
        yaesuSquelch = fullState.yaesu.yaesu2Squelch,
        yaesuRfGain = fullState.yaesu.yaesu2RfGain,
        yaesuMicGain = fullState.yaesu.yaesu2MicGain,
        yaesuVfoSelect = fullState.yaesu.yaesu2VfoSelect,
        yaesuMemoryChannel = fullState.yaesu.yaesu2MemoryChannel,
        yaesuSplit = fullState.yaesu.yaesu2Split,
        yaesuScan = fullState.yaesu.yaesu2Scan,
        yaesuMemoryData = fullState.yaesu.yaesu2MemoryData,
        yaesuMenuData = fullState.yaesu.yaesu2MenuData,
        yaesuFeatureToggles = fullState.yaesu.yaesu2FeatureToggles,
        yaesuFeatureLevels = fullState.yaesu.yaesu2FeatureLevels,
        yaesuFeatureFreqs = fullState.yaesu.yaesu2FeatureFreqs,
    )) else fullState
    val context = LocalContext.current
    val modeNames = listOf("LSB", "USB", "DSB", "CW-L", "CW-U", "FM", "AM", "DIGU", "SPEC", "DIGL", "SAM", "DRM", "C4FM")
    val modeName = modeNames.getOrElse(state.yaesu.yaesuMode) { "?" }
    val vfoLabel = when (state.yaesu.yaesuVfoSelect) { 0 -> "VFO"; 1 -> "MEM"; 2 -> "M-Tune"; else -> "?" }
    val isMemory = state.yaesu.yaesuVfoSelect == 1

    // Parse memory data (tab-separated, header: Ch, RxFreq, TxFreq, Offset, Dir, Mode, TxMode, Name, Tone, CTCSS, ...)
    // Two separate streams. They used to share one field, told apart by a "MENU:"
    // prefix; since the server pushes both the moment a client connects they arrive
    // together and the second silently replaced the first - the memory list showed
    // for a moment and then disappeared behind the EX list.
    val memData = state.yaesu.yaesuMemoryData
    val menuData = state.yaesu.yaesuMenuData
    data class YaesuMem(
        val ch: String, val name: String, val rxFreq: String, val mode: String,
        val dir: String, val tone: String,
        /// Everything beyond frequency/mode/name that the source actually
        /// reported, pre-formatted as one line. Empty columns are left out:
        /// the radio reports only part of these over CAT, and "not reported"
        /// must not read as "Off".
        val details: String,
    )
    val memChannels = remember(memData) {
        if (memData.isNotEmpty()) {
            val rows = memData.lines()
            // Column positions come from the header line, so the server can add
            // or reorder columns without silently shifting what is shown here.
            val colIndex = rows.firstOrNull()
                ?.split("	")
                ?.withIndex()
                ?.associate { (i, n) -> n.trim().lowercase() to i }
                ?: emptyMap()
            rows.drop(1).mapNotNull { line -> // drop header
                val p = line.split("	")
                if (p.size >= 8) {
                    fun col(header: String) =
                        colIndex[header.lowercase()]?.let { p.getOrElse(it) { "" }.trim() } ?: ""
                    val ch = col("Channel Number")
                    val rxFreq = col("Receive Frequency")
                    val mode = col("Operating Mode")
                    val name = col("Name")
                    val dir = col("Offset Direction")
                    val tone = col("Tone Mode")
                    // Repeater shift and CTCSS/DCS only apply in the FM-ish
                    // modes; elsewhere the stored tone mode does nothing.
                    val usesTone = mode in setOf("FM", "FM-N", "DATA-FM", "C4FM")
                    val details = buildList {
                        if (usesTone && tone.isNotEmpty() && tone != "None") {
                            val toneValue = when {
                                tone.startsWith("Tone") || tone == "T SQL" -> col("CTCSS")
                                tone.startsWith("DCS") || tone == "D Code" -> col("DCS")
                                else -> ""
                            }
                            add(if (toneValue.isNotEmpty()) "$tone $toneValue" else tone)
                        }
                        if (usesTone && dir.isNotEmpty() && dir != "Simplex") {
                            add("Shift $dir ${col("Offset Frequency")}".trim())
                        }
                        for ((label, header) in EXTRA_MEM_COLUMNS) {
                            val v = col(header)
                            if (v.isNotEmpty()) add("$label $v")
                        }
                    }.joinToString("  ·  ")
                    if (ch.isNotEmpty() && rxFreq.isNotEmpty()) {
                        YaesuMem(ch, name, rxFreq, mode, dir, tone, details)
                    } else null
                } else null
            }
        } else emptyList()
    }
    val menuItems = remember(menuData) {
        if (menuData.isNotEmpty()) {
            menuData.removePrefix("MENU:").lines().filter { it.isNotBlank() }
        } else emptyList()
    }

    Column {
        // Header: enable + power status
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val modelName = if (state.yaesu.yaesuModel == 1) "FTX-1" else "FT-991A"
            Text("Yaesu $modelName", fontWeight = FontWeight.Bold, fontSize = 16.sp)
            Spacer(Modifier.weight(1f))
            val powerColor = if (state.yaesu.yaesuPowerOn) Color(0xFF00C800) else Color(0xFF808080)
            // 991A: clickable on/standby (PS0 = standby, USB/CAT stays up -> remote on again).
            // FTX-1: label only, because that one really switches off (USB gone, no remote
            // power-on).
            if (state.yaesu.yaesuModel == 0) {
                Text(
                    if (state.yaesu.yaesuPowerOn) "ON" else "STBY",
                    color = powerColor,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.clickable { onPowerOnOff(!state.yaesu.yaesuPowerOn) },
                )
            } else {
                Text(
                    if (state.yaesu.yaesuPowerOn) "ON" else "OFF",
                    color = powerColor,
                    fontWeight = FontWeight.Bold,
                )
            }
            Spacer(Modifier.width(8.dp))
            val txColor = if (state.yaesu.yaesuTxActive) Color(0xFFFF4040) else Color(0xFF00C800)
            Text(if (state.yaesu.yaesuTxActive) "TX" else "RX", color = txColor, fontWeight = FontWeight.Bold)
            // The same red as the desktop TL_SWR_ALERT_TEXT and an SWR reading >3.0.
            val swrRed = Color(0xFFFF5050)
            if (state.yaesu.yaesuHiSwr) {
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.dev_high_swr), color = swrRed, fontWeight = FontWeight.Bold)
            }
            // The alarm sounds for both radios, but this tab shows one. Name the other radio
            // explicitly, or you hear a beep with no visible cause.
            val otherHiSwr = if (fullState.selectedRadio == 1) fullState.yaesu.yaesuHiSwr else fullState.yaesu.yaesu2HiSwr
            if (otherHiSwr) {
                val otherModel = if (fullState.selectedRadio == 1) fullState.yaesu.yaesuModel else fullState.yaesu.yaesu2Model
                val otherName = if (otherModel == 1) "FTX-1" else "FT-991A"
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.dev_high_swr_other, otherName), color = swrRed, fontWeight = FontWeight.Bold)
            }
        }

        HorizontalDivider(modifier = Modifier.padding(vertical = 6.dp))

        // Radio selector: only shown when BOTH radios are connected (configured +
        // active on the server). Android works one at a time.
        if (fullState.yaesu.yaesuConnected && fullState.yaesu.yaesu2Connected) {
            val r1 = if (fullState.yaesu.yaesuModel == 1) "FTX-1" else "FT-991A"
            val r2 = if (fullState.yaesu.yaesu2Model == 1) "FTX-1" else "FT-991A"
            val sel = fullState.selectedRadio
            // Locked while *we* transmit, not while the radio does. Those are
            // not the same thing with more than one client: somebody else's
            // transmission is no reason this operator cannot switch radios
            // while listening, and until now it was - the flag says "this radio
            // is transmitting" and every client read it as "you may not touch
            // anything".
            val switchLocked = fullState.transmitting
            // The active radio stays blue while locked: the line below says why
            // nothing can be pressed, and a grey button read as "radio gone".
            val activeColor = ButtonDefaults.buttonColors(
                containerColor = Color(0xFF005AC8),
                disabledContainerColor = Color(0xFF005AC8),
                disabledContentColor = Color.White,
            )
            Column(modifier = Modifier.padding(bottom = 6.dp)) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(stringResource(R.string.dev_radio_label))
                    Button(
                        onClick = { onSelectRadio(0) },
                        enabled = !switchLocked,
                        colors = if (sel == 0) activeColor else ButtonDefaults.outlinedButtonColors(),
                    ) { Text("1: $r1") }
                    Button(
                        onClick = { onSelectRadio(1) },
                        enabled = !switchLocked,
                        colors = if (sel == 1) activeColor else ButtonDefaults.outlinedButtonColors(),
                    ) { Text("2: $r2") }
                }
                // Always laid out, only visible while locked: a line that comes and
                // goes moved everything below it at every PTT press.
                Text(
                    stringResource(R.string.dev_radio_locked),
                    fontSize = 11.sp,
                    color = if (switchLocked) Color.Gray else Color.Transparent,
                )
            }
        }

        // Enable toggle (Yaesu audio). With Thetis this is "Yaesu active" (it switches
        // Thetis audio off); with no Thetis configured it is purely the audio on/off
        // button.
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (fullState.thetisConfigured) stringResource(R.string.dev_yaesu_active_label) else stringResource(R.string.dev_audio_label))
            Spacer(Modifier.width(8.dp))
            Switch(
                checked = yaesuActive,
                onCheckedChange = { onEnable(it) },
            )
            if (yaesuActive) {
                Spacer(Modifier.width(8.dp))
                Text(if (fullState.thetisConfigured) stringResource(R.string.dev_radio_software_off, fullState.radioSoftwareName) else stringResource(R.string.dev_audio_on),
                    fontSize = 12.sp, color = Color.Gray)
            }
        }

        Spacer(Modifier.height(6.dp))

        // Frequency display: click VFO A to enter frequency (VFO mode only)
        var showFreqDialog by remember { mutableStateOf(false) }

        if (showFreqDialog) {
            var freqInput by remember {
                mutableStateOf(
                    if (state.yaesu.yaesuFreqA > 0) "%.5f".format(state.yaesu.yaesuFreqA / 1_000_000.0) else ""
                )
            }
            AlertDialog(
                onDismissRequest = { showFreqDialog = false },
                title = { Text(stringResource(R.string.dev_freq_title)) },
                text = {
                    OutlinedTextField(
                        value = freqInput,
                        onValueChange = { freqInput = it },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal),
                        modifier = Modifier.fillMaxWidth(),
                    )
                },
                confirmButton = {
                    TextButton(onClick = {
                        val mhz = freqInput.replace(",", ".").toDoubleOrNull()
                        if (mhz != null && mhz > 0) {
                            onFreqChange((mhz * 1_000_000).toLong())
                        }
                        showFreqDialog = false
                    }) { Text(stringResource(R.string.common_ok)) }
                },
                dismissButton = {
                    TextButton(onClick = { showFreqDialog = false }) { Text(stringResource(R.string.common_cancel)) }
                },
            )
        }

        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column {
                Text("VFO A", fontSize = 11.sp, color = Color.Gray)
                // VFO mode: the big tappable digit tuner below is the frequency (no second
                // display). Memory mode: frequency plus channel name here (there is no digit
                // tuner in memory mode).
                if (isMemory) {
                    Text(formatFreqMhz(state.yaesu.yaesuFreqA), fontSize = 20.sp, fontWeight = FontWeight.Bold)
                    if (memChannels.isNotEmpty()) {
                        val mem = memChannels.firstOrNull { it.ch == "${state.yaesu.yaesuMemoryChannel}" }
                        if (mem != null && mem.name.isNotEmpty()) {
                            Text(mem.name, fontSize = 26.sp, color = Color(0xFF4488FF), fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }
            Column {
                Text("VFO B", fontSize = 11.sp, color = Color.Gray)
                Text(formatFreqMhz(state.yaesu.yaesuFreqB), fontSize = 14.sp)
            }
            Spacer(Modifier.weight(1f))
            Column(horizontalAlignment = Alignment.End) {
                Text(modeName, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(vfoLabel, fontSize = 13.sp, color = Color.Gray)
                    if (state.yaesu.yaesuMemoryChannel > 0 && state.yaesu.yaesuVfoSelect == 1) {
                        Text("CH ${state.yaesu.yaesuMemoryChannel}", fontSize = 13.sp, color = Color(0xFF4488FF))
                    }
                }
            }
        }

        // Touch tuning: tap above or below a digit for up or down; long press to type a
        // frequency. Plus step buttons (- / + with a step size). VFO mode only. This is
        // the only frequency display in VFO mode - the duplicate at the top is gone.
        if (!isMemory && state.yaesu.yaesuFreqA > 0) {
            Spacer(Modifier.height(4.dp))
            YaesuDigitTuner(
                state.yaesu.yaesuFreqA,
                onLongPress = { showFreqDialog = true },
            ) { delta ->
                onFreqChange((state.yaesu.yaesuFreqA + delta).coerceAtLeast(0))
            }
            Text(stringResource(R.string.dev_digit_tuner_hint), fontSize = 10.sp, color = Color.Gray)
            YaesuFreqStepper { delta ->
                onFreqChange((state.yaesu.yaesuFreqA + delta).coerceAtLeast(0))
            }
        }

        // Yaesu S-meter (same layout as Thetis). The raw CAT value converted
        // to dBm by the desktop's rule, through the bridge, capped at S9+60
        // (build 219).
        val yaesuDbm = yaesuSMeterDbm(state.yaesu.yaesuSmeter.coerceAtLeast(0).toUInt())
        com.sdrremote.ui.components.SmeterBar(
            value = yaesuDbm,
            transmitting = state.yaesu.yaesuTxActive,
            otherTx = false,
            session = state.sessionGeneration,
        )

        Spacer(Modifier.height(8.dp))

        // Active state
        val activeMode = state.yaesu.yaesuMode
        val activeColor = Color(0xFF1565C0) // blue for active buttons
        val inactiveColor = Color(0xFF555555) // grey for inactive buttons

        // Row 1: A, B, A⇔B, V/M
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val grey = ButtonDefaults.buttonColors(containerColor = inactiveColor)
            Button(onClick = { onSelectVfo(0) }, modifier = Modifier.weight(1f),
                colors = grey, contentPadding = PaddingValues(4.dp)) { Text("A", fontSize = 12.sp) }
            Button(onClick = { onSelectVfo(1) }, modifier = Modifier.weight(1f),
                colors = grey, contentPadding = PaddingValues(4.dp)) { Text("B", fontSize = 12.sp) }
            Button(onClick = { onSelectVfo(2) }, modifier = Modifier.weight(1f),
                colors = grey, contentPadding = PaddingValues(4.dp)) { Text("A⇔B", fontSize = 12.sp) }
            Button(onClick = { onSelectVfo(3) }, modifier = Modifier.weight(1f),
                colors = if (isMemory) ButtonDefaults.buttonColors(containerColor = activeColor)
                    else ButtonDefaults.buttonColors(containerColor = inactiveColor),
                contentPadding = PaddingValues(4.dp)) { Text("V/M", fontSize = 12.sp) }
        }

        Spacer(Modifier.height(4.dp))

        // Row 2: Mode buttons (blue = active)
        Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            val modes = listOf("LSB" to 0, "USB" to 1, "CW-L" to 3, "CW-U" to 4, "FM" to 5, "AM" to 6, "DIG" to 7)
            modes.forEach { (label, code) ->
                Button(onClick = { onMode(code) }, modifier = Modifier.weight(1f),
                    colors = if (activeMode == code) ButtonDefaults.buttonColors(containerColor = activeColor)
                        else ButtonDefaults.buttonColors(containerColor = inactiveColor),
                    contentPadding = PaddingValues(2.dp)) { Text(label, fontSize = 10.sp) }
            }
        }

        Spacer(Modifier.height(4.dp))

        // Row 3: Band + Mem navigation + Scan toggle
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val grey2 = ButtonDefaults.buttonColors(containerColor = inactiveColor)
            Button(onClick = { onButton(5) }, modifier = Modifier.weight(1f),
                colors = grey2, contentPadding = PaddingValues(4.dp)) { Text("Band▲", fontSize = 11.sp) }
            Button(onClick = { onButton(6) }, modifier = Modifier.weight(1f),
                colors = grey2, contentPadding = PaddingValues(4.dp)) { Text("Band▼", fontSize = 11.sp) }
            Button(onClick = { onButton(9) }, modifier = Modifier.weight(1f),
                colors = grey2, contentPadding = PaddingValues(4.dp)) { Text("Mem▲", fontSize = 11.sp) }
            Button(onClick = { onButton(10) }, modifier = Modifier.weight(1f),
                colors = grey2, contentPadding = PaddingValues(4.dp)) { Text("Mem▼", fontSize = 11.sp) }
            Button(onClick = {
                onButton(if (!state.yaesu.yaesuScan) 1 else 2)
            }, modifier = Modifier.weight(1f),
                colors = if (state.yaesu.yaesuScan) ButtonDefaults.buttonColors(containerColor = activeColor)
                    else ButtonDefaults.buttonColors(containerColor = inactiveColor),
                contentPadding = PaddingValues(4.dp)) { Text(stringResource(R.string.dev_scan), fontSize = 11.sp) }
        }

        Spacer(Modifier.height(4.dp))

        // Internal ATU: momentary Tune (band-gated HF + 6 m, < 54 MHz) plus an ATU on/off
        // toggle. tuner_state comes from the radio (the AC; poll): 0 = off, 1 = on,
        // 2 = tuning. Values 3 = start tune, 15 = ATU on, 4 = ATU off; the server
        // translates per model (991A / FTX-1).
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            // ATU: HF + 6 m (<54 MHz) and not in FM (mode 5).
            val atuAvail = state.yaesu.yaesuFreqA in 1L until 54_000_000L && state.yaesu.yaesuMode != 5
            val canTune = state.yaesu.yaesuConnected && atuAvail
            val tuning = state.yaesu.yaesuTunerState == 2
            val atuOn = state.yaesu.yaesuTunerState == 1
            Button(
                onClick = { onButton(3) },
                enabled = canTune,
                modifier = Modifier.weight(1f),
                colors = if (tuning) ButtonDefaults.buttonColors(containerColor = Color(0xFFB40000))
                    else ButtonDefaults.buttonColors(containerColor = inactiveColor),
                contentPadding = PaddingValues(4.dp),
            ) { Text(if (tuning) "Tuning…" else "Tune", fontSize = 11.sp) }
            Button(
                onClick = { onButton(if (atuOn) 4 else 15) },
                enabled = atuAvail,
                modifier = Modifier.weight(1f),
                colors = if (atuOn) ButtonDefaults.buttonColors(containerColor = activeColor)
                    else ButtonDefaults.buttonColors(containerColor = inactiveColor),
                contentPadding = PaddingValues(4.dp),
            ) { Text("ATU", fontSize = 11.sp) }
            Spacer(Modifier.weight(3f)) // line up with the 5-column band row
        }

        Spacer(Modifier.height(8.dp))

        // Sliders - sync from server state, local override on drag
        // ControlId hex: Squelch=0x29, RfGain=0x2A, MicGain=0x2B, RfPower=0x2C
        // NB: the listening volume lives in the sticky "Volume:" slider next to the PTT
        // (always visible, master for Thetis AND the selected Yaesu). The former "Vol:"
        // slider here was a duplicate (same yaesuVolumeSel) and has been removed.
        // Sync sliders from server state
        // Back to what the radio reports after the release (`FollowingValue`):
        // a value the radio refused left the server's value as it was.
        val squelch = com.sdrremote.ui.components.rememberFollowingValue(state.yaesu.yaesuSquelch.toFloat())
        val rfGain = com.sdrremote.ui.components.rememberFollowingValue(state.yaesu.yaesuRfGain.toFloat())
        val rfPower = com.sdrremote.ui.components.rememberFollowingValue(state.yaesu.yaesuTxPower.takeIf { it > 0 }?.toFloat())

        // Squelch
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("SQL:", fontSize = 12.sp, modifier = Modifier.width(40.dp))
            Slider(value = squelch.value, onValueChange = { squelch.drag(it); onControl(0x29, it.toInt()) },
                onValueChangeFinished = { squelch.release() },
                valueRange = 0f..100f, modifier = Modifier.weight(1f))
            Text("${squelch.value.toInt()}", fontSize = 11.sp, modifier = Modifier.width(36.dp))
        }
        // RF Gain
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("RF:", fontSize = 12.sp, modifier = Modifier.width(40.dp))
            Slider(value = rfGain.value, onValueChange = { rfGain.drag(it); onControl(0x2A, it.toInt()) },
                onValueChangeFinished = { rfGain.release() },
                valueRange = 0f..255f, modifier = Modifier.weight(1f))
            Text("${rfGain.value.toInt()}", fontSize = 11.sp, modifier = Modifier.width(36.dp))
        }
        // Mic gain (in this client, at the front of the TX chain), per radio.
        val micEqPrefs = remember { context.getSharedPreferences(YaesuTxPrefs.STORE, android.content.Context.MODE_PRIVATE) }
        // In dB like the desktop, at the front of the chain; the range and the
        // conversion come from the Rust core. Stored as before (a quarter of the factor).
        val micOffDb = uniffi.sdr_remote.txGainOffDb()
        val micMaxDb = uniffi.sdr_remote.txGainDbMax()
        val micRadio = fullState.selectedRadio
        var localMicDb by remember(micRadio) {
            mutableFloatStateOf(kotlin.math.round(uniffi.sdr_remote.yaesuMicGainDb(YaesuTxPrefs.micGain(micEqPrefs, micRadio))))
        }
        // No push on radio switch here: this tab is not always composed, so the
        // engine would keep the previous radio's gain. SdrViewModel.syncTxChainForRadio
        // does it from the state stream; the slider below still pushes on change.
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Mic:", fontSize = 12.sp, modifier = Modifier.width(40.dp))
            Slider(value = localMicDb, onValueChange = {
                localMicDb = kotlin.math.round(it)
                val engineGain = uniffi.sdr_remote.yaesuMicGainFromDb(localMicDb)
                onTxGain(engineGain)
                YaesuTxPrefs.setMicGain(micEqPrefs, micRadio, engineGain)
            }, valueRange = micOffDb..micMaxDb, modifier = Modifier.weight(1f))
            Text(
                com.sdrremote.ui.components.gainDbText(localMicDb),
                fontSize = 11.sp, modifier = Modifier.width(44.dp),
            )
        }
        // Client-side TX compressor (for Yaesu USB audio; radio shaping is bypassed on
        // USB). Deliberately HERE, inline next to Mic gain: in the EQ block (further down)
        // this slider got no touch events at all (measured: comp onChange 0x, while the
        // mic and DSP sliders do work). Same context as the working Mic slider -> it drags.
        // State lives in YaesuTab scope. Per radio (like the EQ): on a radio change it
        // loads that radio's compressor and sends it to the engine (onCompressor routes to
        // the selected radio). Migration falls back to the old shared key.
        val compRadio = state.selectedRadio
        var compLevel by remember(compRadio) {
            mutableFloatStateOf(YaesuTxPrefs.compressor(micEqPrefs, compRadio))
        }
        // Radio-switch push lives in SdrViewModel.syncTxChainForRadio - see above.
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Comp:", fontSize = 12.sp, modifier = Modifier.width(40.dp))
            Slider(value = compLevel, onValueChange = {
                compLevel = it
                onCompressor(it.toInt())
                YaesuTxPrefs.setCompressor(micEqPrefs, compRadio, it)
            }, valueRange = 0f..100f, modifier = Modifier.weight(1f))
            Text("${compLevel.toInt()}", fontSize = 11.sp, modifier = Modifier.width(36.dp))
        }
        // RF Power - slider range 5..max for the current band (from the EX max-power
        // menus); 0 or unknown -> 100. Clamps like the desktop so you cannot exceed the
        // band limit.
        val pwrMax = if (state.yaesu.yaesuTxPowerMax.toInt() >= 5) state.yaesu.yaesuTxPowerMax.toFloat() else 100f
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("PWR:", fontSize = 12.sp, modifier = Modifier.width(40.dp))
            Slider(value = rfPower.value.coerceIn(5f, pwrMax), onValueChange = { rfPower.drag(it); onControl(0x2C, it.toInt()) },
                onValueChangeFinished = { rfPower.release() },
                valueRange = 5f..pwrMax, modifier = Modifier.weight(1f))
            Text("${rfPower.value.coerceIn(5f, pwrMax).toInt()}W", fontSize = 11.sp, modifier = Modifier.width(36.dp))
        }

        // DSP/function controls - collapsible, shared for the selected radio.
        Spacer(Modifier.height(8.dp))
        YaesuDspSection(state, onDspControl)

        // 5-band EQ (persistent via SharedPreferences)
        Spacer(Modifier.height(8.dp))
        val context = LocalContext.current
        val eqPrefs = remember { context.getSharedPreferences(YaesuTxPrefs.STORE, android.content.Context.MODE_PRIVATE) }
        // Independent EQ per radio: keys carry the slot index (0/1), with a fallback
        // to the old shared key while there is no radio-specific value yet, so an
        // existing curve is kept and can diverge per radio afterwards.
        //
        // Those keys and their fallbacks live in YaesuTxPrefs now. They were
        // written out here, and a second reader in the ViewModel copied the key
        // but not the fallback - which sent five zeros to the engine while these
        // sliders showed the operator his real curve.
        val eqRadio = state.selectedRadio
        var eqEnabled by remember(eqRadio) {
            mutableStateOf(YaesuTxPrefs.eqEnabled(eqPrefs, eqRadio))
        }
        val bandLabels = listOf("100", "300", "1k", "2.5k", "4k")
        val eqGains = remember(eqRadio) {
            Array(5) { i -> mutableFloatStateOf(YaesuTxPrefs.band(eqPrefs, eqRadio, i)) }
        }
        // Client-side TX chain AGC toggle, per radio (like EQ + compressor).
        var txAgc by remember(eqRadio) {
            mutableStateOf(YaesuTxPrefs.txAgc(eqPrefs, eqRadio))
        }

        // Re-apply the EQ to the (newly) selected radio: on first composition and on a
        // radio change. onEqBand / onEqEnabled route to the selected radio (the ViewModel
        // *Sel functions), so the EQ also lands on radio 2 (FTX-1) and not only radio 1.
        //
        // DELIBERATE duplication with loadAssignedYaesuEqPreset, which covers the
        // same trigger from the state stream. It is kept because the two do not
        // cover the same CASE: the loader returns early unless a Yaesu is the
        // operating radio, and this one also runs while the operator is on Thetis
        // with the screen open. Removing it would silently change that case.
        // Written down rather than left to be rediscovered; if a
        // Kotlin test harness ever exists, this is one to pin.
        LaunchedEffect(state.selectedRadio) {
            onEqEnabled(eqEnabled)
            for (i in 0..4) onEqBand(i, eqGains[i].floatValue)
        }
        // The AGC is NOT re-sent from here. It used to be, on first composition and
        // on a radio change - which meant the engine only ever learned about this
        // switch while this screen happened to be open. SdrViewModel.syncTxChainForRadio
        // pushes it from the state stream now, beside the mic gain and the
        // compressor it belongs with, on exactly the same triggers. Two pushers on
        // one trigger is the drift this project keeps paying for, so this one is
        // gone rather than kept "just in case". The checkbox below still sends on
        // change, which is a different event.

        // The vertical EQ gain sliders fold away behind an arrow: while scrolling through
        // the screen they were otherwise nudged by accident. Collapsed by default, so
        // scrolling never touches them; tap "EQ" to show them. Per radio (not a shared
        // setting): its own folded state for radio 0 and 1.
        var eqExp0 by rememberSaveable { mutableStateOf(false) }
        var eqExp1 by rememberSaveable { mutableStateOf(false) }
        val eqSlidersExpanded = if (state.selectedRadio == 1) eqExp1 else eqExp0
        // Client-side TX chain: an AGC toggle per radio (radio processing does not work on USB).
        // EQ -> compressor -> AGC -> gain. The compressor slider sits with Mic gain (above).
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(checked = txAgc, onCheckedChange = {
                txAgc = it; onTxAgc(it); YaesuTxPrefs.setTxAgc(eqPrefs, eqRadio, it)
            })
            Text("AGC", fontSize = 13.sp, fontWeight = FontWeight.Bold)
        }

        // EQ Presets
        var presetNames by remember { mutableStateOf(YaesuTxPrefs.presetNames(eqPrefs)) }
        var selectedPreset by remember(eqRadio) { mutableStateOf("") }
        var presetMenuExpanded by remember { mutableStateOf(false) }
        var showSaveDialog by remember { mutableStateOf(false) }
        // The preset assignment (BT/Mic automatic choice) is remembered per radio: on a
        // radio change it is reloaded from the slot-specific key. That is the whole point
        // - each radio its own chosen EQ preset.
        var btPreset by remember(eqRadio) { mutableStateOf(YaesuTxPrefs.assignedPreset(eqPrefs, eqRadio, headset = true)) }
        var micPreset by remember(eqRadio) { mutableStateOf(YaesuTxPrefs.assignedPreset(eqPrefs, eqRadio, headset = false)) }

        // A preset loaded by the ViewModel (a headset change, a radio change, the
        // start, a choice in the list below): the sliders take what is now stored
        // for the radio on screen. The load is the signal and the stored settings
        // the source: this tab is composed again on every tab switch and the effect
        // runs then too, with the last load still there, so copying the load's own
        // values put back any slider move made since.
        LaunchedEffect(yaesuTxLoad, eqRadio) {
            val load = yaesuTxLoad ?: return@LaunchedEffect
            if (load.radio != eqRadio) return@LaunchedEffect
            eqEnabled = YaesuTxPrefs.eqEnabled(eqPrefs, eqRadio)
            for (i in 0..4) eqGains[i].floatValue = YaesuTxPrefs.band(eqPrefs, eqRadio, i)
            localMicDb = kotlin.math.round(uniffi.sdr_remote.yaesuMicGainDb(YaesuTxPrefs.micGain(eqPrefs, eqRadio)))
            compLevel = YaesuTxPrefs.compressor(eqPrefs, eqRadio)
            txAgc = YaesuTxPrefs.txAgc(eqPrefs, eqRadio)
            if (load.preset.isNotBlank()) selectedPreset = load.preset
            // What the sliders now hold, so a field log can lay it beside
            // "Yaesu EQ loaded" above it.
            val micText = com.sdrremote.ui.components.gainDbLabel(localMicDb) ?: "off"
            val bandsText = (0..4).joinToString(" ") { String.format(java.util.Locale.ROOT, "%.1f", eqGains[it].floatValue) }
            android.util.Log.i("YaesuTab", "Yaesu screen took the load (radio=${load.radio}, preset=${load.preset}, " +
                "seq=${load.seq}, on=$eqEnabled, mic gain $micText, comp ${compLevel.toInt()}, AGC $txAgc, bands $bandsText)")
        }

        // The EQ as one fold between two lines: its on/off before the arrow, so
        // the state is seen and changed without opening it; inside the presets,
        // their automatic choice and the sliders.
        Fold(
            expanded = eqSlidersExpanded,
            onToggle = { if (state.selectedRadio == 1) eqExp1 = !eqExp1 else eqExp0 = !eqExp0 },
            title = "EQ",
            leading = {
                Checkbox(checked = eqEnabled, onCheckedChange = {
                    eqEnabled = it; onEqEnabled(it)
                    YaesuTxPrefs.setEqEnabled(eqPrefs, eqRadio, it)
                })
            },
        ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Box(modifier = Modifier.weight(1f)) {
                OutlinedButton(
                    onClick = { presetMenuExpanded = true },
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                ) {
                    Text(
                        if (selectedPreset.isEmpty()) stringResource(R.string.dev_presets) else selectedPreset,
                        fontSize = 11.sp,
                        maxLines = 1,
                    )
                }
                DropdownMenu(
                    expanded = presetMenuExpanded,
                    onDismissRequest = { presetMenuExpanded = false },
                ) {
                    presetNames.forEach { name ->
                        val tag = buildString {
                            if (name == btPreset) append(" [BT]")
                            if (name == micPreset) append(" [Mic]")
                        }
                        DropdownMenuItem(
                            text = {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Text(name, fontSize = 12.sp)
                                    if (tag.isNotEmpty()) {
                                        Text(tag, fontSize = 10.sp, color = Color(0xFF1565C0))
                                    }
                                }
                            },
                            onClick = {
                                presetMenuExpanded = false
                                onChoosePreset(name)
                            },
                        )
                    }
                }
            }
            Button(
                onClick = { showSaveDialog = true },
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
            ) { Text(stringResource(R.string.common_save), fontSize = 11.sp) }
            Button(
                onClick = {
                    if (selectedPreset.isNotEmpty()) {
                        presetNames = YaesuTxPrefs.deletePreset(eqPrefs, selectedPreset)
                        // Clear auto-assign if deleted preset was assigned
                        if (selectedPreset == btPreset) {
                            btPreset = ""; YaesuTxPrefs.setAssignedPreset(eqPrefs, eqRadio, headset = true, name = "")
                        }
                        if (selectedPreset == micPreset) {
                            micPreset = ""; YaesuTxPrefs.setAssignedPreset(eqPrefs, eqRadio, headset = false, name = "")
                        }
                        selectedPreset = ""
                    }
                },
                enabled = selectedPreset.isNotEmpty(),
                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
            ) { Text(stringResource(R.string.dev_del), fontSize = 11.sp, color = Color.White) }
        }

        // Auto-assign row: BT / Mic buttons
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(stringResource(R.string.dev_auto_label), fontSize = 10.sp, color = Color.Gray, modifier = Modifier.width(32.dp))
            OutlinedButton(
                onClick = {
                    if (selectedPreset.isNotEmpty()) {
                        btPreset = selectedPreset
                        YaesuTxPrefs.setAssignedPreset(eqPrefs, eqRadio, headset = true, name = selectedPreset)
                    }
                },
                enabled = selectedPreset.isNotEmpty(),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                modifier = Modifier.weight(1f),
                colors = if (selectedPreset.isNotEmpty() && selectedPreset == btPreset)
                    ButtonDefaults.outlinedButtonColors(containerColor = Color(0xFF1565C0).copy(alpha = 0.15f))
                else ButtonDefaults.outlinedButtonColors(),
            ) {
                Text(
                    if (btPreset.isEmpty()) stringResource(R.string.dev_bt_headset_none) else "BT: $btPreset",
                    fontSize = 10.sp, maxLines = 1,
                )
            }
            OutlinedButton(
                onClick = {
                    if (selectedPreset.isNotEmpty()) {
                        micPreset = selectedPreset
                        YaesuTxPrefs.setAssignedPreset(eqPrefs, eqRadio, headset = false, name = selectedPreset)
                    }
                },
                enabled = selectedPreset.isNotEmpty(),
                contentPadding = PaddingValues(horizontal = 6.dp, vertical = 2.dp),
                modifier = Modifier.weight(1f),
                colors = if (selectedPreset.isNotEmpty() && selectedPreset == micPreset)
                    ButtonDefaults.outlinedButtonColors(containerColor = Color(0xFF1565C0).copy(alpha = 0.15f))
                else ButtonDefaults.outlinedButtonColors(),
            ) {
                Text(
                    if (micPreset.isEmpty()) "Mic: -" else "Mic: $micPreset",
                    fontSize = 10.sp, maxLines = 1,
                )
            }
        }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.Bottom,
            ) {
                bandLabels.forEachIndexed { i, label ->
                    Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.width(56.dp)) {
                        Text("${eqGains[i].floatValue.toInt()}", fontSize = 10.sp)
                        // Vertical slider: the EQ column has plenty of vertical room, so the
                        // gain sliders read like a real graphic-EQ (up = boost) instead of
                        // cramped horizontal ones (feedback #4).
                        VerticalSlider(
                            value = eqGains[i].floatValue,
                            onValueChange = {
                                eqGains[i].floatValue = it; onEqBand(i, it)
                                YaesuTxPrefs.setBand(eqPrefs, eqRadio, i, it)
                            },
                            valueRange = -12f..12f,
                            modifier = Modifier.width(40.dp).height(75.dp),
                        )
                        Text(label, fontSize = 10.sp)
                    }
                }
            }
        }

        if (showSaveDialog) {
            var saveName by remember { mutableStateOf(selectedPreset) }
            AlertDialog(
                onDismissRequest = { showSaveDialog = false },
                title = { Text(stringResource(R.string.dev_save_eq_preset)) },
                text = {
                    OutlinedTextField(
                        value = saveName,
                        onValueChange = { saveName = it },
                        singleLine = true,
                        label = { Text(stringResource(R.string.dev_name)) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                },
                confirmButton = {
                    TextButton(onClick = {
                        if (saveName.isNotBlank()) {
                            // The bands, the mic gain, the compressor and the AGC
                            // of this radio as they stand.
                            presetNames = YaesuTxPrefs.savePreset(eqPrefs, saveName.trim(), eqRadio)
                            selectedPreset = saveName.trim()
                        }
                        showSaveDialog = false
                    }) { Text(stringResource(R.string.common_save)) }
                },
                dismissButton = {
                    TextButton(onClick = { showSaveDialog = false }) { Text(stringResource(R.string.common_cancel)) }
                },
            )
        }


        Spacer(Modifier.height(8.dp))

        // Memory + Settings buttons with loading feedback
        var memLoading by rememberSaveable { mutableStateOf(false) }
        var settingsLoading by rememberSaveable { mutableStateOf(false) }

        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            val memColor = if (memLoading) ButtonDefaults.buttonColors(containerColor = Color(0xFF1565C0))
                else ButtonDefaults.buttonColors()
            Button(onClick = {
                memLoading = true
                onControl(0x25, 0)
            }, modifier = Modifier.weight(1f), colors = memColor,
                contentPadding = PaddingValues(4.dp)) {
                Text(if (memLoading) stringResource(R.string.dev_loading) else stringResource(R.string.dev_load_memories), fontSize = 11.sp)
            }
            val setColor = if (settingsLoading) ButtonDefaults.buttonColors(containerColor = Color(0xFF1565C0))
                else ButtonDefaults.buttonColors()
            Button(onClick = {
                settingsLoading = true
                onControl(0x2E, 0)
            }, modifier = Modifier.weight(1f), colors = setColor,
                contentPadding = PaddingValues(4.dp)) {
                Text(if (settingsLoading) stringResource(R.string.dev_loading) else stringResource(R.string.dev_load_settings), fontSize = 11.sp)
            }
        }

        // Reset loading state when data arrives
        LaunchedEffect(memData, menuData) {
            if (memData.isNotEmpty()) memLoading = false
            if (menuData.isNotEmpty()) settingsLoading = false
        }
        // Timeout fallback
        LaunchedEffect(memLoading) {
            if (memLoading) { kotlinx.coroutines.delay(10000); memLoading = false }
        }
        LaunchedEffect(settingsLoading) {
            if (settingsLoading) { kotlinx.coroutines.delay(10000); settingsLoading = false }
        }

        // Memory channel list (scrollable, folds away behind an arrow - applies to the
        // selected radio, so both the 991A and the FTX-1).
        // Folded state per radio (not a shared setting).
        var memExp0 by rememberSaveable { mutableStateOf(false) }
        var memExp1 by rememberSaveable { mutableStateOf(false) }
        val memListExpanded = if (state.selectedRadio == 1) memExp1 else memExp0
        if (memChannels.isNotEmpty()) {
            Spacer(Modifier.height(4.dp))
            Fold(
                expanded = memListExpanded,
                onToggle = { if (state.selectedRadio == 1) memExp1 = !memExp1 else memExp0 = !memExp0 },
                title = stringResource(R.string.dev_memory_channels, memChannels.size),
            ) {
            Spacer(Modifier.height(4.dp))
            Column(
                modifier = Modifier
                    .heightIn(max = 300.dp)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
            ) {
                memChannels.forEach { mem ->
                    // Tapping a row recalls that channel (ControlId::YaesuRecallMemory).
                    // The active channel gets a blue background, so the list shows where the radio is.
                    val chNum = mem.ch.toIntOrNull()
                    val isActive = chNum != null &&
                        chNum == state.yaesu.yaesuMemoryChannel && state.yaesu.yaesuVfoSelect == 1
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .then(
                                if (chNum != null) Modifier.clickable { onRecallMemory(chNum) }
                                else Modifier
                            )
                            .background(if (isActive) Color(0xFF1A3A5A) else Color.Transparent)
                            .padding(vertical = 5.dp),
                    ) {
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(mem.ch, fontSize = 12.sp, modifier = Modifier.width(22.dp), color = Color.Gray)
                            Text(mem.name, fontSize = 12.sp, modifier = Modifier.width(80.dp), fontWeight = FontWeight.Bold, maxLines = 1)
                            Text(mem.rxFreq, fontSize = 12.sp, modifier = Modifier.weight(1f), maxLines = 1)
                            Text(mem.mode, fontSize = 11.sp, color = Color.Gray, maxLines = 1)
                        }
                        // Second line with the settings the radio did report -
                        // absent when it reported none, so no empty row appears.
                        if (mem.details.isNotEmpty()) {
                            Text(
                                mem.details,
                                fontSize = 10.sp,
                                color = Color(0xFF9A9A9A),
                                modifier = Modifier.padding(start = 28.dp, top = 1.dp),
                            )
                        }
                    }
                }
            }
            }
        }

        // Menu settings list (scrollable), behind an arrow as on the desktop;
        // folded state per radio. Right under the memory channels it shares
        // their line below.
        var menuExp0 by rememberSaveable { mutableStateOf(false) }
        var menuExp1 by rememberSaveable { mutableStateOf(false) }
        val menuExpanded = if (state.selectedRadio == 1) menuExp1 else menuExp0
        if (menuItems.isNotEmpty()) {
            if (memChannels.isEmpty()) Spacer(Modifier.height(4.dp))
            Fold(
                expanded = menuExpanded,
                onToggle = { if (state.selectedRadio == 1) menuExp1 = !menuExp1 else menuExp0 = !menuExp0 },
                title = stringResource(R.string.dev_ex_menu, menuItems.size),
                lineAbove = memChannels.isEmpty(),
            ) {
            Spacer(Modifier.height(4.dp))
            Column(
                modifier = Modifier
                    .heightIn(max = 300.dp)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
            ) {
                menuItems.forEach { item ->
                    val parts = item.split(":", limit = 2)
                    val key = parts.getOrElse(0) { "" }.trim()
                    val value = parts.getOrElse(1) { "" }.trim()
                    // The 991A numbers its EX menu 1..153; the FTX-1 uses a six-digit
                    // group/sub/item address. Both arrive as digits, so the length
                    // decides which table to look in - reading a six-digit address as
                    // a 991A number gave a lookup that always missed, which is why the
                    // FTX-1 showed a bare number with no name.
                    val num = key.toIntOrNull() ?: 0
                    val name = if (key.length == 6) {
                        FTX1_MENU_NAMES[key] ?: stringResource(R.string.dev_menu_num, num)
                    } else {
                        YAESU_MENU_NAMES[num] ?: stringResource(R.string.dev_menu_num, num)
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 1.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text("$num", fontSize = 11.sp, modifier = Modifier.width(28.dp), color = Color.Gray)
                        Text(name, fontSize = 11.sp, modifier = Modifier.weight(1f))
                        Text(value, fontSize = 11.sp, fontWeight = FontWeight.Bold)
                    }
                }
            }
            }
        }
    }
}

/// Memory-list columns beyond frequency/mode/name, as (label, header name) in
/// the tab-separated memory blob the server sends, looked up BY NAME.
/// Ham abbreviations for the label, untranslated like the rest of the radio
/// jargon; the second entry must match the server's column header exactly.
///
/// Never by position: the blob has three readers (server writes, desktop
/// parses, this parses), and a column added in the middle used to shift every
/// label here onto the wrong value, silently.
private val EXTRA_MEM_COLUMNS = listOf(
    "Narrow" to "Narrow", "Skip" to "Skip", "ATT" to "Attenuator", "Tuner" to "Tuner",
    "AGC" to "AGC", "NB" to "Noise Blanker", "IPO" to "IPO", "DNR" to "DNR", "Step" to "Step",
)

private val YAESU_MENU_NAMES = mapOf(
    1 to "AGC FAST DELAY", 2 to "AGC MID DELAY", 3 to "AGC SLOW DELAY", 4 to "HOME FUNCTION",
    5 to "MY CALL INDICATION", 6 to "DISPLAY COLOR", 7 to "DIMMER LED", 8 to "DIMMER TFT",
    9 to "BAR MTR PEAK HOLD", 10 to "DVS RX OUT LVL", 11 to "DVS TX OUT LVL", 12 to "KEYER TYPE",
    13 to "KEYER DOT/DASH", 14 to "CW WEIGHT", 15 to "BEACON INTERVAL", 16 to "NUMBER STYLE",
    17 to "CONTEST NUMBER", 23 to "NB WIDTH", 24 to "NB REJECTION", 25 to "NB LEVEL",
    26 to "BEEP LEVEL", 31 to "CAT RATE", 35 to "QUICK SPLIT FREQ", 36 to "TX TOT",
    39 to "REF FREQ ADJ", 40 to "CLAR MODE", 41 to "AM LCUT FREQ", 43 to "AM HCUT FREQ",
    45 to "AM MIC SELECT", 50 to "CW LCUT FREQ", 52 to "CW HCUT FREQ", 55 to "CW AUTO MODE",
    56 to "CW BK-IN TYPE", 57 to "CW BK-IN DELAY", 62 to "DATA MODE", 66 to "DATA LCUT FREQ",
    68 to "DATA HCUT FREQ", 70 to "DATA IN SELECT", 74 to "FM MIC SELECT", 79 to "FM PKT MODE",
    86 to "DCS POLARITY", 92 to "RTTY LCUT FREQ", 94 to "RTTY HCUT FREQ", 102 to "SSB LCUT FREQ",
    104 to "SSB HCUT FREQ", 106 to "SSB MIC SELECT", 108 to "SSB PTT SELECT", 110 to "SSB TX BPF",
    111 to "APF WIDTH", 112 to "CONTOUR LEVEL", 113 to "CONTOUR WIDTH", 114 to "IF NOTCH WIDTH",
    115 to "SCP DISPLAY MODE", 116 to "SCP SPAN FREQ", 117 to "SPECTRUM COLOR", 118 to "WATERFALL COLOR",
    137 to "HF TX MAX PWR", 138 to "50M TX MAX PWR", 139 to "144M TX MAX PWR", 140 to "430M TX MAX PWR",
    141 to "TUNER SELECT", 142 to "VOX SELECT", 143 to "VOX GAIN", 144 to "VOX DELAY",
)

// ========== Yaesu DSP / function controls ==========
// Typed YaesuControl channel: onDspControl(control index, value). Feature state
// comes from state.yaesuFeature* (already remapped to the selected radio).
// Per-model differences (NB/DNR 991A toggle+slider vs FTX-1 slider, AMC FTX-1
// only, APF CW only) live server-side and here in the UI. Sliders send on release
// (onValueChangeFinished) -> no CAT burst.
private val DSP_BLUE = Color(0xFF005AC8)

@Composable
private fun YaesuDspSection(state: SdrUiState, onDspControl: (Int, Int) -> Unit) {
    // Folded state per radio (not a shared setting); rememberSaveable like the EQ and memory list.
    var dspExp0 by rememberSaveable { mutableStateOf(false) }
    var dspExp1 by rememberSaveable { mutableStateOf(false) }
    val expanded = if (state.selectedRadio == 1) dspExp1 else dspExp0
    val toggles = state.yaesu.yaesuFeatureToggles
    val levels = state.yaesu.yaesuFeatureLevels
    val freqs = state.yaesu.yaesuFeatureFreqs
    fun bit(n: Int) = (toggles and (1u shl n)) != 0u
    fun lvl(n: Int) = levels.getOrElse(n) { 0 }
    fun frq(n: Int) = freqs.getOrElse(n) { 0 }
    val isFtx1 = state.yaesu.yaesuModel == 1
    val isCw = state.yaesu.yaesuMode == 3 || state.yaesu.yaesuMode == 4
    // Band/mode availability (FT-991A/FTX-1): IPO/ATT only on HF+6m (<54 MHz);
    // NB/DNF/Notch/Contour not in FM (mode 5); NAR/AGC/DNR work according to the 991A OM
    // in FM too. BK-IN is CW-only. Out of range -> greyed out.
    val isFm = state.yaesu.yaesuMode == 5 || state.yaesu.yaesuMode == 12  // 12 = C4FM (FM family)
    val hf6m = state.yaesu.yaesuFreqA in 1L until 54_000_000L

    Column {
        Fold(
            expanded = expanded,
            onToggle = { if (state.selectedRadio == 1) dspExp1 = !dspExp1 else dspExp0 = !dspExp0 },
            title = stringResource(R.string.dev_dsp_functions),
            fontSize = 14.sp,
        ) {
            // Toggles: ATT / BK-IN / NAR / DNF
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                DspToggleBtn("ATT", bit(0), hf6m) { onDspControl(0, if (bit(0)) 0 else 1) }
                DspToggleBtn("BK-IN", bit(1), isCw) { onDspControl(1, if (bit(1)) 0 else 1) }
                DspToggleBtn("NAR", bit(2)) { onDspControl(2, if (bit(2)) 0 else 1) }
                DspToggleBtn("DNF", bit(3), !isFm) { onDspControl(3, if (bit(3)) 0 else 1) }
            }
            // AGC + IPO cycle (the label shows the setting, no blue)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 4.dp)) {
                val agc = lvl(6)
                val agcLbl = when (agc) { 1 -> "FAST"; 2 -> "MID"; 3 -> "SLOW"; else -> "AUTO" }
                OutlinedButton(onClick = { onDspControl(6, if (agc in 1..3) agc + 1 else 1) }) {
                    Text("AGC:$agcLbl", fontSize = 12.sp)
                }
                val ipo = lvl(7)
                val ipoLbl = when (ipo) { 1 -> "AMP1"; 2 -> "AMP2"; else -> "IPO" }
                OutlinedButton(onClick = { onDspControl(7, (ipo + 1) % 3) }, enabled = hf6m) { Text(ipoLbl, fontSize = 12.sp) }
            }
            // Levels: NB/DNR (991A toggle+slider, FTX-1 slider), AMC (FTX-1 only).
            // Proc (the radio speech processor) has been removed: it does nothing on USB audio
            // (radio shaping is bypassed on REAR/USB). Client-side EQ/AGC replaces it.
            // NB not in FM (tester-confirmed); DNR/AMC stay usable (the 991A OM does not limit
            // DNR to non-FM; AMC is TX audio, FTX-1).
            DspLevelRow("NB", if (isFtx1) null else 13, bit(13), 8, lvl(8), 0f, 10f, onDspControl, enabled = !isFm)
            DspLevelRow("DNR", if (isFtx1) null else 14, bit(14), 9, lvl(9), 0f, 10f, onDspControl)
            if (isFtx1) DspLevelRow("AMC", null, false, 11, lvl(11), 1f, 100f, onDspControl)
            // Contour / APF / Notch: on-off plus frequency (APF in CW only; Contour and Notch
            // not in FM)
            DspFreqRow("Contour", 15, bit(15), 18, frq(0), 10f, 3200f, !isFm && !isCw, onDspControl)
            DspFreqRow("APF", 16, bit(16), 19, frq(1), 0f, 50f, isCw, onDspControl)
            DspFreqRow("Notch", 17, bit(17), 20, frq(2), 1f, 320f, !isFm, onDspControl)

            // Clarifier: RIT/XIT on/off (bits 21/22) + offset (freqs[3], signed) + step.
            val ritOn = bit(21)
            val xitOn = bit(22)
            val off = frq(3).let { if (it > 32767) it - 65536 else it } // i16-as-u16 → signed Hz
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.padding(top = 6.dp),
            ) {
                DspToggleBtn("RIT", ritOn) { onDspControl(21, if (ritOn) 0 else 1) }
                DspToggleBtn("XIT", xitOn) { onDspControl(22, if (xitOn) 0 else 1) }
                // Only show an active offset (RIT/XIT on) in orange; the 991A can return a stored
                // P3 offset while the clarifier is off.
                val clarActive = ritOn || xitOn
                Text(
                    if (clarActive && off != 0) "%+d Hz".format(off) else "+0 Hz",
                    fontSize = 12.sp, fontWeight = FontWeight.Bold,
                    color = if (clarActive && off != 0) Color(0xFFFFAA28) else Color(0xFF808080),
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), modifier = Modifier.padding(top = 2.dp)) {
                for ((lbl, step) in listOf("-100" to -100, "-10" to -10)) {
                    OutlinedButton(onClick = { onDspControl(24, step) },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) { Text(lbl, fontSize = 11.sp) }
                }
                OutlinedButton(onClick = { onDspControl(23, 0) },
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) { Text("Clr", fontSize = 11.sp) }
                for ((lbl, step) in listOf("+10" to 10, "+100" to 100)) {
                    OutlinedButton(onClick = { onDspControl(24, step) },
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) { Text(lbl, fontSize = 11.sp) }
                }
            }
        }
    }
}

@Composable
private fun DspToggleBtn(label: String, on: Boolean, enabled: Boolean = true, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        enabled = enabled,
        colors = if (on) ButtonDefaults.buttonColors(containerColor = DSP_BLUE)
                 else ButtonDefaults.outlinedButtonColors(),
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 2.dp),
    ) { Text(label, fontSize = 12.sp) }
}

@Composable
private fun DspLevelRow(
    label: String,
    toggleCtrl: Int?,   // 991A on/off control index; null = slider only
    toggleOn: Boolean,
    levelCtrl: Int, levelValue: Int, min: Float, max: Float,
    onDspControl: (Int, Int) -> Unit,
    enabled: Boolean = true,
) {
    // Like squelch and RF gain: send on onValueChange, back to the server's value
    // after the release (`FollowingValue`).
    val v = com.sdrremote.ui.components.rememberFollowingValue(levelValue.toFloat().coerceIn(min, max))
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 2.dp)) {
        if (toggleCtrl != null) {
            DspToggleBtn(label, toggleOn, enabled) { onDspControl(toggleCtrl, if (toggleOn) 0 else 1) }
        } else {
            Text(label, fontSize = 12.sp, modifier = Modifier.width(56.dp))
        }
        Slider(
            value = v.value.coerceIn(min, max),
            onValueChange = { v.drag(it); onDspControl(levelCtrl, it.toInt()) },
            onValueChangeFinished = { v.release() },
            valueRange = min..max,
            enabled = enabled,
            modifier = Modifier.weight(1f),
        )
        Text("${v.value.toInt()}", fontSize = 11.sp, modifier = Modifier.width(36.dp))
    }
}

@Composable
private fun DspFreqRow(
    label: String, toggleCtrl: Int, on: Boolean, freqCtrl: Int, freqValue: Int,
    min: Float, max: Float, enabled: Boolean, onDspControl: (Int, Int) -> Unit,
) {
    val v = com.sdrremote.ui.components.rememberFollowingValue(freqValue.toFloat().coerceIn(min, max))
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 2.dp)) {
        Button(
            onClick = { onDspControl(toggleCtrl, if (on) 0 else 1) },
            enabled = enabled,
            colors = if (on) ButtonDefaults.buttonColors(containerColor = DSP_BLUE)
                     else ButtonDefaults.outlinedButtonColors(),
            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
        ) { Text(label, fontSize = 11.sp) }
        Slider(
            value = v.value.coerceIn(min, max),
            onValueChange = { v.drag(it); onDspControl(freqCtrl, it.toInt()) },
            onValueChangeFinished = { v.release() },
            valueRange = min..max,
            enabled = enabled,
            modifier = Modifier.weight(1f).padding(start = 6.dp),
        )
        Text("${v.value.toInt()}", fontSize = 11.sp, modifier = Modifier.width(44.dp))
    }
}

// Digit-tap tuning: every digit position is tappable; the upper half
// steps that decade up, the lower half down. Grouping dots are not tappable.
@Composable
private fun YaesuDigitTuner(freqHz: Long, onLongPress: () -> Unit, onDelta: (Long) -> Unit) {
    if (freqHz <= 0) return
    val cb by rememberUpdatedState(onDelta)
    val lp by rememberUpdatedState(onLongPress)
    val s = freqHz.toString()
    val n = s.length
    Row(verticalAlignment = Alignment.CenterVertically) {
        s.forEachIndexed { idx, ch ->
            // Grouping dot before every group of three (from the right).
            if (idx > 0 && (n - idx) % 3 == 0) {
                Text(".", fontSize = 30.sp, fontWeight = FontWeight.Bold, color = Color.Gray)
            }
            val power = n - 1 - idx
            var st = 1L
            repeat(power) { st *= 10 }
            val step = st
            Box(
                modifier = Modifier
                    .pointerInput(power) {
                        // Tap the top/bottom half = decade up/down; long press = type it.
                        detectTapGestures(
                            onTap = { offset -> cb(if (offset.y < size.height / 2f) step else -step) },
                            onLongPress = { lp() },
                        )
                    }
                    // Bigger digits and a wider, taller tap zone for finger use.
                    .padding(horizontal = 6.dp, vertical = 6.dp),
            ) {
                Text(ch.toString(), fontSize = 30.sp, fontWeight = FontWeight.Bold)
            }
        }
        Text(" Hz", fontSize = 13.sp, color = Color.Gray)
    }
}

// Touch stepper: - / + with a settable step size (10 Hz to 1 MHz).
@Composable
private fun YaesuFreqStepper(onDelta: (Long) -> Unit) {
    var stepHz by rememberSaveable { mutableStateOf(1000L) }
    val steps = listOf("10" to 10L, "100" to 100L, "1k" to 1_000L, "10k" to 10_000L, "100k" to 100_000L, "1M" to 1_000_000L)
    // Full width plus weighted buttons: Material buttons have a minimum width (~58dp)
    // which stops eight buttons fitting side by side on a phone (the + fell off).
    // weight(1f) overrides that minimum so everything always fits and stays visible.
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        modifier = Modifier.fillMaxWidth().padding(top = 2.dp),
    ) {
        Button(onClick = { onDelta(-stepHz) },
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(horizontal = 2.dp, vertical = 2.dp)) {
            Text("−", fontSize = 15.sp, maxLines = 1)
        }
        for ((lbl, s) in steps) {
            val sel = stepHz == s
            OutlinedButton(
                onClick = { stepHz = s },
                modifier = Modifier.weight(1f),
                colors = if (sel) ButtonDefaults.buttonColors(containerColor = DSP_BLUE) else ButtonDefaults.outlinedButtonColors(),
                contentPadding = PaddingValues(horizontal = 2.dp, vertical = 2.dp),
            ) { Text(lbl, fontSize = 10.sp, maxLines = 1, softWrap = false) }
        }
        Button(onClick = { onDelta(stepHz) },
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(horizontal = 2.dp, vertical = 2.dp)) {
            Text("+", fontSize = 15.sp, maxLines = 1)
        }
    }
}

private fun formatFreqMhz(hz: Long): String {
    if (hz == 0L) return "---"
    val mhz = hz / 1_000_000
    val khz = (hz % 1_000_000) / 1_000
    val sub = (hz % 1_000) / 10
    return "%d.%03d.%02d".format(mhz, khz, sub)
}

/**
 * A vertical Material slider. Compose ships only a horizontal Slider, so we render
 * a normal one and rotate it 270 degrees, swapping the measured width/height so it
 * occupies a tall-and-narrow box and hit-testing stays correct. Dragging up raises
 * the value (bottom = min, top = max); the natural direction for a graphic EQ.
 * The caller sizes the on-screen footprint via `modifier` (e.g. width x height).
 */
@Composable
private fun VerticalSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    valueRange: ClosedFloatingPointRange<Float>,
    modifier: Modifier = Modifier,
) {
    Slider(
        value = value,
        onValueChange = onValueChange,
        valueRange = valueRange,
        modifier = modifier
            .graphicsLayer {
                rotationZ = 270f
                transformOrigin = TransformOrigin(0f, 0f)
            }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(
                    Constraints(
                        minWidth = constraints.minHeight,
                        maxWidth = constraints.maxHeight,
                        minHeight = constraints.minWidth,
                        maxHeight = constraints.maxWidth,
                    )
                )
                layout(placeable.height, placeable.width) {
                    placeable.place(-placeable.width, 0)
                }
            },
    )
}

/** The label and hover text of a tuner setting, by its number on the wire. */
@Composable
private fun tunerSettingTexts(id: Int): Pair<String, String> = when (id) {
    1 -> stringResource(R.string.dev_tuner_threshold) to stringResource(R.string.dev_tuner_threshold_hover)
    2 -> stringResource(R.string.dev_tuner_hysteresis) to stringResource(R.string.dev_tuner_hysteresis_hover)
    3 -> stringResource(R.string.dev_tuner_min_press) to stringResource(R.string.dev_tuner_min_press_hover)
    4 -> stringResource(R.string.dev_tuner_min_tune) to stringResource(R.string.dev_tuner_min_tune_hover)
    else -> stringResource(R.string.dev_tuner_tuned_below) to stringResource(R.string.dev_tuner_tuned_below_hover)
}

/** One tuner: its name, the live yellow wire, the five settings and the edges. */
@Composable
private fun TunerLiveCard(
    t: uniffi.sdr_remote.BridgeTunerLive,
    amber: Color,
    onTunerSetting: (UByte, UByte, Float) -> Unit,
) {
    // Range, step and unit from the one source the server clamps to.
    val settings = remember { uniffi.sdr_remote.tunerSettings() }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(6.dp))
            .padding(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
            Text(t.label, fontWeight = FontWeight.Bold)
            StatusIndicator(t.connected)
        }
        val yellow = t.yellowV
        Text(
            stringResource(R.string.dev_tuner_live) + " " +
                (if (yellow != null) stringResource(R.string.dev_tuner_yellow) + " " + "%.2f V".format(yellow) else stringResource(R.string.dev_tuner_no_sample)),
            fontFamily = FontFamily.Monospace,
        )
        settings.forEachIndexed { i, def -> key(t.slot.toInt(), def.id.toInt()) {
            val server = t.values.getOrNull(i)
            val follow = rememberFollowingValue(server)
            val (label, hint) = tunerSettingTexts(def.id.toInt())
            val shown = if (def.inMs) "%.0f ms".format(follow.value) else "%.2f V".format(follow.value)
            Spacer(Modifier.height(4.dp))
            Text(label + " " + shown, fontSize = 14.sp)
            // The two callbacks are remembered on what does not change: the
            // tuner state `t` comes thirty times a second as a new object, and
            // a callback that captures it is new every time; material3 then
            // builds a new slider state and the drag breaks off under the
            // finger (see `FollowingValue`).
            val slot = t.slot
            val id = def.id
            val lo = def.lo
            val hi = def.hi
            val step = def.step
            val send by rememberUpdatedState(onTunerSetting)
            val onChange = remember(follow, lo, hi, step) {
                { v: Float -> follow.drag((Math.round(v / step) * step).coerceIn(lo, hi)) }
            }
            val onFinished = remember(follow, slot, id) {
                {
                    follow.release()
                    send(slot, id, follow.value)
                }
            }
            Slider(
                value = follow.value.coerceIn(lo, hi),
                onValueChange = onChange,
                onValueChangeFinished = onFinished,
                valueRange = lo..hi,
            )
            Text(hint, fontSize = 11.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
        } }
        Spacer(Modifier.height(4.dp))
        val edges = stringResource(R.string.dev_tuner_edges) + " " +
            stringResource(R.string.dev_tuner_active) + " " + "%.2f V".format(t.activeEdgeV) + "   " +
            stringResource(R.string.dev_tuner_idle) + " " + "%.2f V".format(t.idleEdgeV)
        if (t.edgesClamped) {
            Text(edges + "   " + stringResource(R.string.dev_tuner_clamped), color = amber, fontFamily = FontFamily.Monospace)
            Text(stringResource(R.string.dev_tuner_clamped_hover), fontSize = 11.sp, color = amber)
        } else {
            Text(edges, fontFamily = FontFamily.Monospace)
        }
    }
}
