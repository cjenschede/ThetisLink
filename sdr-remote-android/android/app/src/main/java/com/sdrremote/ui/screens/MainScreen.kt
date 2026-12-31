// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.screens

import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.Lifecycle
import com.sdrremote.prefs.LocalAudioPrefs
import android.content.Context
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.ui.text.style.TextAlign
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import kotlinx.coroutines.delay
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import com.sdrremote.ui.components.findMainActivity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import com.sdrremote.ui.components.AudioStats
import com.sdrremote.ui.components.BufferViewPanel
import com.sdrremote.ui.components.SERVER_FLOOR_DB
import com.sdrremote.ui.components.SERVER_RANGE_DB
import com.sdrremote.ui.components.ConnectionPanel
import com.sdrremote.ui.components.StationNoticeLines
import com.sdrremote.ui.components.FilterBandwidthControl
import com.sdrremote.ui.components.FrequencyDisplay
import com.sdrremote.ui.components.PttButton
import com.sdrremote.ui.components.RadioControls
import com.sdrremote.ui.components.SettingsDialog
import com.sdrremote.ui.components.SpectrumControls
import com.sdrremote.ui.components.SpectrumPlot
import com.sdrremote.ui.components.VolumeControls
import com.sdrremote.ui.components.WaterfallView
import com.sdrremote.viewmodel.SdrViewModel
import com.sdrremote.viewmodel.YAESU_DEVICE_TAB
import com.sdrremote.R
import uniffi.sdr_remote.version
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.runtime.mutableIntStateOf
import kotlin.math.abs
import kotlin.math.ln
import kotlin.math.exp
import kotlin.math.min
import kotlin.math.roundToInt
import androidx.compose.foundation.Canvas
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.StrokeCap

// Logarithmic volume mapping (0.001..3.0, allows boost up to 300%)
private const val LOG_VOL_MIN = 0.001f
private const val LOG_VOL_MAX = 3.0f
private fun volToSlider(v: Float): Float {
    val clamped = v.coerceIn(LOG_VOL_MIN, LOG_VOL_MAX)
    return (ln(clamped) - ln(LOG_VOL_MIN)) / (ln(LOG_VOL_MAX) - ln(LOG_VOL_MIN))
}
private fun sliderToVol(s: Float): Float {
    return exp(ln(LOG_VOL_MIN) + s * (ln(LOG_VOL_MAX) - ln(LOG_VOL_MIN)))
}

// The volume as a percentage the way the panels and the desktop show it: the position on the
// log scale from LOG_VOL_MIN to 1 (a gain of 1 is 100 %), going on the same way above 1, so the
// end of this slider (3x) is about 116 %. The same rule as volume_percent in the desktop client
// (radio_state.rs); the app has no Kotlin tests, so the two are kept alike by hand.
private fun volumePercent(v: Float): Int =
    (ln(v.coerceAtLeast(LOG_VOL_MIN) / LOG_VOL_MIN) / ln(1f / LOG_VOL_MIN) * 100f).roundToInt()

// The track of the volume slider: blue up to the knob, the part above 100 % (a gain over 1) red.
@Composable
private fun VolumeTrack(position: Float) {
    val active = MaterialTheme.colorScheme.primary
    val inactive = MaterialTheme.colorScheme.surfaceVariant
    val over = Color(0xFFF44336)
    val unity = volToSlider(1f)
    Canvas(Modifier.fillMaxWidth().height(4.dp)) {
        val y = size.height / 2
        val w = size.width
        val stroke = size.height
        drawLine(inactive, Offset(0f, y), Offset(w, y), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(active, Offset(0f, y), Offset(w * min(position, unity), y), strokeWidth = stroke, cap = StrokeCap.Round)
        if (position > unity) {
            drawLine(over, Offset(w * unity, y), Offset(w * position, y), strokeWidth = stroke, cap = StrokeCap.Round)
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MainScreen(viewModel: SdrViewModel = viewModel()) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    val yaesuActive by viewModel.yaesuMode.collectAsStateWithLifecycle()
    val yaesuTxLoad by viewModel.yaesuTxLoad.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE) }
    // The measurement switch, for both places that show it (build 181): on asks
    // for location first - for the cell and GPS rows - and starts either way.
    val onMeasurement: (Boolean) -> Unit = remember(viewModel, context) {
        { on ->
            val act = context.findMainActivity()
            if (on && act != null) {
                act.requestLocationPermission { viewModel.setMeasurement(true) }
            } else {
                viewModel.setMeasurement(on)
            }
        }
    }
    // The tools only the developer mode draws (build 298): the measurement -
    // and with it the one request for location - "relay only" and "force TCP".
    // Null outside the mode, and the statistics block draws none of them.
    val developerMode by viewModel.developerMode.collectAsStateWithLifecycle()
    val panelFileStatus by viewModel.panelFileStatus.collectAsStateWithLifecycle()
    val panelEncoderHz by viewModel.panelEncoderHz.collectAsStateWithLifecycle()
    val panelIconStatus by viewModel.panelIconStatus.collectAsStateWithLifecycle()
    val devMeasurement: ((Boolean) -> Unit)? = if (developerMode) onMeasurement else null
    val devRelayOnly: ((Boolean) -> Unit)? = if (developerMode) { { on: Boolean -> viewModel.setRelayOnly(on) } } else null
    val devForceTcp: ((Boolean) -> Unit)? = if (developerMode) { { on: Boolean -> viewModel.setForceTcp(on) } } else null

    // First-run wizard owns the viewport until the user finishes
    // it OR explicitly skips. `wizardActive` is also flipped on by a small
    // "Re-run setup wizard" entry in the settings dialog so an operator can
    // restart it manually after a fresh app install OR a misconfigure.
    var wizardActive by rememberSaveable {
        mutableStateOf(WizardPrefs.isFirstRun(context))
    }
    // Bump the counter on every transition into Connected - covers both
    // the wizard path and the skipped-wizard / manual path.
    LaunchedEffect(state.connected) {
        if (state.connected) WizardPrefs.markSuccessful(context)
    }
    // Whichever way it opens or closes - the button, the first run, Skip, Finish, or the
    // system bringing it back - the model hears of it.
    LaunchedEffect(wizardActive) { viewModel.setWizardShown(wizardActive) }
    if (wizardActive) {
        ConnectWizard(
            initialServer = prefs.getString("server_addr", "") ?: "",
            initialPassword = prefs.getString("password", "") ?: "",
            connected = state.connected,
            awaitingTotp = state.connectStatusIsAwaitingTotp,
            connectStatusIsError = state.connectStatusIsError,
            connectStatusHeadline = state.connectStatusHeadline,
            connectStatusAction = state.connectStatusAction,
            stationNotices = state.stationNotices,
            canConnect = state.canConnect,
            onConnect = { server, pw ->
                prefs.edit().putString("server_addr", server).putString("password", pw).apply()
                viewModel.connect(server, pw)
            },
            onSendTotp = { code -> viewModel.sendTotpCode(code) },
            onDisconnect = { viewModel.disconnect() },
            onSkip = { wizardActive = false },
            onFinished = { server, pw ->
                prefs.edit().putString("server_addr", server).putString("password", pw).apply()
                WizardPrefs.markSuccessful(context)
                wizardActive = false
            },
        )
        return
    }

    // Volume-up button as PTT (BT remote)
    val activity = context as? com.sdrremote.MainActivity
    val volumePttEnabled = prefs.getBoolean("volume_ptt", false)
    LaunchedEffect(volumePttEnabled) { activity?.volumePttEnabled = volumePttEnabled }
    // Phone's own volume buttons as PTT (separate opt-in; never Bluetooth volume)
    val volumeKeysPttEnabled = prefs.getBoolean("volume_keys_ptt", false)
    LaunchedEffect(volumeKeysPttEnabled) { activity?.volumeKeysPttEnabled = volumeKeysPttEnabled }

    // The Bluetooth PTT button. The controller belongs to the ViewModel, so it
    // outlives this screen and the settings dialog; what happens here is the
    // reading and the reconnect on start.
    val blePtt = viewModel.blePtt
    val bleStatus by (blePtt?.status
        ?: MutableStateFlow(com.sdrremote.service.BlePttController.Status.Off))
        .collectAsStateWithLifecycle()
    val bleFound by (blePtt?.found ?: MutableStateFlow(emptyList<com.sdrremote.service.BlePttController.Found>()))
        .collectAsStateWithLifecycle()
    // The push-to-talk / toggle setting is read once and applied once, in the
    // shared rule. It used to be read here a second time and pushed into the
    // Bluetooth gate, which kept its own idea of being latched on - and that
    // idea went out of step the moment a transmission was stopped any other way.

    LaunchedEffect(Unit) {
        // Connect on start when it was switched on and a button was chosen.
        // After that the controller re-arms itself when the link drops, and
        // settings has a button for a manual reconnect.
        val address = prefs.getString("ble_ptt_address", "") ?: ""
        if (prefs.getBoolean("ble_ptt", false) && address.isNotBlank()) {
            blePtt?.connect(address)
        }
    }
    val volumeUpHeld by (activity?.volumeUpHeld ?: MutableStateFlow(false)).collectAsStateWithLifecycle()
    val lastKeyEvent by (activity?.lastKeyEvent ?: MutableStateFlow("")).collectAsStateWithLifecycle()

    // Volume state - loaded from SharedPreferences, persists across restarts
    val rxVolumeState = rememberSaveable { mutableFloatStateOf(LocalAudioPrefs.rxVolume(prefs)) }
    val localVolumeState = rememberSaveable { mutableFloatStateOf(LocalAudioPrefs.localVolume(prefs)) }
    // Switching between Thetis and a Yaesu switches which level this slider holds, so
    // it has to reload - otherwise it shows the other one's value and the first touch
    // sets the wrong level.
    LaunchedEffect(yaesuActive) {
        localVolumeState.floatValue = if (yaesuActive) {
            LocalAudioPrefs.yaesuVolume(prefs)
        } else {
            LocalAudioPrefs.localVolume(prefs)
        }
    }
    val txGainState = rememberSaveable { mutableFloatStateOf(LocalAudioPrefs.txGain(prefs)) }

    // AGC state - loaded from SharedPreferences, persists across restarts
    var agcEnabled by rememberSaveable { mutableStateOf(LocalAudioPrefs.agcEnabled(prefs)) }

    // Sync RX volume slider with Thetis value (server broadcasts ZZLA)
    // Skip in Yaesu mode to prevent Thetis audio from re-activating
    // What Thetis says the volume is, or null while that is not known or in
    // Yaesu mode (not followed there, as before): the change below, and the
    // slider after a release.
    // Known once the server has said it, 0 % included: a 0 is a volume.
    val serverRxAfGain = state.rxAfGain
    val serverRxVolume: Float? = if (state.rxVolumeSynced && !yaesuActive) serverRxAfGain / 100f else null
    LaunchedEffect(serverRxAfGain, state.rxVolumeSynced) {
        if (serverRxVolume != null) {
            rxVolumeState.floatValue = serverRxVolume
            viewModel.setRxVolume(serverRxVolume)
        }
    }

    // Spectrum state
    var spectrumEnabled by rememberSaveable { mutableStateOf(prefs.getBoolean("spectrum_enabled", false)) }
    // The live buffer view under its own button, remembered like the spectrum's.
    var bufferViewShown by rememberSaveable { mutableStateOf(prefs.getBoolean("buffer_view_shown", false)) }
    // RX1's view lives in the ViewModel, where the panels' knobs set it too.
    val spectrumZoomState = viewModel.spectrumZoomState
    val spectrumPanState = viewModel.spectrumPanState
    val spectrumRefState = viewModel.spectrumRefState
    val spectrumRangeState = viewModel.spectrumRangeState
    val waterfallContrastState = viewModel.waterfallContrastState
    val allowZoomBelow2xState = viewModel.allowZoomBelow2xState
    // S-meter source: 0=Sig, 1=Avg (default), 2=MaxBin. Same choice for RX1+RX2.
    val smeterSourceState = rememberSaveable { mutableStateOf(prefs.getInt("smeter_source", 1)) }
    val waterfallRingBuffer = remember { com.sdrremote.ui.components.WaterfallRingBuffer(100) }

    // TL2-1 ctun auto-recenter: push the allow_zoom_below_2x state to the server on
    // every (re)connect. The server enforces the strictest setting across all clients
    // (while any client has the box unticked, the server clamps the zoom minimum to
    // 2x for everyone).
    LaunchedEffect(state.connected) {
        if (state.connected) {
            viewModel.setControl(0x63, if (allowZoomBelow2xState.value) 1 else 0)
            // Push S-meter source subscription too - server's per-client session
            // resets to default 0x22 (Avg) on every new session, so we restore
            // the user's saved choice after auth completes.
            val mask = when (smeterSourceState.value) {
                0 -> 0x11
                1 -> 0x22
                2 -> 0x44
                else -> 0x22
            }
            viewModel.setControl(0x64, mask)
        }
    }

    // Push waterfall rows even when WaterfallView is off-screen
    LaunchedEffect(state.fullSpectrumSequence) {
        if (state.fullSpectrumBins.isNotEmpty() || state.spectrumBins.isNotEmpty()) {
            waterfallRingBuffer.push(
                state.fullSpectrumBins, state.fullSpectrumCenterHz.toInt(),
                state.fullSpectrumSpanHz.toInt(), state.fullSpectrumSequence,
                state.spectrumBins, state.spectrumCenterHz.toInt(),
                state.spectrumSpanHz.toInt(),
            )
        }
    }

    // Auto ref level
    var autoRefEnabled by viewModel.autoRefEnabledState
    var autoRefValue by remember { mutableFloatStateOf(spectrumRefState.floatValue) }
    var autoRefFrames by remember { mutableIntStateOf(0) }
    var autoRefInitialized by remember { mutableStateOf(false) }

    // The spectrum keeps its receive settings while transmitting; its automatic
    // reference pauses on the engine's `autoRefPaused` and carries on from its last
    // receive value afterwards (build 176).

    // Per-band WF contrast tracking
    var currentBand by remember { mutableStateOf<String?>(null) }

    // Auto ref level calculation - runs on each new spectrum frame
    val spectrumSeq = state.spectrumSequence
    LaunchedEffect(spectrumSeq) {
        if (!autoRefEnabled || state.autoRefPaused) return@LaunchedEffect
        val bins = state.spectrumBins
        if (bins.isEmpty()) return@LaunchedEffect
        val spanHz = state.spectrumSpanHz
        if (spanHz == 0L) return@LaunchedEffect

        val numBins = bins.size.toFloat()
        val hzPerBin = spanHz.toDouble() / numBins.toDouble()
        val startHz = state.spectrumCenterHz.toDouble() - spanHz.toDouble() / 2.0
        val filterLoHz = state.frequencyHz.toDouble() + state.filterLowHz.toDouble()
        val filterHiHz = state.frequencyHz.toDouble() + state.filterHighHz.toDouble()
        val filterLoBin = ((filterLoHz - startHz) / hzPerBin).toInt()
        val filterHiBin = ((filterHiHz - startHz) / hzPerBin).toInt()

        var sumDb = 0.0
        var count = 0
        for (i in bins.indices) {
            if (i in filterLoBin..filterHiBin) continue
            val db = SERVER_FLOOR_DB.toDouble() + (bins[i].toInt().toDouble() / 255.0) * SERVER_RANGE_DB.toDouble()
            sumDb += db
            count++
        }
        if (count > 0) {
            val avgDb = sumDb / count
            val target = (avgDb + spectrumRangeState.floatValue - 5.0).toFloat()
            if (!autoRefInitialized) {
                autoRefValue = target
                autoRefInitialized = true
            } else {
                val alpha = if (autoRefFrames < 45) 0.10f else 0.002f
                autoRefValue = alpha * target + (1f - alpha) * autoRefValue
            }
            spectrumRefState.floatValue = autoRefValue
            autoRefFrames++
        }
    }

    // Per-band WF contrast tracking - runs on frequency change
    val freqHz = state.frequencyHz
    LaunchedEffect(freqHz) {
        // The one band table of the desktop and the server (`band_plan`).
        val newBand = uniffi.sdr_remote.bandOf(freqHz.toULong())
        if (newBand != currentBand) {
            // Save current contrast for old band
            currentBand?.let { old ->
                prefs.edit().putFloat("wf_contrast_$old", waterfallContrastState.floatValue).apply()
            }
            // Load contrast for new band
            newBand?.let { nb ->
                val savedContrast = prefs.getFloat("wf_contrast_$nb", 1f)
                waterfallContrastState.floatValue = savedContrast
            }
            // Reset auto-ref to fast convergence
            if (autoRefEnabled) {
                autoRefFrames = 0
                autoRefInitialized = false
            }
            currentBand = newBand
        }
    }

    // Pending frequency: prevents VFO marker bounce during frequency changes.
    // While pending, VFO marker is pinned at spectrum center.
    var pendingFreq by remember { mutableLongStateOf(0L) }

    // Clear pending when spectrum center or VFO catches up to the new frequency
    // (During CTUN, spectrum center stays fixed but VFO changes - check both)
    val specCenterHz = state.spectrumCenterHz
    val currentVfoHz = state.frequencyHz
    LaunchedEffect(specCenterHz, currentVfoHz, pendingFreq) {
        if (pendingFreq > 0) {
            val deltaCenter = if (specCenterHz > 0) abs(specCenterHz - pendingFreq) else Long.MAX_VALUE
            val deltaVfo = if (currentVfoHz > 0) abs(currentVfoHz - pendingFreq) else Long.MAX_VALUE
            if (deltaCenter < 500 || deltaVfo < 500) {
                pendingFreq = 0L
            }
        }
    }

    // Send the SERVER-side state to the engine whenever the connection becomes
    // active. The master volume and the mic gain used to be re-sent here as well;
    // they are engine-local and already went out at app start, and re-sending them
    // on a second trigger is the duplication this project keeps paying for. The
    // spectrum below is a subscription and genuinely does belong per session.
    val connected = state.connected
    LaunchedEffect(connected) {
        if (connected) {
            if (spectrumEnabled) {
                viewModel.enableSpectrum(true)
                viewModel.setSpectrumFps(5)
                // Without max_bins the server falls back to its (much higher) default ->
                // huge spectrum data rate on connect. Sets the same limit as the
                // spectrum toggle (2048) so the rate is right straight away.
                viewModel.setSpectrumMaxBins(2048)
                viewModel.setSpectrumZoom(spectrumZoomState.floatValue)
                viewModel.setSpectrumPan(spectrumPanState.floatValue)
            }
        }
    }

    // Track DDC span for dynamic zoom calculation
    var lastFullSpanHz by remember { mutableLongStateOf(0L) }

    // Reset zoom when Thetis comes online (power OFF->ON)
    val powerOn = state.powerOn
    LaunchedEffect(powerOn) {
        if (powerOn) {
            lastFullSpanHz = 0L // Reset so first spectrum packet triggers zoom
            spectrumPanState.floatValue = 0f
            prefs.edit().putFloat("spectrum_pan", 0f).apply()
            viewModel.setSpectrumPan(0f)
        }
    }

    // Dynamic zoom: when DDC span becomes known, scale zoom proportionally
    val fullSpanHz = state.fullSpectrumSpanHz
    LaunchedEffect(fullSpanHz) {
        if (fullSpanHz > 0 && lastFullSpanHz == 0L) {
            val defaultZoom = (fullSpanHz.toFloat() / 48000f).coerceIn(1f, 1024f)
            spectrumZoomState.floatValue = defaultZoom
            spectrumPanState.floatValue = 0f
            prefs.edit().putFloat("spectrum_zoom", defaultZoom).putFloat("spectrum_pan", 0f).apply()
            viewModel.setSpectrumZoom(defaultZoom)
            viewModel.setSpectrumPan(0f)
        }
        lastFullSpanHz = fullSpanHz
    }

    var showSettings by remember { mutableStateOf(false) }
    var showAbout by remember { mutableStateOf(false) }

    // MIDI controller
    val midi = remember { com.sdrremote.service.MidiController(context) }
    var midiPorts by remember { mutableStateOf(midi.listDevices()) }
    var showMidiSettings by remember { mutableStateOf(false) }

    // Load saved MIDI mappings and auto-connect
    LaunchedEffect(Unit) {
        midi.loadMappings()
        midi.autoConnect()
    }

    // Process MIDI events
    val midiEvent by midi.event.collectAsStateWithLifecycle()
    LaunchedEffect(midiEvent) {
        val ev = midiEvent ?: return@LaunchedEffect
        when (ev) {
            is com.sdrremote.service.MidiEvent.ButtonEvent -> {
                val pressed = ev.velocity > 0
                when (ev.action) {
                    // A MIDI button is a momentary contact, so it always
                    // latches - the shared rule knows that and decides it. The
                    // lamp follows the state afterwards, not the press: it used
                    // to follow a flag this screen kept, which is why it stayed
                    // lit after an exit had already stopped the transmitter.
                    com.sdrremote.service.MidiAction.Ptt -> if (pressed) {
                        viewModel.pttDown(uniffi.sdr_remote.PttSource.MIDI)
                    }
                    com.sdrremote.service.MidiAction.NrToggle -> if (pressed) {
                        viewModel.setControl(0x04, state.nrNext)
                    }
                    com.sdrremote.service.MidiAction.AnfToggle -> if (pressed) {
                        viewModel.setControl(0x05, if (state.anfOn) 0 else 1)
                    }
                    com.sdrremote.service.MidiAction.PowerToggle -> if (pressed) {
                        viewModel.setControl(0x02, if (state.powerOn) 0 else 1)
                    }
                    com.sdrremote.service.MidiAction.MicAgcToggle -> if (pressed) {
                        viewModel.setAgcEnabled(!state.agcEnabled)
                    }
                    else -> {}
                }
            }
            is com.sdrremote.service.MidiEvent.SliderEvent -> {
                val frac = ev.value.toFloat() / 127f
                when (ev.action) {
                    com.sdrremote.service.MidiAction.MasterVolume -> {
                        rxVolumeState.floatValue = frac
                        viewModel.setRxVolume(frac)
                    }
                    com.sdrremote.service.MidiAction.TxGain -> {
                        val gain = uniffi.sdr_remote.txGainFromFraction(frac)
                        txGainState.floatValue = gain
                        viewModel.setTxGain(gain)
                    }
                    com.sdrremote.service.MidiAction.Drive -> {
                        viewModel.setControl(0x06, (frac * 100).toInt())
                    }
                    else -> {}
                }
            }
            is com.sdrremote.service.MidiEvent.LearnEvent -> { /* handled in settings dialog */ }
        }
    }

    // The lamp follows the state, whatever changed it - a press, a refusal, a
    // dropped link, the screen going off. It used to be switched next to each
    // of those in turn, and the ones nobody thought of left it lit.
    LaunchedEffect(state.transmitting) {
        midi.sendLed(com.sdrremote.service.MidiAction.Ptt, state.transmitting)
    }

    // Stable callbacks - same lambda reference across recompositions.
    val onRxVolumeChange: (Float) -> Unit = remember {
        { v ->
            rxVolumeState.floatValue = v
            viewModel.setRxVolume(v)
            LocalAudioPrefs.setRxVolume(prefs, v)
        }
    }
    // One slider, two meanings: in Yaesu mode it is the Yaesu level, otherwise the
    // Thetis level. They are stored under their OWN key. Both used to land in
    // "local_volume", so adjusting the Yaesu overwrote the remembered Thetis level -
    // after which Thetis came back at a level neither the slider nor the preference
    // agreed with.
    val onLocalVolumeChange: (Float) -> Unit = remember {
        { v ->
            localVolumeState.floatValue = v
            // The same question the transmitter, the EQ and the volume path ask.
            // This read the raw switch, so without a Thetis the slider was routed to
            // a Thetis path that the view model had just stopped pushing - and moving
            // it did nothing at all. Fourth reader of one condition; it reads the
            // function now, like the other three.
            if (viewModel.yaesuIsTheOperatingRadio()) {
                viewModel.yaesuVolumeSel(v) // the selected radio (not always radio 1)
                LocalAudioPrefs.setYaesuVolume(prefs, v)
            } else {
                viewModel.setLocalVolume(v)
                LocalAudioPrefs.setLocalVolume(prefs, v)
            }
        }
    }
    val onTxGainChange: (Float) -> Unit = remember {
        { v ->
            txGainState.floatValue = v
            viewModel.setTxGain(v)
            LocalAudioPrefs.setTxGain(prefs, v)
        }
    }
    val onControl: (Int, Int) -> Unit = remember {
        { id, value -> viewModel.setControl(id, value) }
    }

    // Display VFO: pin at spectrum center while frequency change is pending
    val displayVfo = if (pendingFreq > 0L && state.spectrumCenterHz > 0) {
        state.spectrumCenterHz
    } else {
        state.frequencyHz
    }

    if (showSettings) {
        val routing = viewModel.audioRouting
        SettingsDialog(
            connected = state.connected,
            routeInUse = state.route,
            pathInUse = state.pathName,
            headsetActive = routing.headsetActive,
            headsetName = routing.headsetName,
            audioMode = routing.forceMode.ordinal,
            onAudioModeChange = { viewModel.setAudioMode(com.sdrremote.service.AudioRouting.Mode.entries[it]) },
            txProfileNames = state.txProfileNames,
            smeterSource = smeterSourceState.value,
            onSmeterSourceChange = { src ->
                smeterSourceState.value = src
                prefs.edit().putInt("smeter_source", src).apply()
                val mask = when (src) {
                    0 -> 0x11
                    1 -> 0x22
                    2 -> 0x44
                    else -> 0x22
                }
                viewModel.setControl(0x64, mask)
            },
            bleStatus = bleStatus,
            bleDevices = bleFound.map { Triple(it.address, it.name, it.rssi) },
            onBlePttEnabled = { on ->
                if (on) {
                    val address = prefs.getString("ble_ptt_address", "") ?: ""
                    if (address.isNotBlank()) blePtt?.connect(address)
                } else {
                    blePtt?.disconnect()
                }
            },
            onBleStartScan = { blePtt?.startScan() },
            onBleStopScan = {
                blePtt?.stopScan()
                // Scanning let go of the button on purpose, so leaving the
                // picker takes it back - unless a button was just picked, which
                // is already a connection and would be torn down by a second
                // one. The status says which of the two happened.
                val idle = blePtt?.status?.value == com.sdrremote.service.BlePttController.Status.Off
                val address = prefs.getString("ble_ptt_address", "") ?: ""
                if (idle && prefs.getBoolean("ble_ptt", false) && address.isNotBlank()) {
                    blePtt?.connect(address)
                }
            },
            onBlePick = { address -> blePtt?.connect(address) },
            panelFileStatus = panelFileStatus,
            onImportPanelFile = { uri -> viewModel.importPanelFile(uri) },
            panelIconStatus = panelIconStatus,
            onImportPanelIcons = { uri -> viewModel.importPanelIcons(uri) },
            panelEncoderSteps = viewModel.panelEncoderSteps,
            panelEncoderHz = panelEncoderHz,
            onPanelEncoderStep = { hz -> viewModel.setPanelEncoderStep(hz) },
            onBleReconnect = {
                val address = prefs.getString("ble_ptt_address", "") ?: ""
                if (address.isNotBlank()) blePtt?.connect(address)
            },
            dxSpotsEnabled = state.dxSpotsEnabled,
            dxClusterAvailable = state.dxClusterAvailable,
            rogerThetisPresent = state.thetisConfigured,
            radioSoftwareName = state.radioSoftwareName,
            rogerRadio1Present = state.yaesu.yaesuConnected,
            rogerRadio2Present = state.yaesu.yaesu2Connected,
            radio1Label = state.yaesu.yaesuLabel,
            radio2Label = state.yaesu.yaesu2Label,
            onDxSpotsEnabledChange = { viewModel.setDxSpotsEnabled(it) },
            onRogerChange = { f, v, ms, fm, t, r1, r2 ->
                viewModel.setRogerBeep(f, v, ms, fm, t, r1, r2)
            },
            developerMode = developerMode,
            onDeveloperMode = { viewModel.switchDeveloperMode(it) },
            onReboot = { viewModel.serverReboot() },
            onShutdown = { viewModel.serverShutdown() },
            onDismiss = { showSettings = false },
        )
    }

    if (showAbout) {
        AlertDialog(
            onDismissRequest = { showAbout = false },
            title = { Text(stringResource(R.string.main_about_title)) },
            text = {
                Column(modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
                    Text("ThetisLink", fontSize = 20.sp, fontWeight = FontWeight.Bold, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center)
                    // version() is version_string(), the same text the server is
                    // compared against. The Gradle versionName carries no build
                    // number and said something shorter about the same binary.
                    Text("v${version()}", fontSize = 14.sp, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center)
                    if (developerMode) {
                        Text(
                            "DEV",
                            color = com.sdrremote.prefs.DeveloperMode.COLOUR,
                            fontWeight = FontWeight.Bold,
                            fontSize = 13.sp,
                            modifier = Modifier.fillMaxWidth(),
                            textAlign = TextAlign.Center,
                        )
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(stringResource(R.string.main_about_subtitle), fontSize = 13.sp, modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center)
                    Spacer(Modifier.height(10.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_author), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    Text("Chiron van der Burgt, PA3GHM", fontSize = 12.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_thanks), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    Text("Richie (ramdor): Thetis SDR, TCI extensions", fontSize = 12.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_protocols), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    Text("TCI: Expert Electronics / Thetis", fontSize = 11.sp)
                    Text("DX Spider: DX cluster", fontSize = 11.sp)
                    Text("ThetisLink Relay: WS + UDP (internet remote)", fontSize = 11.sp)
                    Text("ThetisLink Chat: optional service beside a relay", fontSize = 11.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_hardware), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    for ((dev, iface) in listOf(
                        "Any radio Thetis drives" to "TCI",
                        "Yaesu FT-991A" to "Serial + USB Audio",
                        "Yaesu FTX-1" to "Serial + USB Audio",
                        "RF2K-S PA" to "HTTP",
                        "SPE Expert 1.3K-FA" to "Serial",
                        "JC-4s / JC-3s Tuner" to "MCP2221A (USB)",
                        "UltraBeam RCU-06" to "Serial",
                        "Amplitec 6/2" to "Serial",
                        "EA7HG Rotor" to "UDP",
                        "PstRotator (rotors)" to "XML over UDP",
                        "Yaesu G-1000DXC Rotor" to "MCP2221A (USB)",
                        "Morse paddle / straight key" to "MCP2221A USB-HID (desktop)",
                        "YPC21 / PTT-Z01 PTT button" to "BLE",
                        "ZL-01 shutter button" to "Bluetooth touch",
                    )) {
                        Row(modifier = Modifier.fillMaxWidth()) {
                            Text(dev, fontSize = 11.sp, modifier = Modifier.weight(0.55f))
                            Text(iface, fontSize = 11.sp, color = Color.Gray, modifier = Modifier.weight(0.45f))
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_libraries), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    for ((lib, purpose) in listOf(
                        "tokio" to "Async runtime",
                        "egui" to "Desktop GUI",
                        "cpal / Oboe" to "Audio I/O",
                        "audiopus" to "Opus codec",
                        "rubato" to "Resampling",
                        "rustfft" to "FFT spectrum",
                        "quinn" to "QUIC connection",
                        "rustls" to "TLS 1.3 under QUIC and for wss",
                        "UniFFI" to "Rust-Kotlin bridge",
                        "Jetpack Compose" to "Android UI",
                    )) {
                        Row(modifier = Modifier.fillMaxWidth()) {
                            Text(lib, fontSize = 11.sp, modifier = Modifier.weight(0.45f))
                            Text(purpose, fontSize = 11.sp, color = Color.Gray, modifier = Modifier.weight(0.55f))
                        }
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(stringResource(R.string.main_about_license_header), fontWeight = FontWeight.Bold, fontSize = 13.sp)
                    Text("GPL-2.0-or-later (see LICENSE)", fontSize = 11.sp)
                    Text("Copyright (c) 2025-2026 Chiron van der Burgt", fontSize = 11.sp)
                    Text("Source: github.com/cjenschede/ThetisLink", fontSize = 11.sp)
                    Text("Based on the Thetis SDR lineage (see ATTRIBUTION.md)", fontSize = 11.sp)
                    Text("Third-party licenses & SBOM: see NOTICE.md, THIRD-PARTY-LICENSES.html", fontSize = 11.sp)
                }
            },
            confirmButton = {
                TextButton(onClick = { showAbout = false }) { Text(stringResource(R.string.common_close)) }
            }
        )
    }

    if (showMidiSettings) {
        com.sdrremote.ui.components.MidiSettingsDialog(
            midi = midi,
            onDismiss = { showMidiSettings = false },
        )
    }

    // Tuner stale-detection is handled SERVER-side per Amplitec position now;
    // the previously-tracked `tunerTuneFreq` here only updated on TUNING->
    // DONE_OK transitions and so kept comparing against the wrong tuner's
    // freq across an Amplitec switch. The button colour below reads the
    // server-broadcast tunerState directly.

    // The tabs live in the ViewModel, where the panels' window keys set them too.
    var showDevices by viewModel.showDevicesState
    var showChat by viewModel.showChatState
    var deviceSubTab by viewModel.deviceSubTabState

    // The chat lives on the relay, so a station without one has no chat at all -
    // and most stations will not have one. The tab is therefore only offered to
    // stations that go through a relay; an unexplained dead control is worse
    // than no control, and on a phone it would cost a third of the tab row for
    // something that can never answer. A relay that turns out to carry no chat
    // is a different case: the tab stays, and the screen behind it says why it
    // is empty (2026-08-17).
    //
    // Read on every recomposition rather than remembered: the relay is
    // configured elsewhere in this app, and a tab that only appears after a
    // restart would look like it does not work.

    // The chat, on its own flow and its own clock (see the ViewModel): asked for
    // once a second rather than with the radio's 30 fps, because it is the least
    // important thing on this screen and must stay that way.
    val chat by viewModel.chatState.collectAsStateWithLifecycle()
    // Told which screen is showing, so it polls briskly while it is read and
    // sparingly while it is not - which is what keeps the unread badge honest.
    LaunchedEffect(showChat) { viewModel.setChatScreenOpen(showChat) }
    // Looked at: the chat showing while the app is in front. Off as soon as it
    // goes to the background, so an open chat in a pocket reads nothing.
    val chatLifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(showChat, chatLifecycle) {
        chatLifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            viewModel.setChatLookedAt(showChat)
            try {
                kotlinx.coroutines.awaitCancellation()
            } finally {
                viewModel.setChatLookedAt(false)
            }
        }
    }

    // Auto-switch to Devices when Yaesu is activated
    LaunchedEffect(yaesuActive) {
        if (yaesuActive) { showDevices = true; showChat = false }
    }

    // The chat screen stays reachable without a relay: it is where it explains
    // that the chat runs on one, and how to get to one. Kicking the operator out
    // of it the moment the relay is off would take away the explanation along
    // with the chat (2026-08-20).

    // Data saving: subscribe to the Yaesu radios only while the Yaesu window is open
    // (devices screen visible and Yaesu tab (id 6) selected). Outside this window
    // only an actively listened radio stays subscribed (see ViewModel.updateYaesuSubscriptions).
    val yaesuWindowOpen = showDevices && !showChat && deviceSubTab == YAESU_DEVICE_TAB
    LaunchedEffect(yaesuWindowOpen) {
        viewModel.setYaesuWindowOpen(yaesuWindowOpen)
    }

    // Spectrum 30 s screen grace.
    // Desired state, keyed on showDevices + yaesuActive + connected (the reconnect
    // edge) so that a window change, the Yaesu toggle and a reconnect re-apply the
    // right spectrum state (which prevents a stale spectrum subscription):
    //  - Yaesu active            -> the ENGINE decides, after its grace period.
    //    It used to be "spectrum off, no grace" right here, which is half of
    //    a reported fault: the audio never stopped and the spectrum stopped at
    //    once. Removing the send in setYaesuActive was not enough - this block
    //    sends it too, and it still won.
    //  - on the main screen      -> spectrum on (+ FPS restore).
    //  - main screen left >30 s  -> spectrum off; back within 30 s cancels the effect.
    // The chat screen counts as "left the main screen" here: no spectrum is drawn
    // there, so the grace should run as it does for the devices screen.
    val radioScreenVisible = !showDevices && !showChat
    LaunchedEffect(radioScreenVisible, yaesuActive, connected, spectrumEnabled) {
        if (!connected) return@LaunchedEffect
        when {
            // Only stream spectrum when the user has it switched on as well; the grace adds
            // data saving on top of that when screens change. Without this gate spectrum ran
            // from connect (with the toggle off) -> a high data rate.
            !spectrumEnabled -> viewModel.setSpectrumActive(false)
            radioScreenVisible -> {
                android.util.Log.i("MainScreen", "grace cancelled -> spectrum on")
                viewModel.setSpectrumActive(true)
            }
            else -> {
                android.util.Log.i("MainScreen", "grace: armed 30s")
                delay(30_000)
                android.util.Log.i("MainScreen", "grace expired -> spectrum off")
                viewModel.setSpectrumActive(false)
            }
        }
    }

    Surface(
        modifier = Modifier.fillMaxSize(),
        color = MaterialTheme.colorScheme.background,
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            // Scrollable content
            LazyColumn(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp)
                    .padding(top = 12.dp),
            ) {
                // The one warning that has to be seen wherever you are: a PA that
                // may be amplifying out of reach while the drive went up. It stays
                // until the server can reach the PA again.
                if (state.paDriveWarning) { item {
                    Text(
                        stringResource(R.string.dev_pa_drive_warning),
                        color = Color(0xFFFF5050),
                        fontWeight = FontWeight.Bold,
                        modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp),
                    )
                } }

                item {
                    Column(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            if (state.rf2kActive && state.rf2kErrorState != 0) {
                                Button(
                                    onClick = { viewModel.rf2kErrorReset() },
                                    colors = ButtonDefaults.buttonColors(containerColor = Color(0xFFC62828)),
                                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                                    modifier = Modifier.padding(bottom = 4.dp),
                                ) {
                                    Text(
                                        stringResource(R.string.main_rf2ks_reset),
                                        color = Color.White,
                                        fontWeight = FontWeight.Bold,
                                        fontSize = 14.sp,
                                    )
                                }
                            } else {
                                Text(
                                    text = "ThetisLink v${version()}",
                                    fontSize = 16.sp,
                                    maxLines = 1,
                                    color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.6f),
                                )
                            }
                            if (showDevices || yaesuActive) {
                                TextButton(
                                    onClick = { showSettings = true },
                                    contentPadding = PaddingValues(horizontal = 0.dp, vertical = 0.dp),
                                    modifier = Modifier.padding(top = 2.dp),
                                ) {
                                    Icon(Icons.Default.Settings, contentDescription = null)
                                    Spacer(Modifier.width(4.dp))
                                    Text(stringResource(R.string.main_settings), fontSize = 12.sp)
                                }
                            }
                        }
                    }
                        // The tabs get their own line. Three of them no longer fit
                        // beside the version line on a phone: squeezed in there,
                        // the version wrapped one letter per line (seen on a
                        // 1080-wide screen the moment the third tab appeared).
                        // Three, always. The chat tab used to appear only with a
                        // relay configured - the same rule the desktop dropped on
                        // 2026-08-20, and for the same reason: with the window
                        // explaining what the chat is and how to reach one, the
                        // tab is the way in rather than a dead end.
                        val tabCount = 3
                        SingleChoiceSegmentedButtonRow(
                            modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
                        ) {
                            SegmentedButton(
                                selected = !showDevices && !showChat,
                                onClick = { showDevices = false; showChat = false },
                                shape = SegmentedButtonDefaults.itemShape(index = 0, count = tabCount),
                            ) { Text(stringResource(R.string.main_radio), fontSize = 12.sp) }
                            SegmentedButton(
                                selected = showDevices && !showChat,
                                onClick = { showDevices = true; showChat = false },
                                shape = SegmentedButtonDefaults.itemShape(index = 1, count = tabCount),
                            ) { Text(stringResource(R.string.main_devices), fontSize = 12.sp) }
                            run {
                                SegmentedButton(
                                    selected = showChat,
                                    onClick = { showChat = true },
                                    shape = SegmentedButtonDefaults.itemShape(index = 2, count = tabCount),
                                ) {
                                    // The number is the point of the tab: without it
                                    // nobody opens a chat to find out whether anything
                                    // was said.
                                    Text(
                                        if (chat.unread > 0) {
                                            stringResource(R.string.main_chat) + " (" + chat.unread + ")"
                                        } else {
                                            stringResource(R.string.main_chat)
                                        },
                                        fontSize = 12.sp,
                                    )
                                }
                            }
                        }
                    }
                }

                if (showChat) {
                    item {
                        ChatScreen(
                            state = chat,
                            onConsent = { viewModel.chatConsent(it) },
                            onSend = { body, replyTo -> viewModel.chatSend(body, replyTo) },
                            onEdit = { id, body -> viewModel.chatEdit(id, body) },
                            onLeave = { viewModel.chatLeave(it) },
                            onReport = { note, attachment, attachServer ->
                                viewModel.chatReport(note, attachment, attachServer)
                            },
                            requestServerReport = { viewModel.chatRequestServerReport() },
                            serverReport = { viewModel.chatServerReport() },
                            reportMissing = { viewModel.chatReportMissing(it) },
                            onDismissAnswer = { viewModel.chatDismissAnswer(it) },
                            buildAttachment = { viewModel.chatBuildAttachment() },
                        )
                    }
                } else if (showDevices) {
                    // The station notices above the device tabs too: here the
                    // Amplitec is switched, and an RX-only position without the
                    // fork must be said where it happens (build 216).
                    if (state.stationNotices.isNotEmpty()) {
                        item { StationNoticeLines(state.stationNotices) }
                    }
                    item {
                        ExternalDevicesScreen(
                            state = state,
                            onSetSwitchA = { viewModel.setAmplitecSwitchA(it) },
                            onSetSwitchB = { viewModel.setAmplitecSwitchB(it) },
                            onSpeOperate = { viewModel.speOperate() },
                            onSpeTune = { viewModel.speTune() },
                            onSpeAntenna = { viewModel.speAntenna() },
                            onSpeInput = { viewModel.speInput() },
                            onSpePower = { viewModel.spePower() },
                            onSpeOff = { viewModel.speOff() },
                            onSpePowerOn = { viewModel.spePowerOn() },
                            onSpeDriveDown = { viewModel.speDriveDown() },
                            onSpeDriveUp = { viewModel.speDriveUp() },
                            onTunerTune = { viewModel.tunerTune() },
                            onTunerAbort = { viewModel.tunerAbort() },
                            onTunerSetting = { slot, setting, value -> viewModel.setTunerSetting(slot, setting, value) },
                            onRf2kOperate = { viewModel.rf2kOperate(it) },
                            onRf2kTune = { viewModel.rf2kTune() },
                            onRf2kAnt1 = { viewModel.rf2kAnt1() },
                            onRf2kAnt2 = { viewModel.rf2kAnt2() },
                            onRf2kAnt3 = { viewModel.rf2kAnt3() },
                            onRf2kAnt4 = { viewModel.rf2kAnt4() },
                            onRf2kAntExt = { viewModel.rf2kAntExt() },
                            onRf2kErrorReset = { viewModel.rf2kErrorReset() },
                            onRf2kClose = { viewModel.rf2kClose() },
                            onRf2kDriveUp = { viewModel.rf2kDriveUp() },
                            onRf2kDriveDown = { viewModel.rf2kDriveDown() },
                            onRf2kTunerMode = { viewModel.rf2kTunerMode(it) },
                            onRf2kTunerBypass = { viewModel.rf2kTunerBypass(it) },
                            onRf2kTunerReset = { viewModel.rf2kTunerReset() },
                            onRf2kTunerStore = { viewModel.rf2kTunerStore() },
                            onRf2kTunerLUp = { viewModel.rf2kTunerLUp() },
                            onRf2kTunerLDown = { viewModel.rf2kTunerLDown() },
                            onRf2kTunerCUp = { viewModel.rf2kTunerCUp() },
                            onRf2kTunerCDown = { viewModel.rf2kTunerCDown() },
                            onRf2kTunerK = { viewModel.rf2kTunerK() },
                            onUbRetract = { viewModel.ubRetract() },
                            onUbSetFrequency = { khz, dir -> viewModel.ubSetFrequency(khz, dir) },
                            onUbReadElements = { viewModel.ubReadElements() },
                            onRotorGoTo = { angleX10 -> viewModel.rotorGoTo(angleX10) },
                            onRotorStop = { viewModel.rotorStop() },
                            onRotorCw = { viewModel.rotorCw() },
                            onRotorCcw = { viewModel.rotorCcw() },
                            onYaesuEnable = { viewModel.setYaesuActive(it) },
                            onYaesuPowerOnOff = { viewModel.yaesuPowerOnOffSel(it) },
                            onYaesuPtt = { viewModel.yaesuPttSel(it) },
                            onYaesuVolume = { viewModel.yaesuVolumeSel(it) },
                            onYaesuSelectVfo = { viewModel.yaesuSelectVfoSel(it) },
                            onYaesuMode = { viewModel.yaesuModeSel(it) },
                            onYaesuButton = { viewModel.yaesuButtonSel(it) },
                            onYaesuRecallMemory = { viewModel.yaesuRecallMemorySel(it) },
                            onYaesuControl = { id, value -> viewModel.yaesuSetControlSel(id, value) },
                            onYaesuFreq = { viewModel.yaesuFreqSel(it) },
                            onYaesuEqBand = { band, gain -> viewModel.yaesuEqBandSel(band, gain) },
                            onYaesuEqEnabled = { viewModel.yaesuEqEnabledSel(it) },
                            onYaesuCompressor = { viewModel.yaesuCompressor(it) },
                            onYaesuTxAgc = { viewModel.yaesuTxAgc(it) },
                            onYaesuTxGain = { viewModel.yaesuTxGainSel(it) },
                            onYaesuChoosePreset = { viewModel.chooseYaesuPreset(it) },
                            yaesuTxLoad = yaesuTxLoad,
                            onYaesuSelectRadio = { viewModel.selectRadio(it) },
                            onYaesuDspControl = { control, value -> viewModel.yaesuControlSel(control, value) },
                            yaesuActive = yaesuActive,
                            selectedTab = deviceSubTab,
                            onTabChange = { deviceSubTab = it },
                        )
                    }
                } else {

                if (state.initError != null) {
                    item {
                        Text(
                            text = stringResource(R.string.main_native_error, state.initError ?: ""),
                            color = Color.Red,
                            fontSize = 14.sp,
                            modifier = Modifier.fillMaxWidth().padding(bottom = 8.dp),
                        )
                    }
                }

                item {
                    // Determine active PA power for status bar
                    val paForwardW = when {
                        state.rf2kConnected && state.rf2kOperate -> state.rf2kHeldPowerW
                        state.speConnected -> state.speHeldPowerW
                        else -> 0
                    }
                    val paMaxW = when {
                        state.rf2kConnected && state.rf2kOperate -> state.rf2kMaxPowerW.coerceAtLeast(100)
                        state.speConnected -> 3000
                        else -> 0
                    }
                    val paName = when {
                        state.rf2kConnected && state.rf2kOperate -> "RF2K-S"
                        state.speConnected -> "SPE"
                        else -> ""
                    }

                    ConnectionPanel(
                        connected = state.connected,
                        pathShortPlain = state.pathShortPlain,
                        pathShortRed = state.pathShortRed,
                        pathName = state.pathName,
                        pathHint = state.pathHint,
                        pathCoupling = state.pathCoupling,
                        audioError = state.audioError,
                        stationNotices = state.stationNotices,
                        canConnect = state.canConnect,
                        transmitting = state.transmitting,
                        paForwardW = paForwardW,
                        paMaxW = paMaxW,
                        paName = paName,
                        // Pre-rendered connect-status text from Rust i18n.rs
                        connectStatusHeadline = state.connectStatusHeadline,
                        connectStatusAction = state.connectStatusAction,
                        connectStatusIsError = state.connectStatusIsError,
                        connectStatusIsAwaitingTotp = state.connectStatusIsAwaitingTotp,
                        onConnect = { addr, password ->
                            spectrumZoomState.floatValue = 20f
                            spectrumPanState.floatValue = 0f
                            prefs.edit().putFloat("spectrum_zoom", 20f).putFloat("spectrum_pan", 0f).apply()
                            viewModel.connect(addr, password)
                            // The four local settings used to be sent here. They are
                            // engine-local and the engine outlives every connection,
                            // so SdrViewModel.applyLocalSettingsAtStartup sends them
                            // once at app start instead - which also covers the
                            // connect button in the WIZARD, which sent none of them.
                        },
                        onDisconnect = { viewModel.disconnect() },
                        onExit = {
                            // Disconnect first, so the server hears a goodbye
                            // instead of waiting fifteen seconds for a silence.
                            viewModel.disconnect()
                            // finishAndRemoveTask rather than finish: this is
                            // the deliberate "I am done", so it should also
                            // leave the recents carousel. What stays behind
                            // there is what the operator would swipe away
                            // himself, and that swipe is the gesture the app
                            // cannot see.
                            activity?.finishAndRemoveTask()
                        },
                        onSendTotp = { code -> viewModel.sendTotpCode(code) },
                    )
                }

                // The last key event, for finding out what a Bluetooth remote
                // sends: developer mode only - `onKeyDown`
                // fills it on every key, the volume buttons too.
                if (developerMode && lastKeyEvent.isNotEmpty()) {
                    item {
                        Text(
                            text = stringResource(R.string.main_key, lastKeyEvent),
                            fontSize = 11.sp,
                            color = Color(0xFF888888),
                            modifier = Modifier.padding(start = 4.dp),
                        )
                    }
                }

                item {
                    Spacer(Modifier.height(8.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                }

                // With no Thetis configured there is nothing of Thetis to show: let the Radio tab
                // go straight to the Yaesu view (audio levels and so on), even when the "Yaesu
                // active" toggle (= audio on/off) is off.
                if (yaesuActive || !state.thetisConfigured) {
                    item {
                        Text(
                            if (state.thetisConfigured) stringResource(R.string.main_yaesu_active_hint) else stringResource(R.string.main_yaesu_hint),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.padding(16.dp),
                        )
                        AudioStats(
                            // Yaesu panel: the Yaesu TX level, not the Thetis capture
                            // level - the playback meter next to it already picks the
                            // Yaesu side, this one did not.
                            captureLevel = state.yaesu.yaesuMicLevel,
                            micInputClip = state.micInputClip,
                            playbackLevel = if (state.selectedRadio == 1) state.playbackLevelYaesu2 else state.playbackLevelYaesu,
                            session = state.sessionGeneration,
                            serverBuildDiffers = state.serverBuildDiffers,
                            serverBuild = state.serverBuild,
                            rttMs = state.rttMs,
                            jitterMs = state.jitterMs,
                            bufferDepth = state.bufferDepth,
                            lossPercent = state.lossPercent,
                            rxPackets = state.rxPackets,
                            yaesuAudioPackets = state.yaesu.yaesuAudioPackets,
                            yaesuJitterMs = state.yaesu.yaesuJitterMs,
                            yaesuBufferDepth = state.yaesu.yaesuBufferDepth,
                            yaesu2AudioPackets = state.yaesu.yaesu2AudioPackets,
                            yaesu2JitterMs = state.yaesu.yaesu2JitterMs,
                            yaesu2BufferDepth = state.yaesu.yaesu2BufferDepth,
                            vrx1AudioPackets = state.vrx1AudioPackets,
                            vrx1JitterMs = state.vrx1JitterMs,
                            vrx1BufferDepth = state.vrx1BufferDepth,
                            vrx2AudioPackets = state.vrx2AudioPackets,
                            vrx2JitterMs = state.vrx2JitterMs,
                            vrx2BufferDepth = state.vrx2BufferDepth,
                            downKbps = state.downKbps,
                            upKbps = state.upKbps,
                            showThetisAudio = false,
                            yaesu1Visible = state.selectedRadio == 0 && state.yaesu.yaesuConnected,
                            yaesu2Visible = state.selectedRadio == 1 && state.yaesu.yaesu2Connected,
                            measurementFile = state.measurementFile,
                            onMeasurement = devMeasurement,
                            relayOnly = state.relayOnly,
                            viaRelay = state.viaRelay,
                            onRelayOnly = devRelayOnly,
                            forceTcp = state.forceTcp,
                            onForceTcp = devForceTcp,
                        )
                    }
                }

                if (!yaesuActive && state.thetisConfigured) { item {
                    FrequencyDisplay(
                        frequencyHz = state.frequencyHz,
                        smeter = state.smeter,
                        mode = state.mode,
                        transmitting = state.meterTx,
                        otherTx = state.otherTx,
                        session = state.sessionGeneration,
                        onFrequencyChange = { hz ->
                            pendingFreq = hz
                            viewModel.setFrequency(hz)
                        },
                        onModeChange = { viewModel.setMode(it) },
                    )
                    Spacer(Modifier.height(4.dp))
                    FilterBandwidthControl(
                        filterLowHz = state.filterLowHz,
                        filterHighHz = state.filterHighHz,
                        mode = state.mode,
                        onFilterChange = { low, high ->
                            viewModel.setControl(0x0B, low.toShort().toInt() and 0xFFFF)
                            viewModel.setControl(0x0C, high.toShort().toInt() and 0xFFFF)
                        },
                    )
                }

                // Spectrum toggle + display
                item {
                    Spacer(Modifier.height(8.dp))
                    Row {
                        Button(
                            onClick = {
                                spectrumEnabled = !spectrumEnabled
                                viewModel.enableSpectrum(spectrumEnabled)
                                if (spectrumEnabled) {
                                    viewModel.setSpectrumFps(5)
                                    viewModel.setSpectrumMaxBins(2048)
                                }
                                prefs.edit().putBoolean("spectrum_enabled", spectrumEnabled).apply()
                            },
                            colors = if (spectrumEnabled) {
                                ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary)
                            } else {
                                ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
                            },
                        ) {
                            Text(stringResource(R.string.main_spectrum))
                        }
                        Spacer(Modifier.width(8.dp))
                        Button(
                            onClick = {
                                bufferViewShown = !bufferViewShown
                                prefs.edit().putBoolean("buffer_view_shown", bufferViewShown).apply()
                            },
                            colors = if (bufferViewShown) {
                                ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary)
                            } else {
                                ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)
                            },
                        ) {
                            Text(stringResource(R.string.main_buffers))
                        }
                    }
                }

                if (bufferViewShown) {
                    item {
                        BufferViewPanel(fetch = { viewModel.bufferView() })
                    }
                }

                if (spectrumEnabled && state.spectrumBins.isNotEmpty()) {
                    item {
                        SpectrumPlot(
                            bins = state.spectrumBins,
                            centerFreqHz = state.spectrumCenterHz,
                            spanHz = state.spectrumSpanHz,
                            displayCenterHz = if (state.fullSpectrumSpanHz > 0)
                                state.frequencyHz + (spectrumPanState.floatValue * state.fullSpectrumSpanHz).toLong()
                            else state.frequencyHz,  // display center = VFO + pan (matches waterfall)
                            vfoHz = displayVfo,                    // VFO marker (pinned during pending)
                            filterLowHz = state.filterLowHz,
                            filterHighHz = state.filterHighHz,
                            refDb = spectrumRefState.floatValue,
                            rangeDb = spectrumRangeState.floatValue,
                            smeter = state.smeter,
                            transmitting = state.meterTx,
                            otherTx = state.otherTx,
                            dxSpots = state.dxSpots,
                            onFrequencyClick = { hz ->
                                pendingFreq = hz
                                viewModel.setFrequency(hz)
                            },
                        )
                    }
                    item {
                        WaterfallView(
                            fullBins = state.fullSpectrumBins,
                            fullCenterHz = state.fullSpectrumCenterHz,
                            fullSpanHz = state.fullSpectrumSpanHz,
                            fullSequence = state.fullSpectrumSequence,
                            viewBins = state.spectrumBins,
                            viewCenterHz = state.spectrumCenterHz,
                            viewSpanHz = state.spectrumSpanHz,
                            vfoHz = state.frequencyHz,
                            zoom = spectrumZoomState.floatValue,
                            pan = spectrumPanState.floatValue,
                            contrast = waterfallContrastState.floatValue,
                            refDb = spectrumRefState.floatValue,
                            rangeDb = spectrumRangeState.floatValue,
                            ringBuffer = waterfallRingBuffer,
                            onFrequencyClick = { hz ->
                                pendingFreq = hz
                                viewModel.setFrequency(hz)
                            },
                        )
                    }
                    item {
                        SpectrumControls(
                            refDb = spectrumRefState.floatValue,
                            rangeDb = spectrumRangeState.floatValue,
                            zoom = spectrumZoomState.floatValue,
                            pan = spectrumPanState.floatValue,
                            contrast = waterfallContrastState.floatValue,
                            autoRefEnabled = autoRefEnabled,
                            allowZoomBelow2x = allowZoomBelow2xState.value,
                            onRefDbChange = { v ->
                                spectrumRefState.floatValue = v
                                prefs.edit().putFloat("spectrum_ref", v).apply()
                            },
                            onRangeDbChange = { v ->
                                spectrumRangeState.floatValue = v
                                if (autoRefEnabled) {
                                    autoRefFrames = 0
                                    autoRefInitialized = false
                                }
                                prefs.edit().putFloat("spectrum_range", v).apply()
                            },
                            onZoomChange = { z ->
                                spectrumZoomState.floatValue = z
                                val maxPan = (0.5f - 0.5f / z) * 0.05f
                                spectrumPanState.floatValue = spectrumPanState.floatValue.coerceIn(-maxPan, maxPan)
                                viewModel.setSpectrumZoom(z)
                                viewModel.setSpectrumPan(spectrumPanState.floatValue)
                                prefs.edit().putFloat("spectrum_zoom", z).putFloat("spectrum_pan", spectrumPanState.floatValue).apply()
                            },
                            onPanChange = { p ->
                                spectrumPanState.floatValue = p
                                viewModel.setSpectrumPan(p)
                                prefs.edit().putFloat("spectrum_pan", p).apply()
                            },
                            onContrastChange = { c ->
                                waterfallContrastState.floatValue = c
                                prefs.edit().putFloat("waterfall_contrast", c).apply()
                                // Also save per-band
                                currentBand?.let { band ->
                                    prefs.edit().putFloat("wf_contrast_$band", c).apply()
                                }
                            },
                            onAutoRefToggle = { enabled ->
                                autoRefEnabled = enabled
                                if (enabled) {
                                    autoRefFrames = 0
                                    autoRefInitialized = false
                                }
                                prefs.edit().putBoolean("auto_ref_enabled", enabled).apply()
                            },
                            onAllowZoomBelow2xToggle = { allow ->
                                allowZoomBelow2xState.value = allow
                                prefs.edit().putBoolean("allow_zoom_below_2x", allow).apply()
                                // Pushed straight to the server (ControlId::AllowZoomBelow2x = 0x63).
                                // The server's strictest-wins re-applies on every client toggle.
                                viewModel.setControl(0x63, if (allow) 1 else 0)
                            },
                        )
                    }
                }

                item {
                    Spacer(Modifier.height(8.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                }

                item {
                    RadioControls(
                        powerOn = state.powerOn,
                        thetisStarting = state.thetisStarting,
                        radioTakesPower = state.radioTakesPower,
                        radioTakesShutdown = state.radioTakesShutdown,
                        radioTakesThetisAutostart = state.radioTakesThetisAutostart,
                        radioSoftwareName = state.radioSoftwareName,
                        radioTakesDiversity = state.radioTakesDiversity,
                        thetisTuneShown = state.thetisTuneShown,
                        thetisTuneWaiting = state.thetisTuneWaiting,
                        thetisTuneCanPress = state.thetisTuneCanPress,
                        onThetisTune = { viewModel.thetisTunePress() },
                        thetisNotRunning = state.thetisNotRunning,
                        connected = state.connected,
                        nrLevel = state.nrLevel,
                        nrText = state.nrText,
                        nrNext = state.nrNext,
                        anfOn = state.anfOn,
                        nbLevel = state.nbLevel,
                        diversityEnabled = state.diversityEnabled,
                        diversityPhase = state.diversityPhase,
                        diversityGainRx1 = state.diversityGainRx1,
                        diversityGainRx2 = state.diversityGainRx2,
                        diversityRef = state.diversityRef,
                        diversityAutonullResult = state.diversityAutonullResult,
                        agcEnabled = agcEnabled,
                        txProfile = state.txProfile,
                        serverTxProfileNames = state.txProfileNames,
                        driveLevel = state.driveLevel,
                        onControl = onControl,
                        onAgcToggle = {
                            agcEnabled = it
                            viewModel.setAgcEnabled(it)
                            LocalAudioPrefs.setAgcEnabled(prefs, it)
                        },
                    )
                }

                item {
                    Spacer(Modifier.height(8.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                }

                // Volume sliders (RX Volume + TX Gain)
                item {
                    VolumeControls(
                        rxVolume = rxVolumeState.floatValue,
                        serverRxVolume = serverRxVolume,
                        txGain = txGainState.floatValue,
                        onRxVolumeChange = onRxVolumeChange,
                        onTxGainChange = onTxGainChange,
                    )
                }

                // Audio levels + stats
                item {
                    AudioStats(
                        captureLevel = state.captureLevel,
                        micInputClip = state.micInputClip,
                        playbackLevel = state.playbackLevel,
                        session = state.sessionGeneration,
                        serverBuildDiffers = state.serverBuildDiffers,
                        serverBuild = state.serverBuild,
                        rttMs = state.rttMs,
                        jitterMs = state.jitterMs,
                        bufferDepth = state.bufferDepth,
                        lossPercent = state.lossPercent,
                        rxPackets = state.rxPackets,
                        yaesuAudioPackets = state.yaesu.yaesuAudioPackets,
                        yaesuJitterMs = state.yaesu.yaesuJitterMs,
                        yaesuBufferDepth = state.yaesu.yaesuBufferDepth,
                        yaesu2AudioPackets = state.yaesu.yaesu2AudioPackets,
                        yaesu2JitterMs = state.yaesu.yaesu2JitterMs,
                        yaesu2BufferDepth = state.yaesu.yaesu2BufferDepth,
                        vrx1AudioPackets = state.vrx1AudioPackets,
                        vrx1JitterMs = state.vrx1JitterMs,
                        vrx1BufferDepth = state.vrx1BufferDepth,
                        vrx2AudioPackets = state.vrx2AudioPackets,
                        vrx2JitterMs = state.vrx2JitterMs,
                        vrx2BufferDepth = state.vrx2BufferDepth,
                        downKbps = state.downKbps,
                        upKbps = state.upKbps,
                        showThetisAudio = state.thetisConfigured || state.rxPackets > 0L,
                        radioSoftwareName = state.radioSoftwareName,
                        yaesu1Visible = state.yaesu.yaesuConnected,
                        yaesu2Visible = state.yaesu.yaesu2Connected,
                        vrx1Visible = state.vrx1AudioPackets > 0L,
                        vrx2Visible = state.vrx2AudioPackets > 0L,
                        measurementFile = state.measurementFile,
                        onMeasurement = devMeasurement,
                        relayOnly = state.relayOnly,
                        viaRelay = state.viaRelay,
                        onRelayOnly = devRelayOnly,
                        forceTcp = state.forceTcp,
                        onForceTcp = devForceTcp,
                    )
                }


                } // end of !yaesuActive

                // App-navigation, NOT Thetis content - so it sits outside the
                // block above. It used to be inside it, and on a server without
                // Thetis the whole row went with it: no Settings, no MIDI, no
                // About, no Wizard. The settings behind that first button hold
                // the relay and the server address - exactly what you need when
                // there is nothing to connect to. The one door that locked
                // itself from the inside.
                item {
                    Spacer(Modifier.height(8.dp))
                    HorizontalDivider()
                    Spacer(Modifier.height(8.dp))
                    Row {
                        TextButton(onClick = { showSettings = true }) {
                            Icon(Icons.Default.Settings, contentDescription = null)
                            Spacer(Modifier.padding(start = 4.dp))
                            Text(stringResource(R.string.main_settings))
                        }
                        Spacer(Modifier.width(8.dp))
                        TextButton(onClick = { showMidiSettings = true }) {
                            Text("MIDI")
                        }
                        Spacer(Modifier.width(8.dp))
                        TextButton(onClick = { showAbout = true }) {
                            Text(stringResource(R.string.main_about))
                        }
                        Spacer(Modifier.width(8.dp))
                        // Parity with the desktop
                        // "Re-run setup wizard" entry on the Server tab.
                        // Operator-escape-hatch to relaunch the wizard
                        // manually without wiping app data.
                        // It takes the PTT button and the volume keys away, as a
                        // locked screen does: what they transmit stops.
                        TextButton(onClick = { viewModel.screenGone(); wizardActive = true }) {
                            Text(stringResource(R.string.main_wizard))
                        }
                    }
                }
                } // end of !showDevices (radio screen)
            }

            // Sticky bottom bar: local volume + PTT (always visible)
            HorizontalDivider()
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.main_volume),
                        modifier = Modifier.weight(0.25f),
                        fontSize = 14.sp,
                    )
                    Slider(
                        value = volToSlider(localVolumeState.floatValue),
                        onValueChange = { localVolumeState.floatValue = sliderToVol(it) },
                        onValueChangeFinished = { onLocalVolumeChange(localVolumeState.floatValue) },
                        valueRange = 0f..1f,
                        modifier = Modifier.weight(0.55f),
                        track = { sliderState -> VolumeTrack(sliderState.value) },
                    )
                    Text(
                        text = "${volumePercent(localVolumeState.floatValue)}%",
                        modifier = Modifier.weight(0.2f),
                        fontSize = 14.sp,
                    )
                }
                Spacer(Modifier.height(4.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // Tune button beside the PTT it waits for (`tune_key_at` in the
                    // shared logic): the SDR's for A's StockCorner, the chosen Yaesu's
                    // when it hangs on port B and B's antenna has one. Server-side
                    // stale-check applies: state == IDLE already covers "out of tune range".
                    val tuneHere = if (!yaesuActive) state.tuneKeySdr
                        else if (state.selectedRadio == 1) state.tuneKeyYaesu2 else state.tuneKeyYaesu1
                    if (tuneHere) {
                        val tuneColor = when (state.tunerState) {
                            1 -> Color(0xFF3C78DC) // Tuning = blue
                            2 -> Color(0xFF32B432) // Done OK = green
                            3, 4 -> Color(0xFFDCA028) // Timeout/Aborted = orange
                            else -> Color(0xFF505050) // Idle = grey
                        }
                        val tuneText = when (state.tunerState) {
                            1 -> "Tune..."
                            2 -> "Tune \u2713"
                            3, 4 -> "Tune \u2717"
                            else -> "Tune"
                        }

                        Button(
                            onClick = {
                                if (state.tunerState == 1) {
                                    viewModel.tunerAbort()
                                } else {
                                    viewModel.tunerTune()
                                }
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = tuneColor),
                            shape = RoundedCornerShape(8.dp),
                            modifier = Modifier.width(80.dp).height(56.dp),
                        ) {
                            Text(tuneText, color = Color.White, fontSize = 14.sp)
                        }
                        Spacer(Modifier.width(8.dp))
                    }
                    // PTT button takes remaining space
                    val pttToggleMode = prefs.getBoolean("ptt_toggle", false)

                    // The volume rocker and the BLE page-turner keys. Both
                    // arrive as key events to the foreground activity, so both
                    // die with the screen - which is why they are one source and
                    // not the same one as the GATT button.
                    //
                    // Whether a press latches or has to be held is decided by
                    // the shared rule. This kept its own `btToggled` for that,
                    // and that flag went out of step with the transmitter the
                    // same way the button's did.
                    LaunchedEffect(pttToggleMode) { viewModel.setPttToggleMode(pttToggleMode) }
                    // A key already down when this comes back (after the wizard)
                    // is no press: it has to come up first.
                    var lastVolumeUp by remember { mutableStateOf(volumeUpHeld) }
                    LaunchedEffect(volumeUpHeld) {
                        if ((volumePttEnabled || volumeKeysPttEnabled) && volumeUpHeld != lastVolumeUp) {
                            lastVolumeUp = volumeUpHeld
                            if (volumeUpHeld) viewModel.pttDown(uniffi.sdr_remote.PttSource.VOLUME_KEY)
                            else viewModel.pttUp(uniffi.sdr_remote.PttSource.VOLUME_KEY)
                        }
                    }

                    // Busy on the radio this client is actually on. The signal
                    // was already here - yaesuTxActive is what greys the radio
                    // switch with "locked during TX" - and only the PTT button
                    // was not using it. The desktop showed "in use" all along;
                    // this is the Android catching up.
                    //
                    // "&& !we are transmitting" because the flag is true for our
                    // own transmission too, and telling the operator that his
                    // own carrier belongs to somebody else is the fault this
                    // whole evening began with.
                    // No sum any more. Every control reports itself and the
                    // shared rule decides; this is what that decision says.
                    val weTransmit = state.transmitting
                    // Held by somebody else, straight from the server. No
                    // subtraction any more: deriving it from the radio's own TX
                    // state is what produced the orange flash on release, and
                    // the flash was the operator being told his own carrier
                    // belonged to a stranger.
                    val heldByOther = if (yaesuActive) {
                        if (state.selectedRadio == 1) state.yaesu.yaesu2HeldByOther
                        else state.yaesu.yaesuHeldByOther
                    } else {
                        state.otherTx
                    }
                    // The shared rule, not a second copy of it. It was written
                    // out here in Kotlin on the same night it was centralised in
                    // sdr-remote-logic, so the one place with tests was the one
                    // place this phone did not use.
                    val button = uniffi.sdr_remote.pttButton(heldByOther, weTransmit)
                    PttButton(
                        ptt = button == uniffi.sdr_remote.PttButton.TRANSMITTING,
                        busy = button == uniffi.sdr_remote.PttButton.BUSY,
                        connected = state.connected,
                        onDown = { viewModel.pttDown(uniffi.sdr_remote.PttSource.SCREEN) },
                        onUp = { viewModel.pttUp(uniffi.sdr_remote.PttSource.SCREEN) },
                        modifier = Modifier.weight(1f),
                        // 0 Thetis, 1 and 2 the radios: the transmitter this button keys.
                        tuning = state.tunePtt != null &&
                            state.tunePtt == (if (!yaesuActive) 0 else if (state.selectedRadio == 1) 2 else 1),
                    )
                }
            }
        }
    }
}
