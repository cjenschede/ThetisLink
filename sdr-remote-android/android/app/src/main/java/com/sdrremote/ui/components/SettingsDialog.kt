// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.material3.MaterialTheme
import com.sdrremote.ui.UiScale
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.TextButton
import android.content.Context
import android.content.ContextWrapper
import android.util.Log
import com.sdrremote.service.BlePttController
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.res.stringResource
import com.sdrremote.R

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun SettingsDialog(
    connected: Boolean,
    // The transport the engine runs on now, as the screen shows it ("QUIC" or
    // "QUIC via relay" - the engine's own word); empty before the first state.
    routeInUse: String = "",
    // The way the traffic takes now (build 139), shown instead of the route
    // while a session runs; the restart notice still compares the route.
    pathInUse: String = "",
    headsetActive: Boolean,
    headsetName: String?,
    audioMode: Int, // 0=Auto, 1=Speaker, 2=Headset
    onAudioModeChange: (Int) -> Unit,
    txProfileNames: List<String> = emptyList(),
    smeterSource: Int = 1,
    onSmeterSourceChange: (Int) -> Unit = {},
    dxSpotsEnabled: Boolean = true,
    dxClusterAvailable: Boolean = true,
    onDxSpotsEnabledChange: (Boolean) -> Unit = {},
    // The Bluetooth PTT button. The dialog shows and chooses; it never owns the
    // connection - that belongs to the ViewModel, so it survives this dialog
    // closing. The status arrives as itself and not as an ordinal: the
    // automatic reconnect replaced one state with another, and an int would have quietly renamed
    // "lost" to "waiting" everywhere it was read.
    bleStatus: BlePttController.Status = BlePttController.Status.Off,
    bleDevices: List<Triple<String, String, Int>> = emptyList(),
    onBlePttEnabled: (Boolean) -> Unit = {},
    onBleStartScan: () -> Unit = {},
    onBleStopScan: () -> Unit = {},
    onBlePick: (String) -> Unit = {},
    onBleReconnect: () -> Unit = {},
    // The control panels on USB: what the panel file said, and choosing one.
    panelFileStatus: String = "",
    onImportPanelFile: (android.net.Uri) -> Unit = {},
    panelIconStatus: String = "",
    onImportPanelIcons: (android.net.Uri) -> Unit = {},
    // The tuning step of a click of a panel's knob: the steps offered, with their words, and the one chosen.
    panelEncoderSteps: List<Pair<Long, String>> = emptyList(),
    panelEncoderHz: Long = 0,
    onPanelEncoderStep: (Long) -> Unit = {},
    // The roger beep: pitch, length, level, whether FM counts, and a tick per
    // channel. The tone and the rules live in the shared engine this app
    // already runs; this is only the way to say what it should do.
    // Which beep channels this station actually has. A beep is a thing you
    // put ON something, so a channel that is not there gets no tick, and
    // with none of them the whole section goes.
    rogerThetisPresent: Boolean = true,
    // The radio software's name for the texts that name it ("hpsdr" or "Thetis").
    radioSoftwareName: String = "Thetis",
    rogerRadio1Present: Boolean = true,
    rogerRadio2Present: Boolean = true,
    // Named by the shared rule on the Rust side, never guessed here.
    radio1Label: String = "Yaesu 1",
    radio2Label: String = "Yaesu 2",
    onRogerChange: (Float, Float, Int, Boolean, Boolean, Boolean, Boolean) -> Unit = { _, _, _, _, _, _, _ -> },
    // The developer mode (build 298): the ViewModel switches it.
    developerMode: Boolean = false,
    onDeveloperMode: (Boolean) -> Unit = {},
    onReboot: () -> Unit,
    onShutdown: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences(com.sdrremote.prefs.LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE) }
    var password by remember { mutableStateOf(prefs.getString("password", "") ?: "") }
    var rebootConfirm by remember { mutableStateOf(false) }
    var rogerFreq by remember { mutableStateOf(prefs.getFloat("roger_freq_hz", 1000f)) }
    var rogerVol by remember { mutableStateOf(prefs.getFloat("roger_volume", 0.25f)) }
    var rogerMs by remember { mutableStateOf(prefs.getInt("roger_duration_ms", 150)) }
    var rogerFm by remember { mutableStateOf(prefs.getBoolean("roger_include_fm", true)) }
    var rogerThetis by remember { mutableStateOf(prefs.getBoolean("roger_on_thetis", false)) }
    var rogerRadio1 by remember { mutableStateOf(prefs.getBoolean("roger_on_radio1", false)) }
    var rogerRadio2 by remember { mutableStateOf(prefs.getBoolean("roger_on_radio2", false)) }
    // Saved and sent in one place, so a setting cannot reach the engine without
    // also surviving a restart - which is the way round it went wrong on the
    // desktop (build 67).
    fun saveRoger() {
        prefs.edit()
            .putFloat("roger_freq_hz", rogerFreq)
            .putFloat("roger_volume", rogerVol)
            .putInt("roger_duration_ms", rogerMs)
            .putBoolean("roger_include_fm", rogerFm)
            .putBoolean("roger_on_thetis", rogerThetis)
            .putBoolean("roger_on_radio1", rogerRadio1)
            .putBoolean("roger_on_radio2", rogerRadio2)
            .apply()
        onRogerChange(rogerFreq, rogerVol, rogerMs, rogerFm, rogerThetis, rogerRadio1, rogerRadio2)
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.settings_title)) },
        text = {
            val maxHeight = (LocalConfiguration.current.screenHeightDp * 0.6f).dp
            Column(modifier = Modifier
                .heightIn(max = maxHeight)
                .verticalScroll(rememberScrollState())) {
                // Password
                Text(stringResource(R.string.settings_server_password), fontSize = 14.sp)
                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it },
                    label = { Text(stringResource(R.string.settings_password)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(4.dp))
                if (password.isBlank()) {
                    Text(stringResource(R.string.settings_password_required), fontSize = 12.sp, color = Color(0xFFE53935))
                }

                // Relay connection: for clients that cannot port-forward.
                // Read once at app start; changing it takes effect after a restart.
                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                var relayEnabled by remember { mutableStateOf(prefs.getBoolean("relay_enabled", false)) }
                var relayUrl by remember { mutableStateOf(prefs.getString("relay_url", "") ?: "") }
                var relayStation by remember { mutableStateOf(prefs.getString("relay_station", "") ?: "") }
                var relayToken by remember { mutableStateOf(prefs.getString("relay_token", "") ?: "") }
                var relayDeviceName by remember { mutableStateOf(prefs.getString("relay_device_name", "") ?: "") }
                // Whether the relay is the active transport THIS session (written by the
                // ViewModel at bridge creation). Used to show a restart notice when the
                // live toggle differs - symmetric for turning the relay on AND off.
                val relayActiveSession = remember { prefs.getBoolean("relay_active_session", false) }
                // No line before the engine's first state: an empty word would
                // otherwise read as UDP and ask for a restart that is not needed.
                if (routeInUse.isNotEmpty()) {
                    // The route the settings ask for, by the bridge's own rule:
                    // asked of it, not worked out here. Remembered
                    // per set of values, like relayIsConfigured below.
                    val routeWanted = remember(relayEnabled, relayUrl, relayStation, relayToken) {
                        uniffi.sdr_remote.expectedRouteLabel(relayEnabled, relayUrl, relayStation, relayToken)
                    }
                    val routeDiffers = routeWanted != routeInUse
                    Text(
                        stringResource(R.string.settings_route_in_use, if (pathInUse.isNotEmpty()) pathInUse else routeInUse) +
                            if (routeDiffers) ": " + stringResource(R.string.settings_route_restart) else "",
                        fontSize = 11.sp,
                        color = if (routeDiffers) Color(0xFFC8A028) else Color.Gray,
                    )
                }
                Spacer(Modifier.height(8.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.settings_connect_via_relay), fontSize = 14.sp)
                    Spacer(Modifier.width(8.dp))
                    Switch(
                        checked = relayEnabled,
                        onCheckedChange = { relayEnabled = it; prefs.edit().putBoolean("relay_enabled", it).apply() },
                    )
                }
                Text(
                    stringResource(R.string.settings_relay_hint),
                    fontSize = 11.sp,
                    color = Color.Gray,
                )
                // Dynamic restart notice: appears when the current relay config differs
                // from what is active this session (turning it on OR off).
                // Asked of the shared rule rather than worked out here: it counts
                // the token too, and leaving it out meant this notice stayed away
                // at the moment the relay actually became usable.
                // Remembered per set of values: this crosses into the native
                // library, and it sits in a composable that redraws on every
                // keystroke in the four fields above it.
                val relayConfiguredNow = remember(relayEnabled, relayUrl, relayStation, relayToken) {
                    uniffi.sdr_remote.relayIsConfigured(relayEnabled, relayUrl, relayStation, relayToken)
                }
                if (relayConfiguredNow != relayActiveSession) {
                    Text(
                        if (relayActiveSession) stringResource(R.string.settings_relay_saved_stop)
                        else stringResource(R.string.settings_relay_saved_start),
                        fontSize = 11.sp,
                        color = Color(0xFFC8A028),
                    )
                }
                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = relayUrl,
                    onValueChange = { relayUrl = it; prefs.edit().putString("relay_url", it).apply() },
                    label = { Text(stringResource(R.string.settings_relay_url)) },
                    placeholder = { Text("ws://relay.example.com:18080") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = relayStation,
                    onValueChange = { relayStation = it; prefs.edit().putString("relay_station", it).apply() },
                    label = { Text(stringResource(R.string.settings_station_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = relayToken,
                    onValueChange = { relayToken = it; prefs.edit().putString("relay_token", it).apply() },
                    label = { Text(stringResource(R.string.settings_token)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    modifier = Modifier.fillMaxWidth(),
                )
                Spacer(Modifier.height(4.dp))
                OutlinedTextField(
                    value = relayDeviceName,
                    onValueChange = { relayDeviceName = it; prefs.edit().putString("relay_device_name", it).apply() },
                    label = { Text(stringResource(R.string.settings_device_name)) },
                    singleLine = true,
                    supportingText = { Text(stringResource(R.string.settings_device_name_hint)) },
                    modifier = Modifier.fillMaxWidth(),
                )

                // How large the app draws itself.
                //
                // A step down is not only smaller: it is more on the screen at
                // once, and past a point it is what lets the phone stand on its
                // side at all. The line underneath says which, because a setting
                // that quietly changes a second thing is a setting people undo
                // by accident.
                Spacer(Modifier.height(8.dp))
                val scaleCtx = LocalContext.current
                val uiScale = UiScale.scale
                val swDp = LocalConfiguration.current.smallestScreenWidthDp
                Text(stringResource(R.string.settings_ui_scale), fontSize = 14.sp)
                // The six steps share the width instead of each taking what it
                // wants. A plain row of six buttons is wide enough to run off the
                // right-hand side of a narrow dialog once the system font is
                // turned up - and what falls off the end is 50% and 42%, the two
                // that matter most to someone who is looking for room (unmeasured
                // but arithmetic: six buttons of some 64dp
                // against roughly 328dp of dialog).
                //
                // A weight is legal here where it was not in the MIDI dialog: a
                // row divides the horizontal axis, and that one is bounded.
                Row(verticalAlignment = Alignment.CenterVertically) {
                    for (step in UiScale.STEPS) {
                        val chosen = step == uiScale
                        TextButton(
                            onClick = { UiScale.set(scaleCtx, step) },
                            modifier = Modifier.weight(1f),
                            contentPadding = PaddingValues(horizontal = 2.dp, vertical = 8.dp),
                        ) {
                            Text(
                                "${(step * 100).toInt()}%",
                                fontSize = 13.sp,
                                maxLines = 1,
                                fontWeight = if (chosen) FontWeight.Bold else FontWeight.Normal,
                                color = if (chosen) MaterialTheme.colorScheme.primary else Color.Gray,
                            )
                        }
                    }
                }
                Text(
                    if (UiScale.landscapeAllowed(swDp, uiScale)) {
                        stringResource(R.string.settings_ui_scale_landscape_on)
                    } else {
                        stringResource(R.string.settings_ui_scale_landscape_off)
                    },
                    fontSize = 11.sp,
                    color = Color.Gray,
                )

                // PTT mode
                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                Text(stringResource(R.string.settings_ptt_mode), fontSize = 14.sp)
                Spacer(Modifier.height(4.dp))
                var pttToggle by remember { mutableStateOf(prefs.getBoolean("ptt_toggle", false)) }
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    SegmentedButton(
                        selected = !pttToggle,
                        onClick = { pttToggle = false; prefs.edit().putBoolean("ptt_toggle", false).apply() },
                        shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                    ) { Text(stringResource(R.string.settings_push_to_talk), fontSize = 12.sp) }
                    SegmentedButton(
                        selected = pttToggle,
                        onClick = { pttToggle = true; prefs.edit().putBoolean("ptt_toggle", true).apply() },
                        shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                    ) { Text(stringResource(R.string.settings_toggle), fontSize = 12.sp) }
                }

                // Volume button PTT (BT remote)
                Spacer(Modifier.height(8.dp))
                var volumePtt by remember { mutableStateOf(prefs.getBoolean("volume_ptt", false)) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.settings_bt_remote_ptt), fontSize = 14.sp)
                    Spacer(Modifier.weight(1f))
                    Switch(
                        checked = volumePtt,
                        onCheckedChange = { volumePtt = it; prefs.edit().putBoolean("volume_ptt", it).apply() },
                    )
                }
                Text(stringResource(R.string.settings_bt_remote_hint), fontSize = 11.sp, color = Color.Gray)

                // Phone volume buttons as PTT (never Bluetooth; headset keeps its own volume)
                Spacer(Modifier.height(8.dp))
                var volumeKeysPtt by remember { mutableStateOf(prefs.getBoolean("volume_keys_ptt", false)) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.settings_volume_keys_ptt), fontSize = 14.sp)
                    Spacer(Modifier.weight(1f))
                    Switch(
                        checked = volumeKeysPtt,
                        onCheckedChange = { volumeKeysPtt = it; prefs.edit().putBoolean("volume_keys_ptt", it).apply() },
                    )
                }
                Text(stringResource(R.string.settings_volume_keys_hint), fontSize = 11.sp, color = Color.Gray)

                // The control panels on USB: the layout comes from the desktop's panel file.
                Spacer(Modifier.height(8.dp))
                val panelFilePicker = androidx.activity.compose.rememberLauncherForActivityResult(
                    androidx.activity.result.contract.ActivityResultContracts.OpenDocument(),
                ) { uri -> uri?.let(onImportPanelFile) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(stringResource(R.string.panels_title), fontSize = 14.sp)
                    Spacer(Modifier.weight(1f))
                    // Any type: a .conf file has no type of its own. Spelled out, as the text
                    // itself would open a block comment for a reader of this file.
                    OutlinedButton(onClick = { panelFilePicker.launch(arrayOf("\u002A/\u002A")) }) {
                        Text(stringResource(R.string.panels_import), fontSize = 12.sp)
                    }
                }
                if (panelFileStatus.isNotEmpty()) Text(panelFileStatus, fontSize = 11.sp)
                val panelIconPicker = androidx.activity.compose.rememberLauncherForActivityResult(
                    androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree(),
                ) { uri -> uri?.let(onImportPanelIcons) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Spacer(Modifier.weight(1f))
                    OutlinedButton(onClick = { panelIconPicker.launch(null) }) {
                        Text(stringResource(R.string.panels_icons_import), fontSize = 12.sp)
                    }
                }
                if (panelIconStatus.isNotEmpty()) Text(panelIconStatus, fontSize = 11.sp)
                Text(stringResource(R.string.panels_icons_hint), fontSize = 11.sp, color = Color.Gray)
                if (panelEncoderSteps.isNotEmpty()) {
                    Spacer(Modifier.height(4.dp))
                    Text(stringResource(R.string.panels_knob_step), fontSize = 12.sp)
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        panelEncoderSteps.forEachIndexed { index, (hz, label) ->
                            SegmentedButton(
                                selected = panelEncoderHz == hz,
                                onClick = { onPanelEncoderStep(hz) },
                                shape = SegmentedButtonDefaults.itemShape(index = index, count = panelEncoderSteps.size),
                            ) { Text(label, fontSize = 11.sp, maxLines = 1) }
                        }
                    }
                }
                Text(stringResource(R.string.panels_hint), fontSize = 11.sp, color = Color.Gray)

                // A Bluetooth PTT button on its own GATT connection. Unlike the
                // two switches above this one is not a key or a touch event, so
                // it needs the Bluetooth API - and that is why it starts at
                // Android 12: below that a scan also needs the location
                // permission, which is a large ask for a transmit button. The
                // switch stays visible there and says why, because a setting
                // that vanishes reads as a bug.
                Spacer(Modifier.height(8.dp))
                val blePttActivity = LocalContext.current.findMainActivity()
                val bleSupported = BlePttController.supported()
                var blePtt by remember { mutableStateOf(prefs.getBoolean("ble_ptt", false)) }
                var bleName by remember { mutableStateOf(prefs.getString("ble_ptt_name", "") ?: "") }
                var blePicking by remember { mutableStateOf(false) }
                var bleRefused by remember { mutableStateOf(false) }

                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        stringResource(R.string.settings_ble_ptt),
                        fontSize = 14.sp,
                        color = if (bleSupported) Color.Unspecified else Color.Gray,
                    )
                    Spacer(Modifier.weight(1f))
                    Switch(
                        checked = blePtt,
                        enabled = bleSupported,
                        onCheckedChange = { on ->
                            // Logged from the first line. A switch that does
                            // nothing and a switch whose callback never runs
                            // look identical from the outside, and the first
                            // build had no way to tell them apart.
                            Log.i("BlePtt", "switch -> $on, activity=${blePttActivity != null}")
                            if (!on) {
                                blePtt = false
                                prefs.edit().putBoolean("ble_ptt", false).apply()
                                onBlePttEnabled(false)
                                return@Switch
                            }
                            val act = blePttActivity
                            if (act == null) {
                                Log.w("BlePtt", "no activity behind this dialog: cannot ask")
                                return@Switch
                            }
                            act.requestBluetoothPermission { granted ->
                                Log.i("BlePtt", "permission granted=$granted")
                                bleRefused = !granted
                                if (granted) {
                                    blePtt = true
                                    prefs.edit().putBoolean("ble_ptt", true).apply()
                                    onBlePttEnabled(true)
                                    if (bleName.isBlank()) blePicking = true
                                }
                            }
                        },
                    )
                }
                Text(
                    when {
                        !bleSupported -> stringResource(R.string.settings_ble_ptt_needs_android12)
                        bleRefused -> stringResource(R.string.settings_ble_ptt_no_permission)
                        else -> stringResource(R.string.settings_ble_ptt_hint)
                    },
                    fontSize = 11.sp,
                    color = Color.Gray,
                )

                if (blePtt && bleSupported) {
                    Text(
                        when (bleStatus) {
                            BlePttController.Status.Connecting ->
                                stringResource(R.string.settings_ble_ptt_connecting)
                            BlePttController.Status.Connected ->
                                stringResource(R.string.settings_ble_ptt_connected, bleName)
                            BlePttController.Status.Waiting ->
                                stringResource(R.string.settings_ble_ptt_waiting)
                            else -> bleName.ifBlank { "" }
                        },
                        fontSize = 11.sp,
                        // Amber, not red. Waiting is the expected state after
                        // walking out of range, and nothing needs doing.
                        color = if (bleStatus == BlePttController.Status.Waiting)
                            Color(0xFFE0A030) else Color.Gray,
                    )
                    Row {
                        TextButton(onClick = { blePicking = true }) {
                            Text(stringResource(R.string.settings_ble_ptt_choose), fontSize = 12.sp)
                        }
                        // Still here even though Android should manage on its
                        // own. autoConnect is known to behave differently
                        // between phones, and a button that does nothing beats
                        // no way out at all.
                        if (bleName.isNotBlank() && bleStatus != BlePttController.Status.Connected) {
                            TextButton(onClick = { onBleReconnect() }) {
                                Text(stringResource(R.string.settings_ble_ptt_reconnect), fontSize = 12.sp)
                            }
                        }
                    }
                }

                if (blePicking) {
                    BlePttPicker(
                        devices = bleDevices,
                        onDismiss = { blePicking = false },
                        onPick = { address, name ->
                            bleName = name
                            prefs.edit()
                                .putString("ble_ptt_address", address)
                                .putString("ble_ptt_name", name)
                                .apply()
                            blePicking = false
                            onBlePick(address)
                        },
                    )
                    // DisposableEffect, not LaunchedEffect: the picker can leave
                    // in more ways than its own two buttons. Closing the whole
                    // settings dialog takes this subtree out of composition and
                    // neither onDismiss nor onPick ever runs - so the scan kept
                    // going and, since build 10, the button stayed released as
                    // well, because scanning lets go of it first.
                    //
                    // Hanging the cleanup on disposal covers every exit,
                    // including the ones nobody thought of.
                    DisposableEffect(Unit) {
                        onBleStartScan()
                        onDispose { onBleStopScan() }
                    }
                }

                // DX cluster spot stream - a data-saving toggle for metered links.
                // Only where there is a cluster to switch off: a server with no
                // callsign, or with the cluster off, can never send a spot, and
                // the switch sat there ON regardless - promising a stream that
                // could not come.
                if (dxClusterAvailable) {
                    Spacer(Modifier.height(12.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.settings_dx_spots), fontSize = 14.sp)
                        Spacer(Modifier.weight(1f))
                        Switch(
                            checked = dxSpotsEnabled,
                            onCheckedChange = { onDxSpotsEnabledChange(it) },
                        )
                    }
                    Text(stringResource(R.string.settings_dx_spots_hint), fontSize = 11.sp, color = Color.Gray)
                }

                // Roger beep - a tone at the end of a transmission, sent while
                // the transmitter is still keyed. Releasing PTT holds it for the
                // length set here, so the far end actually hears it.
                if (rogerThetisPresent || rogerRadio1Present || rogerRadio2Present) {
                    Spacer(Modifier.height(12.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                    Text(stringResource(R.string.settings_roger), fontSize = 14.sp)
                    Text(stringResource(R.string.settings_roger_hint), fontSize = 11.sp, color = Color.Gray)
                    Spacer(Modifier.height(6.dp))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (rogerThetisPresent) {
                            Text(radioSoftwareName, fontSize = 13.sp)
                            Switch(checked = rogerThetis, onCheckedChange = {
                                rogerThetis = it; saveRoger()
                            })
                            Spacer(Modifier.weight(1f))
                        }
                        if (rogerRadio1Present) {
                            Text(radio1Label, fontSize = 13.sp)
                            Switch(checked = rogerRadio1, onCheckedChange = {
                                rogerRadio1 = it; saveRoger()
                            })
                            Spacer(Modifier.weight(1f))
                        }
                        if (rogerRadio2Present) {
                            Text(radio2Label, fontSize = 13.sp)
                            Switch(checked = rogerRadio2, onCheckedChange = {
                                rogerRadio2 = it; saveRoger()
                            })
                        }
                    }
                    Text("${rogerFreq.toInt()} Hz", fontSize = 12.sp, color = Color.Gray)
                    Slider(
                        value = rogerFreq,
                        onValueChange = { rogerFreq = it; saveRoger() },
                        valueRange = 300f..2700f,
                    )
                    Text("${rogerMs} ms", fontSize = 12.sp, color = Color.Gray)
                    Slider(
                        value = rogerMs.toFloat(),
                        onValueChange = { rogerMs = it.toInt(); saveRoger() },
                        valueRange = 50f..1500f,
                    )
                    Text(stringResource(R.string.settings_roger_volume) + " " +
                         String.format("%.2f", rogerVol), fontSize = 12.sp, color = Color.Gray)
                    Slider(
                        value = rogerVol,
                        onValueChange = { rogerVol = it; saveRoger() },
                        valueRange = 0f..1f,
                    )
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(stringResource(R.string.settings_roger_fm), fontSize = 13.sp)
                        Spacer(Modifier.weight(1f))
                        Switch(checked = rogerFm, onCheckedChange = { rogerFm = it; saveRoger() })
                    }
                }

                // Audio routing
                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                Text(stringResource(R.string.settings_audio_routing), fontSize = 14.sp)
                Spacer(Modifier.height(4.dp))
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    val labels = listOf(
                        stringResource(R.string.settings_audio_auto),
                        stringResource(R.string.settings_audio_speaker),
                        stringResource(R.string.settings_audio_headset),
                    )
                    labels.forEachIndexed { index, label ->
                        SegmentedButton(
                            selected = audioMode == index,
                            onClick = { onAudioModeChange(index) },
                            shape = SegmentedButtonDefaults.itemShape(index = index, count = labels.size),
                        ) { Text(label, fontSize = 12.sp) }
                    }
                }
                Spacer(Modifier.height(4.dp))
                val statusText = if (headsetActive && headsetName != null) {
                    stringResource(R.string.settings_headset_named, headsetName)
                } else if (headsetActive) {
                    stringResource(R.string.settings_headset_active)
                } else {
                    stringResource(R.string.settings_handsfree_speaker)
                }
                Text(statusText, fontSize = 12.sp, color = if (headsetActive) Color(0xFF00C800) else Color.Gray)

                // S-meter source: mirrors Thetis Multimeter Sig/Avg/MaxBin
                // selection. Same setting for both RX1 and RX2.
                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                Text(stringResource(R.string.settings_smeter_source), fontSize = 14.sp)
                Spacer(Modifier.height(4.dp))
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    val labels = listOf("Sig", "Avg", "MaxBin")
                    labels.forEachIndexed { index, label ->
                        SegmentedButton(
                            selected = smeterSource == index,
                            onClick = { onSmeterSourceChange(index) },
                            shape = SegmentedButtonDefaults.itemShape(index = index, count = labels.size),
                        ) { Text(label, fontSize = 12.sp) }
                    }
                }
                Text(stringResource(R.string.settings_smeter_hint), fontSize = 11.sp, color = Color.Gray)

                // Mic → TX Profile mapping (phone mic + BT headset)
                if (txProfileNames.isNotEmpty()) {
                    Spacer(Modifier.height(12.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                    Text(stringResource(R.string.settings_mic_tx_profile), fontSize = 14.sp)
                    Spacer(Modifier.height(4.dp))

                    val micLabels = listOf(
                        stringResource(R.string.settings_mic_phone),
                        stringResource(R.string.settings_mic_bt),
                    )
                    val micKeys = listOf("android_mic", "android_bt")
                    // One name per radio software, joined by `|` (build 19): this
                    // radio software's name is shown and replaced, the others kept.
                    micLabels.forEachIndexed { i, label ->
                        var stored by remember {
                            mutableStateOf(prefs.getString("mic_profile_${micKeys[i]}", "") ?: "")
                        }
                        val names = stored.split('|').map { it.trim() }.filter { it.isNotEmpty() }
                        // In the list's order, as the PTT chooses (build 20).
                        val selectedProfile = txProfileNames.firstOrNull { it in names } ?: ""
                        val others = names.filter { it !in txProfileNames }
                        fun store(chosen: String?) {
                            val kept = others + listOfNotNull(chosen)
                            stored = kept.joinToString("|")
                            prefs.edit().putString("mic_profile_${micKeys[i]}", stored).apply()
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(label, fontSize = 12.sp, modifier = Modifier.weight(0.4f))
                            var expanded by remember { mutableStateOf(false) }
                            Box(modifier = Modifier.weight(0.6f)) {
                                OutlinedButton(onClick = { expanded = true }, modifier = Modifier.fillMaxWidth()) {
                                    Text(
                                        when {
                                            selectedProfile.isNotEmpty() -> selectedProfile
                                            others.isNotEmpty() -> stringResource(R.string.settings_mic_profile_other_software, others.joinToString(", "))
                                            else -> stringResource(R.string.settings_none)
                                        },
                                        fontSize = 11.sp, maxLines = 1
                                    )
                                }
                                DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
                                    DropdownMenuItem(
                                        text = { Text(stringResource(R.string.settings_none)) },
                                        onClick = {
                                            store(null)
                                            expanded = false
                                        }
                                    )
                                    txProfileNames.forEachIndexed { idx, name ->
                                        DropdownMenuItem(
                                            text = { Text(name, fontSize = 12.sp) },
                                            onClick = {
                                                store(name)
                                                expanded = false
                                            }
                                        )
                                    }
                                }
                            }
                        }
                    }
                    Text(stringResource(R.string.settings_mic_tx_hint), fontSize = 11.sp, color = Color.Gray)
                }

                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                Text(stringResource(R.string.settings_mic_gate_delay), fontSize = 14.sp)
                Spacer(Modifier.height(4.dp))
                val gateLabels = listOf(
                    stringResource(R.string.settings_gate_radio_software_mic, radioSoftwareName),
                    stringResource(R.string.settings_gate_yaesu_mic),
                    stringResource(R.string.settings_mic_bt),
                )
                val gateKeys = listOf("thetis_android_mic", "yaesu_android_mic", "android_bt")
                val gateDefaults = listOf(0, 100, 0)
                gateLabels.forEachIndexed { i, label ->
                    var delayText by remember {
                        mutableStateOf(prefs.getInt("mic_gate_delay_ms_${gateKeys[i]}", gateDefaults[i]).toString())
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(label, fontSize = 12.sp, modifier = Modifier.weight(0.55f))
                        OutlinedTextField(
                            value = delayText,
                            onValueChange = { raw ->
                                val filtered = raw.filter { it.isDigit() }.take(3)
                                val value = filtered.toIntOrNull()?.coerceIn(0, 800) ?: 0
                                delayText = if (filtered.isEmpty()) "" else value.toString()
                                prefs.edit().putInt("mic_gate_delay_ms_${gateKeys[i]}", value).apply()
                            },
                            label = { Text("ms") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(0.45f),
                        )
                    }
                }
                Text(
                    stringResource(R.string.settings_mic_gate_hint),
                    fontSize = 11.sp,
                    color = Color.Gray,
                )

                // The developer mode (build 298): a code while it is off, the
                // sign and a way out while it is on. Its tools are drawn by the
                // statistics block, and only in the mode.
                Spacer(Modifier.height(12.dp))
                HorizontalDivider()
                Spacer(Modifier.height(8.dp))
                if (developerMode) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("DEV", color = com.sdrremote.prefs.DeveloperMode.COLOUR, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                        Spacer(Modifier.width(8.dp))
                        TextButton(onClick = { onDeveloperMode(false) }) {
                            Text(stringResource(R.string.settings_dev_off), fontSize = 12.sp)
                        }
                    }
                    Text(stringResource(R.string.settings_dev_on), fontSize = 11.sp, color = Color.Gray)
                } else {
                    var devCode by remember { mutableStateOf("") }
                    OutlinedTextField(
                        value = devCode,
                        onValueChange = { typed ->
                            devCode = typed
                            if (uniffi.sdr_remote.developerCodeMatches(typed)) {
                                devCode = ""
                                onDeveloperMode(true)
                            }
                        },
                        label = { Text(stringResource(R.string.settings_dev_code), fontSize = 12.sp) },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        modifier = Modifier.width(160.dp),
                    )
                }

                if (connected) {
                    Spacer(Modifier.height(12.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(12.dp))

                    if (rebootConfirm) {
                        Text(stringResource(R.string.settings_remote_server_pc), color = Color.Red, fontSize = 14.sp)
                        Spacer(Modifier.height(8.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onClick = {
                                    onReboot()
                                    rebootConfirm = false
                                    onDismiss()
                                },
                                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC80000)),
                            ) {
                                Text(stringResource(R.string.settings_reboot), color = Color.White)
                            }
                            Button(
                                onClick = {
                                    onShutdown()
                                    rebootConfirm = false
                                    onDismiss()
                                },
                                colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF800000)),
                            ) {
                                Text(stringResource(R.string.settings_shutdown), color = Color.White)
                            }
                        }
                        Spacer(Modifier.height(4.dp))
                        TextButton(onClick = { rebootConfirm = false }) {
                            Text(stringResource(R.string.common_cancel))
                        }
                    } else {
                        Button(
                            onClick = { rebootConfirm = true },
                            colors = ButtonDefaults.buttonColors(containerColor = Color(0xFF404040)),
                        ) {
                            Text(stringResource(R.string.settings_remote_reboot_shutdown), color = Color.White)
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                prefs.edit().putString("password", password).apply()
                onDismiss()
            }) { Text(stringResource(R.string.common_save)) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(stringResource(R.string.common_cancel)) }
        },
    )
}

/**
 * Which button is yours.
 *
 * Everything with a name is listed rather than only what advertises the PTT
 * service: the advertisement does not have to carry it, and a button that never
 * appears cannot be picked. The likely ones sort to the top.
 */
@Composable
private fun BlePttPicker(
    devices: List<Triple<String, String, Int>>,
    onDismiss: () -> Unit,
    onPick: (String, String) -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
        title = { Text(stringResource(R.string.settings_ble_ptt_choose), fontSize = 16.sp) },
        text = {
            Column {
                if (devices.isEmpty()) {
                    Text(stringResource(R.string.settings_ble_ptt_scanning), fontSize = 13.sp)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        stringResource(R.string.settings_ble_ptt_none_yet),
                        fontSize = 11.sp,
                        color = Color.Gray,
                    )
                } else {
                    devices.forEach { (address, name, rssi) ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onPick(address, name) }
                                .padding(vertical = 6.dp),
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(name, fontSize = 14.sp)
                                Text(address, fontSize = 10.sp, color = Color.Gray)
                            }
                            Text("$rssi dBm", fontSize = 11.sp, color = Color.Gray)
                        }
                    }
                }
            }
        },
    )
}

/**
 * The activity behind a Compose dialog.
 *
 * `LocalContext.current as? MainActivity` looks right and is not: inside a
 * dialog the context is a wrapper around the activity, so the cast quietly
 * yields null and everything hanging off it does nothing at all. Walk the
 * wrappers instead.
 */
internal fun Context.findMainActivity(): com.sdrremote.MainActivity? {
    var c: Context = this
    while (true) {
        if (c is com.sdrremote.MainActivity) return c
        c = (c as? ContextWrapper)?.baseContext ?: return null
    }
}
