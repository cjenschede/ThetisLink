// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.viewmodel

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.util.Log
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshotFlow
import com.sdrremote.prefs.LocalAudioPrefs
import com.sdrremote.prefs.YaesuTxPrefs
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.sdrremote.ChatAnswerUi
import com.sdrremote.ServerReportUi
import com.sdrremote.ChatMessageUi
import com.sdrremote.ChatOffline
import com.sdrremote.ChatUiState
import com.sdrremote.DxSpotInfo
import com.sdrremote.R
import com.sdrremote.SdrUiState
import com.sdrremote.YaesuUiState
import com.sdrremote.service.AudioRouting
import com.sdrremote.service.BlePttController
import com.sdrremote.service.AudioService
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import com.sdrremote.panels.PanelUsb
import uniffi.sdr_remote.PanelListener
import uniffi.sdr_remote.PhoneScreen
import uniffi.sdr_remote.SpectrumValue
import uniffi.sdr_remote.PhonePtt
import uniffi.sdr_remote.PttSource
import uniffi.sdr_remote.PttTarget
import uniffi.sdr_remote.SdrBridge

private const val TAG = "SdrViewModel"

/** Where the imported panel file is kept, in the app's own files. */
private const val PANEL_FILE = "thetislink-surfaces.conf"

/** The preference with the knob step of the panels, in Hz. */
private const val PANEL_ENCODER_HZ = "panel_encoder_hz"

/** A panel file is a few kilobytes; anything far past that is not one. */
private const val PANEL_FILE_MAX_BYTES = 1_000_000

/** That a preset was loaded for a radio - by a headset change, a radio change,
 *  the start, or the operator's choice. A signal and not the values: the Yaesu
 *  screen reads the stored settings when it sees one, so a load older than a slider
 *  move cannot put that move back. `seq` makes a second load of the same preset a
 *  new event. Until build 38 the screen learned this by polling the preferences every
 *  500 ms from an effect that kept the radio it was first composed with, so after
 *  a radio switch it filled the other radio's sliders, and that radio's stored bands. */
data class YaesuTxLoad(
    val radio: Int,
    val preset: String,
    val seq: Long,
)

/** The Yaesu tab among the device tabs: a radio's window on the phone. */
const val YAESU_DEVICE_TAB = 6

class SdrViewModel(application: Application) : AndroidViewModel(application) {

    private var bridge: SdrBridge? = null

    private val viewPrefs = application.getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE)

    // RX1's spectrum view, one place for the screen and the panels: the screen shows and changes
    // these, and so does a panel's knob (`PhonePanels::view_set`). In the preferences they had.
    val spectrumZoomState = mutableFloatStateOf(viewPrefs.getFloat("spectrum_zoom", 20f))
    val spectrumPanState = mutableFloatStateOf(viewPrefs.getFloat("spectrum_pan", 0f))
    val spectrumRefState = mutableFloatStateOf(viewPrefs.getFloat("spectrum_ref", -30f))
    val spectrumRangeState = mutableFloatStateOf(viewPrefs.getFloat("spectrum_range", 70f))
    val waterfallContrastState = mutableFloatStateOf(viewPrefs.getFloat("waterfall_contrast", 1f))
    val autoRefEnabledState = mutableStateOf(viewPrefs.getBoolean("auto_ref_enabled", true))
    // TL2-1 ctun-auto-recenter setup tick box "Allow zoom below 2x".
    // Off by default (zoom-min 2x; free of smear, guaranteed by the auto-recenter feature).
    val allowZoomBelow2xState = mutableStateOf(viewPrefs.getBoolean("allow_zoom_below_2x", false))

    // The tabs, which are the phone's windows: the screen's tabs and a panel's window keys show
    // and change these.
    val showDevicesState = mutableStateOf(false)
    val showChatState = mutableStateOf(false)
    val deviceSubTabState = mutableIntStateOf(0)

    // Declared before anything that can run the preset loader: the poll starts in
    // init on another thread, and a property further down would still be unset.
    private val _yaesuTxLoad = MutableStateFlow<YaesuTxLoad?>(null)
    val yaesuTxLoad: StateFlow<YaesuTxLoad?> = _yaesuTxLoad.asStateFlow()
    private val yaesuTxLoadSeq = java.util.concurrent.atomic.AtomicLong()
    /** Tells the bridge when the phone has a network again; see [watchNetwork]. */
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    /** The default network the callback reported last (build 186). */
    private var defaultNetwork: Network? = null
    private var initError: String? = null
    val audioRouting = AudioRouting(application)

    /**
     * The Bluetooth PTT button.
     *
     * Held here and not by the settings screen, deliberately: a connection that
     * dies when a screen closes is not a PTT source. It keys through
     * [setPtt] like every other source, so the target selection (Thetis,
     * Yaesu 1, Yaesu 2) is the same one the on-screen button uses.
     */
    val blePtt: BlePttController? =
        if (BlePttController.supported()) {
            BlePttController(
                application,
                onKey = { active -> setPttFromBluetooth(active) },
                onGone = { pttBluetoothGone() },
            )
        }
        else null

    /** True when Yaesu mode is active (Thetis audio/spectrum disabled) */
    private val _yaesuMode = MutableStateFlow(false)
    val yaesuMode: StateFlow<Boolean> = _yaesuMode.asStateFlow()

    /** Persistent Yaesu memory/menu data (survives the transient state clear) */
    private val _yaesuMemData = MutableStateFlow("")
    val yaesuMemData: StateFlow<String> = _yaesuMemData.asStateFlow()
    private val _yaesu2MemData = MutableStateFlow("")
    // Same sticky treatment as the memory lists: the bridge field is cleared
    // shortly after arrival, so the last non-empty value is what the UI shows.
    private val _yaesuMenuData = MutableStateFlow("")
    private val _yaesu2MenuData = MutableStateFlow("")
    val yaesu2MemData: StateFlow<String> = _yaesu2MemData.asStateFlow()

    private val _state = MutableStateFlow(SdrUiState())
    val state: StateFlow<SdrUiState> = _state.asStateFlow()

    /** The developer mode (build 298): its tools are drawn only while it is on. */
    private val _developerMode = MutableStateFlow(com.sdrremote.prefs.DeveloperMode.saved(application))
    val developerMode: StateFlow<Boolean> = _developerMode.asStateFlow()

    /**
     * The one way the app switches the mode: the setting, the process's switch
     * for the log (with the line that says so), and - closing it - an end to
     * what only the mode can start, so nothing keeps running out of sight: the
     * measurement, "relay only" and "force TCP". The desktop's
     * `switch_developer_mode`; here and not in the settings dialog, which
     * closes.
     */
    fun switchDeveloperMode(on: Boolean) {
        _developerMode.value = on
        com.sdrremote.prefs.DeveloperMode.save(getApplication(), on)
        uniffi.sdr_remote.setDeveloperMode(on)
        if (!on) {
            val st = _state.value
            if (st.measurementFile != null) setMeasurement(false)
            if (st.relayOnly) setRelayOnly(false)
            if (st.forceTcp) setForceTcp(false)
        }
    }

    /**
     * The chat, on its own clock and its own flow.
     *
     * Deliberately not part of the 30 fps radio poll: the chat is the least
     * important thing on this screen and asking for it thirty times a second
     * would rebuild a message list thirty times a second. Once a second is
     * plenty - the shared model does its own scheduling behind this (three
     * seconds while the screen is open, half a minute while it is not, which is
     * what keeps the unread badge honest).
     */
    /** How much of each log a report from a phone carries, in characters.
     *  Bounded so the preview stays something Compose can lay out. */
    private val KEPT_LOG_BUDGET = 50_000
    private val SYSTEM_LOG_BUDGET = 50_000

    /** A hard ceiling on the finished attachment, whatever fed it.
     *
     *  The two logs are bounded above, but the settings are not: they come
     *  from every preference this app has and are filtered afterwards.
     *  Normally that is a few kilobytes; structurally it is unbounded, and
     *  the preview has to stay something a phone can lay out - it is the
     *  same string that gets sent, which is the guarantee. Shortening is said out loud, so a short report is never
     *  mistaken for a complete one. */
    private val ATTACHMENT_MAX = 150_000

    private val _chatState = MutableStateFlow(ChatUiState())
    val chatState: StateFlow<ChatUiState> = _chatState.asStateFlow()
    private var chatPollingJob: Job? = null

    /** Whether the chat screen is the one showing; steers how briskly it polls. */
    @Volatile
    private var chatScreenOpen = false
    /** The chat screen open AND the app in front: only that reads the chat. */
    @Volatile
    private var chatLookedAt = false

    private var pollingJob: Job? = null
    // Data saving: subscribe ONLY to the selected, present Yaesu radio, and only when
    // the Yaesu window is open or that radio is actually being listened to. The
    // selector leans on presence (the YaesuPresence broadcast), not on a
    // subscription.
    private var yaesuWindowOpen = false
    private var subbed0 = false
    private var subbed1 = false
    private var wasConnected = false
    // The session generation last seen; a change is a new session on a link
    // that never went down (a server restart inside the time-out, a network
    // switch) - see the state collector.
    private var sessionGenerationSeen: ULong = 0u

    // One exit for everything a session leaves behind on this side, whatever
    // ends it: the link dying, or a new session on a link that never went down.
    // Next to the fields it resets. What the server has to be told again, the
    // engine replays itself (session_intent); this side only has to stop
    // believing. The subscriptions are asked for again on the next poll
    // (wasConnected), so the ViewModel's bookkeeping agrees with the server
    // again; a held PTT is let go, as the engine let go of its flags
    // Until build 62 only the dying link did all of this.
    // No condition on the resets: a condition is a way for
    // this exit to go quiet with its guard still green.
    private fun sessionGone(why: String) {
        subbed0 = false
        subbed1 = false
        if (ptt.asking() != null) {
            Log.i(TAG, "$why while transmitting: releasing PTT")
            ptt.disconnected()
            pttEnded()
        }
        wasConnected = false
    }
    // Presence auto-switch tracking (change detection for switching subscription and audio along).
    private var prevYaesuSel = 0
    private var prevPresent0 = false
    private var prevPresent1 = false
    // Intended listening volume for the active Yaesu radio; the other one sits at 0.
    // Initialised from the same prefs key as the sticky "Volume:" slider next to the
    // PTT ("local_volume" in the "thetislink" store) so that applyYaesuAudio() uses
    // the saved volume after a restart instead of the default (max).
    // Own key. It used to share "local_volume" with the Thetis level, which is why a
    // Yaesu could start at a value that was set for Thetis, and vice versa.
    private var yaesuVol = LocalAudioPrefs.yaesuVolume(
        getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE))
    // The "Volume" slider is in practice the THETIS level: the Yaesu panel has its
    // own. It drives the client-only RX volumes rather than the master, so it cannot
    // quietly scale the Yaesu as well - the master stays neutral at 1.0.
    private var thetisVol = LocalAudioPrefs.localVolume(
        getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE))
    /**
     * What the operator is asking of a transmitter, on the shared rule.
     *
     * This used to be three fields: `requestedPtt`, `requestedPttTarget` and
     * `_transmitting`. The last of those always moved together with the first -
     * two booleans that had to stay equal in four places, which is the shape
     * this whole lane clears up. The rule underneath (one transmitter at a
     * time, and every way a press can end) lives in `sdr-remote-logic` and is
     * tested there without a phone.
     *
     * One step still to go: Compose squeezes four sources - the on-screen button,
     * MIDI, the volume keys, Bluetooth - into one boolean before this sees them, so
     * arrives here as [PttSource.SCREEN]. While that is so there is no point
     * telling them apart on this side.
     */
    private val ptt = PhonePtt()

    /** What was actually sent to the server - a different thing from what is being asked for. */
    private var activePttTarget: PttTarget? = null

    private var pttSpeakerMuted = false

    /** The control panels on USB; their PTT is [ptt]'s, as every other PTT of the app. */
    private var panelUsb: PanelUsb? = null

    /** Set in [onCleared]: a PTT change of the panels posted after it is not acted on. */
    @Volatile private var cleared = false

    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    /** What the panel file said when it was read, for the settings. */
    private val _panelFileStatus = MutableStateFlow("")
    val panelFileStatus: StateFlow<String> = _panelFileStatus.asStateFlow()

    /** The tuning steps of a click of a panel's knob, with their words, as the panels offer them. */
    val panelEncoderSteps: List<Pair<Long, String>>
        get() = bridge?.panelEncoderSteps()?.map { it.hz.toLong() to it.label } ?: emptyList()
    private val _panelIconStatus = MutableStateFlow("")
    val panelIconStatus: StateFlow<String> = _panelIconStatus.asStateFlow()

    /** Where the panels read the pictures for their keys: the app's copy of a folder chosen. */
    private var panelIconDir: java.io.File? = null

    /** Held by an import of a folder of pictures, so two never share the folders beside the copy. */
    private val panelIconImport = kotlinx.coroutines.sync.Mutex()

    private val _panelEncoderHz = MutableStateFlow(0L)
    val panelEncoderHz: StateFlow<Long> = _panelEncoderHz.asStateFlow()

    /** The knob step chosen in the settings: given to the panels and kept for the next start. */
    fun setPanelEncoderStep(hz: Long) {
        val b = bridge ?: return
        if (!b.setPanelEncoderStep(hz.toULong())) return
        _panelEncoderHz.value = hz
        getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
            .edit().putLong(PANEL_ENCODER_HZ, hz).apply()
    }

    private fun startPanels() {
        val b = bridge ?: return
        b.panelsStart(ptt, object : PanelListener {
            // From the panels' thread: the change is made where every PTT change is. While the
            // wizard is up it only lets go: a press the panels took just before they saw it keys
            // nothing, and they let it go themselves in their next frame.
            override fun pttChanged() {
                try {
                    main.post {
                        if (cleared) return@post
                        if (wizardShown && ptt.asking() != null) {
                            Log.i(TAG, "A panel PTT while the wizard is open: not keyed")
                        } else {
                            reconcilePtt(activePttTarget)
                        }
                    }
                } catch (e: Throwable) {
                    // Nothing may throw into the Rust.
                }
            }

            // A value of RX1's view as a panel set it, from the panels' thread: shown and kept here.
            override fun spectrumSet(what: SpectrumValue, value: Float, appTold: UInt) {
                try {
                    main.post {
                        if (cleared) return@post
                        panelSpectrumSet(what, value, appTold)
                    }
                } catch (e: Throwable) {
                    // Nothing may throw into the Rust.
                }
            }

            // A window key, from the panels' thread: decided on the tab shown now.
            override fun windowKey(screen: PhoneScreen, radio: UByte) {
                try {
                    main.post {
                        if (cleared) return@post
                        panelWindowKey(screen, radio.toInt())
                    }
                } catch (e: Throwable) {
                    // Nothing may throw into the Rust.
                }
            }

            // A Yaesu audio key, from the panels' thread: done where the screen's switch is.
            override fun yaesuAudioKey(slot: UByte) {
                try {
                    main.post {
                        if (cleared) return@post
                        panelYaesuAudioKey(slot.toInt())
                    }
                } catch (e: Throwable) {
                    // Nothing may throw into the Rust.
                }
            }
        })
        val kept = getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
            .getLong(PANEL_ENCODER_HZ, 0L)
        if (kept != 0L) b.setPanelEncoderStep(kept.toULong())
        // What the panels tune by: the kept choice, else their own default.
        _panelEncoderHz.value = b.panelEncoderStep().toLong()
        val icons = java.io.File(b.setPanelIconHome(getApplication<Application>().filesDir.absolutePath))
        panelIconDir = icons
        restorePanelIcons(icons)
        showPanelIcons(icons.listFiles()?.count { it.isFile } ?: 0, 0)
        val file = java.io.File(getApplication<Application>().filesDir, PANEL_FILE)
        if (file.exists()) {
            try {
                showPanelFile(b.setPanelConfig(file.readText()))
            } catch (e: Exception) {
                Log.w(TAG, "The saved panel file could not be read", e)
            }
        } else {
            _panelFileStatus.value = getApplication<Application>().getString(R.string.panels_file_none)
        }
        panelUsb = PanelUsb(getApplication(), b, viewModelScope).also { it.start() }
    }

    private fun showPanelFile(unread: List<String>) {
        val app = getApplication<Application>()
        _panelFileStatus.value = if (unread.isEmpty()) {
            app.getString(R.string.panels_file_read)
        } else {
            app.getString(R.string.panels_file_unread, unread.size, unread.first())
        }
    }

    private fun showPanelIcons(read: Int, skipped: Int) {
        val app = getApplication<Application>()
        _panelIconStatus.value = when {
            read == 0 && skipped == 0 -> app.getString(R.string.panels_icons_none)
            skipped == 0 -> app.getString(R.string.panels_icons_read, read)
            else -> app.getString(R.string.panels_icons_skipped, read, skipped)
        }
    }

    /**
     * The folder of pictures chosen in the settings (as the desktop's icons folder): its pictures
     * are copied into the app's own files, in place of the last ones. They are copied into a folder
     * of their own first and only then put in place, so a copy that fails leaves the last set as it
     * was. Which file is a picture is the Rust's rule (panelIconWanted). The panels see the new set
     * within a few seconds.
     */
    fun importPanelIcons(tree: android.net.Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            val b = bridge ?: return@launch
            val dir = panelIconDir ?: return@launch
            val app = getApplication<Application>()
            // One import at a time: both use the same two folders beside the copy.
            panelIconImport.withLock {
                val fresh = java.io.File(dir.parentFile, dir.name + ".new")
                val last = java.io.File(dir.parentFile, dir.name + ".old")
                var read = 0
                var skipped = 0
                try {
                    // The last set is the one there is: an import does not clear it while it is not back.
                    if (!restorePanelIcons(dir)) throw java.io.IOException("the last set is not back in place")
                    fresh.deleteRecursively()
                    if (!fresh.mkdirs()) throw java.io.IOException("no folder ${fresh.name}")
                    val children = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(
                        tree, android.provider.DocumentsContract.getTreeDocumentId(tree))
                    val columns = arrayOf(
                        android.provider.DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                        android.provider.DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                        android.provider.DocumentsContract.Document.COLUMN_SIZE,
                        android.provider.DocumentsContract.Document.COLUMN_MIME_TYPE,
                    )
                    app.contentResolver.query(children, columns, null, null, null)?.use { c ->
                        while (c.moveToNext()) {
                            val name = c.getString(1)
                            // A folder in it is left out, as any other file that is no picture.
                            val folder = c.getString(3) == android.provider.DocumentsContract.Document.MIME_TYPE_DIR
                            // The reader's rule, also for a name with a folder in it.
                            if (name == null || folder || !b.panelIconWanted(name, c.getLong(2).toULong())) {
                                skipped++
                                continue
                            }
                            val doc = android.provider.DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0))
                            app.contentResolver.openInputStream(doc)?.use { input ->
                                java.io.File(fresh, name).outputStream().use { input.copyTo(it) }
                            } ?: throw java.io.IOException("$name could not be opened")
                            read++
                        }
                    } ?: throw java.io.IOException("the folder could not be listed")
                    last.deleteRecursively()
                    if (dir.exists() && !dir.renameTo(last)) throw java.io.IOException("the last set could not be moved")
                    if (!fresh.renameTo(dir)) {
                        if (last.exists() && !last.renameTo(dir)) {
                            uniffi.sdr_remote.logLine("Panels: the last set of pictures could not be put back; it is kept as ${last.name}")
                        }
                        throw java.io.IOException("the new set could not be put in place")
                    }
                    last.deleteRecursively()
                    uniffi.sdr_remote.logLine("Panels: $read pictures for the keys imported, $skipped other files left out")
                    showPanelIcons(read, skipped)
                } catch (e: Exception) {
                    fresh.deleteRecursively()
                    uniffi.sdr_remote.logLine("Panels: the folder of pictures chosen could not be imported (${e.message})")
                    _panelIconStatus.value = app.getString(R.string.panels_icons_failed)
                }
            }
        }
    }

    /**
     * The last set of pictures back in place when an import stopped between its two moves (the app
     * was ended there): the copy is missing and the last set is beside it. Before the panels read the
     * copy, and before an import clears the folders beside it. False when the last set is still
     * beside a missing copy: then it is the only one there is.
     */
    private fun restorePanelIcons(dir: java.io.File): Boolean {
        val last = java.io.File(dir.parentFile, dir.name + ".old")
        if (dir.exists() || !last.exists()) return true
        if (last.renameTo(dir)) {
            uniffi.sdr_remote.logLine("Panels: the last set of pictures is back in place (an import had stopped)")
            return true
        }
        uniffi.sdr_remote.logLine("Panels: the last set of pictures could not be put back; it is kept as ${last.name}")
        return false
    }

    /**
     * The panel file chosen in the settings (the desktop's thetislink-surfaces.conf): given to the
     * panels and kept, so it is there at the next start.
     */
    fun importPanelFile(uri: android.net.Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            val b = bridge ?: return@launch
            val app = getApplication<Application>()
            val bytes = try {
                app.contentResolver.openInputStream(uri)?.use { it.readBytes() }
            } catch (e: Exception) {
                null
            }
            if (bytes == null || bytes.size > PANEL_FILE_MAX_BYTES) {
                uniffi.sdr_remote.logLine("Panels: the panel file chosen could not be read (${bytes?.size ?: "nothing"} bytes)")
                _panelFileStatus.value = app.getString(R.string.panels_file_failed)
                return@launch
            }
            val text = String(bytes, Charsets.UTF_8)
            val unread = b.setPanelConfig(text)
            try {
                java.io.File(app.filesDir, PANEL_FILE).writeText(text)
            } catch (e: Exception) {
                Log.w(TAG, "The panel file could not be kept", e)
            }
            showPanelFile(unread)
        }
    }

    // Read by the first emission of the screen's tellers, which runs inside `init` (Main.immediate):
    // declared before it, so they are set by then and not set again after it.
    /**
     * The view the panels hold, as told to them or by them, value by value. A value the app changes
     * itself goes to them; a panel's is not told back, so its next turn steps on from its own last
     * value and not from an older one still on its way here. A panel's value is the only one it
     * confirms: one the app changed meanwhile still goes.
     */
    private var lookAgreed: SpectrumLook? = null

    /** How often this app told each value of the view, by `SpectrumValue` (Rust counts the same). */
    private val lookTold = IntArray(SpectrumValue.entries.size)

    /** The tab a window key left, and the one it opened: a second press goes back while that shows. */
    private var tabBeforeKey: Pair<TabShown, TabShown>? = null

    // Read by the poll, which `init` starts (on another thread, but it may run before the rest of
    // the class is set up): declared before it too.
    /** Radio the per-radio TX chain was last pushed for; -1 = nothing pushed yet. */
    private var lastTxChainRadio: Int = -1

    /** What the engine was last told about the Thetis-autostart option. The
     *  engine decides and launches, once per client run, on the server's first
     *  report after connecting - the same rule as the desktop
     *  (sdr_remote_logic::thetis_autostart). Until build 138 this file had
     *  its own copy, which fired the first time it saw "not running": also
     *  when the operator closed Thetis on purpose after connecting. */
    private var thetisAutostartSent: Boolean? = null

    private var lastHeadsetActive: Boolean? = null

    private var lastHeadsetForEq: Boolean? = null

    /** The phone's network and position for the measurement file (build 181). */
    private val networkMeter = com.sdrremote.measure.NetworkMeter(getApplication())

    init {
        try {
            // Relay transport (for mobile behind CGNAT / without port forwarding).
            // The choice is made when the bridge is created; changing it needs a restart.
            val prefs = getApplication<Application>()
                .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
            val relayEnabled = prefs.getBoolean("relay_enabled", false)
            val relayUrl = prefs.getString("relay_url", "") ?: ""
            val relayStation = prefs.getString("relay_station", "") ?: ""
            val relayToken = prefs.getString("relay_token", "") ?: ""
            // Stable per-install id: a reconnecting client reclaims its own relay slot
            // instead of piling up ghost slots. Generated once, then persisted.
            var relayInstance = prefs.getString("relay_instance_id", "") ?: ""
            if (relayInstance.isBlank()) {
                relayInstance = "a" + java.util.UUID.randomUUID().toString().replace("-", "")
                prefs.edit().putString("relay_instance_id", relayInstance).apply()
            }
            // Human device label (shown in relay logs/dashboard). Auto-default to the
            // device model on first run; user-editable later; may contain spaces.
            var deviceName = prefs.getString("relay_device_name", "") ?: ""
            if (deviceName.isBlank()) {
                deviceName = android.os.Build.MODEL ?: "Android"
                prefs.edit().putString("relay_device_name", deviceName).apply()
            }
            // Record whether the relay is actually the active transport THIS session
            // (mirrors the bridge condition below). The settings dialog compares the
            // live toggle against this to show a "restart to apply" notice - symmetric
            // for turning the relay on AND off.
            val relayActiveSession =
                uniffi.sdr_remote.relayIsConfigured(relayEnabled, relayUrl, relayStation, relayToken)
            prefs.edit().putBoolean("relay_active_session", relayActiveSession).apply()
            // Since build 133 the connection is always QUIC: straight to the
            // address typed, or through the relay when it is set up. The old
            // switches (quic_enabled, relay_quic, relay_udp_enabled) are no longer read.
            // By name: five strings in a row go by position otherwise.
            bridge = SdrBridge(
                relayEnabled = relayEnabled,
                relayUrl = relayUrl,
                relayStation = relayStation,
                relayToken = relayToken,
                relayInstance = relayInstance,
                relayName = deviceName,
            )
            // The few strings the Rust side produces (the connect status line) must
            // match the strings.xml Android already resolved, so we read the language
            // out of that same file rather than guessing from the system locale: if
            // Android fell back to the English resources, this reads "en" too.
            val uiLang = getApplication<Application>().getString(R.string.ui_language_code)
            bridge?.setLanguage(uiLang)
            // What was folded away last session comes back folded away.
            val seen = (prefs.getString("chat_answers_seen", "") ?: "")
                .split(',')
                .mapNotNull { it.trim().toLongOrNull() }
            if (seen.isNotEmpty()) bridge?.chatRestoreSeen(seen)
            // The saved roger beep, handed over as soon as the engine exists.
            //
            // It used to reach the engine from exactly one place: the branch of the
            // radio switch that turns the Yaesu off. So after a full restart of the
            // app the beep was gone until the operator happened to move some other
            // setting, which is what a user reported (#60/#61). The desktop has done
            // this at startup all along, with a comment saying a saved setting that
            // only works after you fiddle with it is not a saved setting - that rule
            // lived in client/src/ui/ and Android therefore never ran it.
            //
            // Its own try, and that is not belt and braces. This sits inside the
            // startup block, before startPolling(), so an exception here would have
            // taken the whole app down instead of one setting - a preference read
            // back as the wrong type is enough (getFloat on a key stored as
            // something else throws). A beep
            // that fails to be restored is a beep; an app that will not start is
            // not.
            try {
                sendSavedRogerBeep()
            } catch (e: Exception) {
                Log.w(TAG, "Saved roger beep could not be restored", e)
            }
            // The rest of task A, and for the same reason as the beep above: a
            // setting that only takes effect after you touch it is not a saved
            // setting. Its own try on the same argument - a preference read back as
            // the wrong type throws, and four settings failing to arrive is better
            // than an app that will not start.
            try {
                applyLocalSettingsAtStartup()
            } catch (e: Exception) {
                Log.w(TAG, "Saved local settings could not be restored", e)
            }
            Log.i(TAG, "SdrBridge created successfully (relay=$relayEnabled, lang=$uiLang)")
            // Its own try, as the two above: panels that cannot start are panels, not an app.
            try {
                startPanels()
            } catch (e: Exception) {
                Log.w(TAG, "The control panels could not start", e)
            }
            // What the panels read of the screen: RX1's view and the tab up.
            tellSpectrumLook()
            tellScreen()
            startPolling()
            startChatPolling()
            watchNetwork()
        } catch (e: Exception) {
            initError = e.message ?: "Unknown error"
            Log.e(TAG, "Failed to create SdrBridge", e)
            _state.value = SdrUiState(initError = initError)
        }
    }

    /**
     * After a network switch the relay connection waits for the new network on a
     * short ladder of retries. Only the phone knows the moment that network is
     * there, so it says so: the relay side then tries at once instead of at the
     * next step (measured 2026-10-04: up to half a second of waiting too long).
     * A failure here costs only that speed-up, never the connection - its own try.
     */
    private fun watchNetwork() {
        try {
            val cm = getApplication<Application>().getSystemService(ConnectivityManager::class.java) ?: return
            val callback = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    // Another default network than before - not the first report
                    // when the callback is registered: the relay session still
                    // runs over the old one and starts again on this one (build 186).
                    val before = defaultNetwork
                    defaultNetwork = network
                    if (before != null && before != network) {
                        bridge?.networkChanged()
                    }
                    bridge?.networkAvailable()
                }
            }
            cm.registerDefaultNetworkCallback(callback)
            networkCallback = callback
        } catch (e: Exception) {
            Log.w(TAG, "Network events not available: reconnecting after a switch uses the retry ladder only", e)
        }
    }

    private fun stopWatchingNetwork() {
        val callback = networkCallback ?: return
        networkCallback = null
        try {
            getApplication<Application>().getSystemService(ConnectivityManager::class.java)
                ?.unregisterNetworkCallback(callback)
        } catch (e: Exception) {
            Log.w(TAG, "Network callback could not be unregistered", e)
        }
    }

    // ---- the chat ---------------------------------------------------------

    private fun startChatPolling() {
        chatPollingJob = viewModelScope.launch(Dispatchers.IO) {
            while (isActive) {
                try {
                    val c = bridge?.chatState(chatScreenOpen, chatScreenOpen && chatLookedAt)
                    if (c != null) {
                        _chatState.value = ChatUiState(
                            offline = when (c.offlineReason.toInt()) {
                                1 -> ChatOffline.NoRelay
                                2 -> ChatOffline.NoTicket
                                3 -> ChatOffline.Unreachable
                                else -> ChatOffline.None
                            },
                            consentKnown = c.consentKnown,
                            consented = c.consented,
                            displayName = c.displayName,
                            unread = c.unread.toInt(),
                            error = c.error,
                            messages = c.messages.map {
                                ChatMessageUi(
                                    id = it.id,
                                    at = it.at,
                                    name = it.name,
                                    body = it.body,
                                    replyName = it.replyName,
                                    replyText = it.replyText,
                                    edited = it.edited,
                                    mine = it.mine,
                                    canEdit = it.canEdit,
                                )
                            },
                            answers = c.answers.map {
                                ChatAnswerUi(id = it.id, at = it.at, body = it.body)
                            },
                        )
                    }
                } catch (e: Exception) {
                    // A chat that cannot be asked is not a reason to stop asking:
                    // the relay comes and goes, and so does its ticket.
                    Log.w(TAG, "chat poll failed: ${e.message}")
                }
                delay(1000)
            }
        }
    }

    /** Told by the UI while the app is in front (RESUMED) with the chat showing. */
    fun setChatLookedAt(looked: Boolean) {
        chatLookedAt = looked
    }

    /** Told by the UI which screen is showing; steers how briskly the chat polls. */
    fun setChatScreenOpen(open: Boolean) {
        // Read is no longer "opened": the shared chat model marks it read once
        // the newest messages have been on screen for five seconds, for every
        // client of the station.
        chatScreenOpen = open
    }

    fun chatConsent(displayName: String) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatConsent(displayName) }
    }

    /** `replyTo` 0 means the message answers nothing. */
    fun chatSend(body: String, replyTo: Long = 0) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatSend(body, replyTo) }
    }

    fun chatEdit(id: Long, body: String) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatEdit(id, body) }
    }

    fun chatLeave(deleteMessages: Boolean) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatLeave(deleteMessages) }
    }

    fun chatMarkRead() {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatMarkRead() }
    }

    /**
     * Build the attachment for a problem report: this app's own log and its
     * settings, cleaned by the same rules the desktop uses.
     *
     * Read here and handed to the screen rather than gathered at send time,
     * because what is sent has to be what the reporter read. Returns a line
     * saying so if there is nothing to attach - a report that explains little
     * should not look like one that arrived damaged.
     */
    suspend fun chatBuildAttachment(): String = withContext(Dispatchers.IO) {
        // Timed and sized in the log: "the app went slow while I was sending"
        // is not something anyone can act on, and two numbers are.
        val started = System.currentTimeMillis()
        val log = try {
            // An app may read its own log and no other; that is exactly what is
            // wanted here, and it needs no permission.
            //
            // Filtered to this app's own tags, and not merely to its process.
            // A process filter alone returns what the Android framework says
            // about the app - window insets, input method, renderer chatter -
            // and there is so much of it that our own lines are a rounding
            // error: the first real Android report came back with a log of
            // ViewRootImpl messages and not one line from ThetisLink itself
            // (2026-08-12). `*:S` silences the rest; AndroidRuntime is kept at
            // error level, because that is where a crash lands.
            val p = Runtime.getRuntime().exec(
                arrayOf(
                    "logcat", "-d", "-v", "time", "--pid=" + android.os.Process.myPid(),
                    "ThetisLink:V",       // the Rust side (android_logger)
                    "SdrViewModel:V",     // the bridge and its polling
                    "MainScreen:V",
                    "AudioRouting:V",
                    "MidiController:V",
                    "ThetisLinkMdns:V",
                    "AndroidRuntime:E",   // crashes
                    "*:S",
                ),
            )
            val text = p.inputStream.bufferedReader().use { it.readText() }
            p.waitFor()
            text
        } catch (e: Exception) {
            Log.w(TAG, "could not read own log: ${e.message}")
            ""
        }
        // The system log holds only what has not been evicted yet, and on a
        // busy phone that is minutes. Our own file holds the rest, so a fault
        // reproduced this morning is still in the report this evening. The
        // system log goes first: what gets trimmed to fit is trimmed from the
        // front, and the end of our own file is the part worth keeping
        // (2026-08-17).
        // Phone-sized, and that is the design. The desktop attaches up to a
        // megabyte because a desktop can show you a megabyte before you send
        // it; a phone cannot. The preview IS the safeguard - what you read is
        // what goes - so the attachment has to stay something a phone can lay
        // out. Unbounded it froze the app hard enough for Android to offer to
        // close it, with a real ANR window (2026-08-17).
        //
        // Fifty thousand characters is roughly six hundred lines of our own
        // log: far more than the system log still holds by the time anyone
        // goes looking.
        val kept = try {
            val whole = uniffi.sdr_remote.logTail()
            if (whole.length > KEPT_LOG_BUDGET) whole.takeLast(KEPT_LOG_BUDGET) else whole
        } catch (e: Throwable) {
            "(no log file: ${e.message})"
        }
        val trimmed = if (log.length > SYSTEM_LOG_BUDGET) log.takeLast(SYSTEM_LOG_BUDGET) else log
        val bothLogs = trimmed + "\n---- kept log ----\n" + kept

        val prefs = getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE)
        // The same key=value shape the desktop's settings file has, so the one
        // allowlist on the Rust side can judge both.
        val settings = prefs.all.entries
            .sortedBy { it.key }
            .joinToString("\n") { "${it.key}=${it.value}" }
        val built = bridge?.chatBuildAttachment(bothLogs, settings) ?: ""
        val out = if (built.length > ATTACHMENT_MAX) {
            "(shortened: the first " + ((built.length - ATTACHMENT_MAX) / 1024) +
                "kB were left out to keep this readable)" + "\n" +
                built.takeLast(ATTACHMENT_MAX)
        } else {
            built
        }
        Log.i(TAG, "attachment: " + (out.length / 1024) + "kB from " +
            (trimmed.length / 1024) + "kB system log + " + (kept.length / 1024) +
            "kB kept log, in " + (System.currentTimeMillis() - started) + "ms")
        out
    }

    /**
     * Report a problem in your own words, with the attachment that was on
     * screen (empty when the box was not ticked).
     */
    /** Fold an administrator answer away, and remember it across restarts. */
    fun chatDismissAnswer(id: Long) {
        val b = bridge ?: return
        b.chatDismissAnswer(id)
        getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE)
            .edit()
            .putString("chat_answers_seen", b.chatSeenIds().joinToString(","))
            .apply()
    }

    fun chatReport(note: String, attachment: String, attachServer: Boolean) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatReport(note, attachment, attachServer) }
    }

    /** Ask the connected server for its log, for a problem report. */
    fun chatRequestServerReport() {
        viewModelScope.launch(Dispatchers.IO) { bridge?.chatRequestServerReport() }
    }

    /** The server's log for a report, as far as it arrived; null without a bridge. */
    suspend fun chatServerReport(): ServerReportUi? = withContext(Dispatchers.IO) {
        bridge?.chatServerReport()?.let {
            ServerReportUi(it.connected, it.text, it.failed, it.have, it.parts)
        }
    }

    /**
     * Why a report would go without the server's log: empty when it carries it,
     * otherwise "no_server", "left_out" or "incomplete" (the shared rule).
     */
    suspend fun chatReportMissing(attachServer: Boolean): String = withContext(Dispatchers.IO) {
        bridge?.chatReportMissing(attachServer) ?: "no_server"
    }

    private fun startPolling() {
        pollingJob = viewModelScope.launch(Dispatchers.Default) {
            while (isActive) {
                delay(33) // ~30fps
                try {
                    // The TUNE button's waits and its PA run here, for as long
                    // as the app does, not only while its screen is shown.
                    bridge?.thetisTuneTick()
                    val tune = bridge?.thetisTuneButton()
                    val s = bridge?.getState() ?: continue
                    // On disconnect, reset the subscription state (the server forgets subs);
                    // on (re)connect, subscribe again according to the window/active state.
                    // A new session on a link that never went down: the server
                    // authenticated us again (a restart inside the time-out, a
                    // network switch). Everything the old session left here goes
                    // the way it goes when the link dies - BEFORE the connected
                    // branch below, so it subscribes again in this same poll.
                    if (s.sessionGeneration != sessionGenerationSeen) {
                        sessionGenerationSeen = s.sessionGeneration
                        sessionGone("New session")
                    }
                    if (!s.connected) {
                        sessionGone("Connection lost")
                    } else if (!wasConnected) {
                        wasConnected = true
                        updateYaesuSubscriptions()
                    }
                    // The measurement's readings run while the engine writes a file
                    // - also when it ends one by itself (build 182).
                    bridge?.let { networkMeter.follow(s.measurementFile != null, it) }
                    // A refusal means we are not transmitting, so stop
                    // believing we are. The red on this button is local and
                    // optimistic - deliberately, so a press needs no round trip
                    // - and until now nothing took it back when the server said
                    // no. It took a second click to clear it.
                    if (s.pttDenied && ptt.asking() != null) {
                        // Which exit depends on WHO let go.
                        //
                        // Another client holding it lets a held control keep
                        // asking - it gets its turn. The server stepping off
                        // because the radio stopped, or is about to on its
                        // time-out timer, means the opposite: asking again walks
                        // straight back into it.
                        val target = ptt.asking()
                        if (s.pttReleasedByServer && target != null) {
                            Log.i(TAG, "Server released the PTT (radio stopped): releasing $target")
                            ptt.radioLeftTx(target)
                        } else {
                            Log.i(TAG, "PTT refused by the server: releasing")
                            ptt.refused()
                        }
                        pttEnded()
                    }
                    // The radio stopping is not read from its TX flag any more.
                    //
                    // That flag is a mixture of what the server optimistically set
                    // and what the radio answered, and the FT-991A's answer is
                    // unreliable - `yaesu/poll.rs` says so where it deliberately
                    // avoids it. The server decides now, because it knows the
                    // time-out from the EX menu, and says so through pttDenied with
                    // pttReleasedByServer set. Handled above.
                    // Through update, not a plain write: selectRadio runs on the main
                    // thread, and a choice made between this poll's read of
                    // selectedRadio and its write was put back (seen 2026-11-01).
                    _state.update { cur -> SdrUiState(
                        connected = s.connected,
                        route = s.route,
                        sessionGeneration = s.sessionGeneration,
                        pttDenied = s.pttDenied,
                        stationNotices = s.stationNotices,
                        canConnect = s.canConnect,
                        yaesu = YaesuUiState(
                            yaesuHeldByOther = s.yaesuHeldByOther,
                            yaesu2HeldByOther = s.yaesu2HeldByOther,
                            yaesuAudioPackets = s.yaesuAudioPackets.toLong(),
                            yaesuJitterMs = s.yaesuJitterMs,
                            yaesuBufferDepth = s.yaesuBufferDepth.toInt(),
                            yaesu2AudioPackets = s.yaesu2AudioPackets.toLong(),
                            yaesu2JitterMs = s.yaesu2JitterMs,
                            yaesu2BufferDepth = s.yaesu2BufferDepth.toInt(),
                            yaesuLabel = s.yaesuLabel,
                            yaesu2Label = s.yaesu2Label,
                            yaesuMicLevel = s.yaesuMicLevel,
                            yaesuConnected = s.yaesuConnected,
                            yaesuFreqA = s.yaesuFreqA.toLong(),
                            yaesuFreqB = s.yaesuFreqB.toLong(),
                            yaesuMode = s.yaesuMode.toInt(),
                            yaesuSmeter = s.yaesuSmeter.toInt(),
                            yaesuTxActive = s.yaesuTxActive,
                            yaesuPowerOn = s.yaesuPowerOn,
                            yaesuAfGain = s.yaesuAfGain.toInt(),
                            yaesuTxPower = s.yaesuTxPower.toInt(),
                            yaesuSquelch = s.yaesuSquelch.toInt(),
                            yaesuRfGain = s.yaesuRfGain.toInt(),
                            yaesuMicGain = s.yaesuMicGain.toInt(),
                            yaesuVfoSelect = s.yaesuVfoSelect.toInt(),
                            yaesuMemoryChannel = s.yaesuMemoryChannel.toInt(),
                            yaesuSplit = s.yaesuSplit,
                            yaesuScan = s.yaesuScan,
                            yaesuMemoryData = if (s.yaesuMemoryData.isNotEmpty()) {
                                _yaesuMemData.value = s.yaesuMemoryData
                                s.yaesuMemoryData
                            } else _yaesuMemData.value,
                            yaesuMenuData = if (s.yaesuMenuData.isNotEmpty()) {
                                _yaesuMenuData.value = s.yaesuMenuData
                                s.yaesuMenuData
                            } else _yaesuMenuData.value,
                            yaesu2MenuData = if (s.yaesu2MenuData.isNotEmpty()) {
                                _yaesu2MenuData.value = s.yaesu2MenuData
                                s.yaesu2MenuData
                            } else _yaesu2MenuData.value,
                            yaesuModel = s.yaesuModel.toInt(),
                            yaesuTunerState = s.yaesuTunerState.toInt(),
                            yaesuHiSwr = s.yaesuHiSwr,
                            yaesuTxPowerMax = s.yaesuTxPowerMax.toInt(),
                            yaesuFeatureToggles = s.yaesuFeatureToggles,
                            yaesuFeatureLevels = s.yaesuFeatureLevels.map { it.toInt() },
                            yaesuFeatureFreqs = s.yaesuFeatureFreqs.map { it.toInt() },
                            yaesu2Connected = s.yaesu2Connected,
                            yaesu2Model = s.yaesu2Model.toInt(),
                            yaesu2TunerState = s.yaesu2TunerState.toInt(),
                            yaesu2HiSwr = s.yaesu2HiSwr,
                            yaesu2TxPowerMax = s.yaesu2TxPowerMax.toInt(),
                            yaesu2FreqA = s.yaesu2FreqA.toLong(),
                            yaesu2FreqB = s.yaesu2FreqB.toLong(),
                            yaesu2Mode = s.yaesu2Mode.toInt(),
                            yaesu2Smeter = s.yaesu2Smeter.toInt(),
                            yaesu2TxActive = s.yaesu2TxActive,
                            yaesu2PowerOn = s.yaesu2PowerOn,
                            yaesu2AfGain = s.yaesu2AfGain.toInt(),
                            yaesu2TxPower = s.yaesu2TxPower.toInt(),
                            yaesu2Squelch = s.yaesu2Squelch.toInt(),
                            yaesu2RfGain = s.yaesu2RfGain.toInt(),
                            yaesu2MicGain = s.yaesu2MicGain.toInt(),
                            yaesu2VfoSelect = s.yaesu2VfoSelect.toInt(),
                            yaesu2MemoryChannel = s.yaesu2MemoryChannel.toInt(),
                            yaesu2Split = s.yaesu2Split,
                            yaesu2Scan = s.yaesu2Scan,
                            yaesu2MemoryData = if (s.yaesu2MemoryData.isNotEmpty()) {
                                _yaesu2MemData.value = s.yaesu2MemoryData
                                s.yaesu2MemoryData
                            } else _yaesu2MemData.value,
                            yaesu2FeatureToggles = s.yaesu2FeatureToggles,
                            yaesu2FeatureLevels = s.yaesu2FeatureLevels.map { it.toInt() },
                            yaesu2FeatureFreqs = s.yaesu2FeatureFreqs.map { it.toInt() },
                        ),
                        audioError = s.audioError,
                        authRejected = s.authRejected,
                        totpRequired = s.totpRequired,
                        connectStatusHeadline = s.connectStatusHeadline,
                        connectStatusAction = s.connectStatusAction,
                        connectStatusIsError = s.connectStatusIsError,
                        connectStatusIsAwaitingTotp = s.connectStatusIsAwaitingTotp,
                        serverBuildDiffers = s.serverBuildDiffers,
                        serverBuild = s.serverBuild,
                        measurementFile = s.measurementFile,
                        relayOnly = s.relayOnly,
                        forceTcp = s.forceTcp,
                        viaRelay = s.viaRelay,
                        pathShortPlain = s.pathShortPlain,
                        pathShortRed = s.pathShortRed,
                        pathName = s.pathName,
                        pathHint = s.pathHint,
                        pathCoupling = s.pathCoupling,
                        rttMs = s.rttMs.toInt(),
                        jitterMs = s.jitterMs,
                        bufferDepth = s.bufferDepth.toInt(),
                        rxPackets = s.rxPackets.toLong(),
                        vrx1AudioPackets = s.vrx1AudioPackets.toLong(),
                        vrx1JitterMs = s.vrx1JitterMs,
                        vrx1BufferDepth = s.vrx1BufferDepth.toInt(),
                        vrx2AudioPackets = s.vrx2AudioPackets.toLong(),
                        vrx2JitterMs = s.vrx2JitterMs,
                        vrx2BufferDepth = s.vrx2BufferDepth.toInt(),
                        lossPercent = s.lossPercent.toInt(),
                        downKbps = s.downKbps.toInt(),
                        upKbps = s.upKbps.toInt(),
                        dxSpotsEnabled = s.dxSpotsEnabled,
                        dxClusterAvailable = s.dxClusterAvailable,
                        captureLevel = s.captureLevel,
                        micInputClip = s.micInputClip,
                        playbackLevel = s.playbackLevel,
                        frequencyHz = s.frequencyHz.toLong(),
                        frequencyRx2Hz = s.frequencyRx2Hz.toLong(),
                        mode = s.mode.toInt(),
                        smeter = s.smeter,
                        powerOn = s.powerOn,
                        txProfile = s.txProfile.toInt(),
                        nrLevel = s.nrLevel.toInt(),
                        nrText = s.nrText,
                        nrNext = s.nrNext.toInt(),
                        anfOn = s.anfOn,
                        nbLevel = s.nbLevel.toInt(),
                        diversityEnabled = s.diversityEnabled,
                        diversityPhase = s.diversityPhase,
                        diversityGainRx1 = s.diversityGainRx1,
                        diversityGainRx2 = s.diversityGainRx2,
                        diversityRef = s.diversityRef.toInt(),
                        diversitySource = s.diversitySource.toInt(),
                        diversityAutonullResult = s.diversityAutonullResult.toInt(),
                        driveLevel = s.driveLevel.toInt(),
                        rxAfGain = s.rxAfGain.toInt(),
                        rxVolumeSynced = s.rxVolumeSynced,
                        agcEnabled = s.agcEnabled,
                        otherTx = s.otherTx,
                        radioTransmits = s.radioTransmits,
                        meterTx = s.smeterTx,
                        autoRefPaused = s.autoRefPaused,
                        transmitting = ptt.asking() != null,
                        thetisTransmitting = ptt.asking() == PttTarget.THETIS,
                        filterLowHz = s.filterLowHz,
                        filterHighHz = s.filterHighHz,
                        thetisConfigured = s.thetisConfigured,
                        thetisStarting = s.thetisStarting,
                        radioTakesPower = s.radioTakesPower,
                        radioTakesShutdown = s.radioTakesShutdown,
                        radioTakesThetisAutostart = s.radioTakesThetisAutostart,
                        radioTakesDiversity = s.radioTakesDiversity,
                        radioSoftwareName = s.radioSoftwareName,
                        thetisTuneShown = tune?.shown ?: false,
                        thetisTuneWaiting = tune?.waiting ?: false,
                        thetisTuneCanPress = tune?.canPress ?: false,
                        thetisNotRunning = s.thetisNotRunning,
                        txProfileNames = s.txProfileNames,
                        spectrumBins = s.spectrumBins,
                        spectrumCenterHz = s.spectrumCenterHz.toLong(),
                        spectrumSpanHz = s.spectrumSpanHz.toLong(),
                        spectrumRefLevel = s.spectrumRefLevel.toInt(),
                        spectrumDbPerUnit = s.spectrumDbPerUnit.toInt(),
                        spectrumSequence = s.spectrumSequence.toInt(),
                        fullSpectrumBins = s.fullSpectrumBins,
                        fullSpectrumCenterHz = s.fullSpectrumCenterHz.toLong(),
                        fullSpectrumSpanHz = s.fullSpectrumSpanHz.toLong(),
                        fullSpectrumSequence = s.fullSpectrumSequence.toInt(),
                        amplitecConnected = s.amplitecConnected,
                        amplitecSwitchA = s.amplitecSwitchA.toInt(),
                        amplitecSwitchB = s.amplitecSwitchB.toInt(),
                        amplitecBOnAir = s.amplitecBOnAir,
                        tunePtt = s.tunePtt?.toInt(),
                        tuneKeySdr = s.tuneKeySdr,
                        tuneKeyYaesu1 = s.tuneKeyYaesu1,
                        tuneKeyYaesu2 = s.tuneKeyYaesu2,
                        amplitecLabels = s.amplitecLabels,
                        tunerConnected = s.tunerConnected,
                        tunerState = s.tunerState.toInt(),
                        tunerCanTune = s.tunerCanTune,
                        tunersLive = s.tunersLive,
                        speConnected = s.speConnected,
                        speState = s.speState.toInt(),
                        speBand = s.speBand.toInt(),
                        spePtt = s.spePtt,
                        spePowerW = s.spePowerW.toInt(),
                        speHeldPowerW = s.speHeldPowerW.toInt(),
                        speSwrX10 = s.speSwrX10.toInt(),
                        speTemp = s.speTemp.toInt(),
                        speWarning = s.speWarning.toInt(),
                        speAlarm = s.speAlarm.toInt(),
                        spePowerLevel = s.spePowerLevel.toInt(),
                        speAntenna = s.speAntenna.toInt(),
                        speInput = s.speInput.toInt(),
                        speVoltageX10 = s.speVoltageX10.toInt(),
                        speCurrentX10 = s.speCurrentX10.toInt(),
                        speAtuBypassed = s.speAtuBypassed,
                        speAvailable = s.speAvailable,
                        speActive = s.speActive,
                        rf2kConnected = s.rf2kConnected,
                        rf2kOperate = s.rf2kOperate,
                        rf2kBand = s.rf2kBand.toInt(),
                        rf2kFrequencyKhz = s.rf2kFrequencyKhz.toInt(),
                        rf2kTemperatureX10 = s.rf2kTemperatureX10.toInt(),
                        rf2kVoltageX10 = s.rf2kVoltageX10.toInt(),
                        rf2kCurrentX10 = s.rf2kCurrentX10.toInt(),
                        rf2kForwardW = s.rf2kForwardW.toInt(),
                        rf2kHeldPowerW = s.rf2kHeldPowerW.toInt(),
                        rf2kReflectedW = s.rf2kReflectedW.toInt(),
                        rf2kSwrX100 = s.rf2kSwrX100.toInt(),
                        rf2kMaxForwardW = s.rf2kMaxForwardW.toInt(),
                        rf2kMaxReflectedW = s.rf2kMaxReflectedW.toInt(),
                        rf2kMaxSwrX100 = s.rf2kMaxSwrX100.toInt(),
                        rf2kErrorState = s.rf2kErrorState.toInt(),
                        rf2kErrorText = s.rf2kErrorText,
                        rf2kAntennaType = s.rf2kAntennaType.toInt(),
                        rf2kAntennaNumber = s.rf2kAntennaNumber.toInt(),
                        rf2kTunerMode = s.rf2kTunerMode.toInt(),
                        rf2kTunerSetup = s.rf2kTunerSetup,
                        rf2kTunerLNh = s.rf2kTunerLNh.toInt(),
                        rf2kTunerCPf = s.rf2kTunerCPf.toInt(),
                        rf2kDriveW = s.rf2kDriveW.toInt(),
                        rf2kModulation = s.rf2kModulation,
                        rf2kMaxPowerW = s.rf2kMaxPowerW.toInt(),
                        rf2kDeviceName = s.rf2kDeviceName,
                        rf2kAvailable = s.rf2kAvailable,
                        rf2kActive = s.rf2kActive,
                        playbackLevelYaesu = s.playbackLevelYaesu,
                        paDriveWarning = s.paDriveWarning,
                        playbackLevelYaesu2 = s.playbackLevelYaesu2,
                        // Keep the chosen radio; fall back if it is not (yet) connected.
                        selectedRadio = run {
                            val sel = cur.selectedRadio
                            when {
                                sel == 1 && !s.yaesu2Connected && s.yaesuConnected -> 0
                                sel == 0 && !s.yaesuConnected && s.yaesu2Connected -> 1
                                else -> sel
                            }
                        },
                        ubConnected = s.ubConnected,
                        ubFrequencyKhz = s.ubFrequencyKhz.toInt(),
                        ubBand = s.ubBand.toInt(),
                        ubDirection = s.ubDirection.toInt(),
                        ubOffState = s.ubOffState,
                        ubMotorsMoving = s.ubMotorsMoving.toInt(),
                        ubMotorCompletion = s.ubMotorCompletion.toInt(),
                        ubFwMajor = s.ubFwMajor.toInt(),
                        ubFwMinor = s.ubFwMinor.toInt(),
                        ubAvailable = s.ubAvailable,
                        ubElementsMm = s.ubElementsMm.map { it.toInt() },
                        rotorConnected = s.rotorConnected,
                        rotorAngleX10 = s.rotorAngleX10.toInt(),
                        rotorRotating = s.rotorRotating,
                        rotorTargetX10 = s.rotorTargetX10.toInt(),
                        rotorAvailable = s.rotorAvailable,
                        dxSpots = s.dxSpots.map { spot ->
                            DxSpotInfo(
                                callsign = spot.callsign,
                                frequencyHz = spot.frequencyHz.toLong(),
                                mode = spot.mode,
                                spotter = spot.spotter,
                                comment = spot.comment,
                                ageSeconds = spot.ageSeconds.toInt(),
                                expirySeconds = spot.expirySeconds.toInt(),
                            )
                        },
                    ) }
                    // Auto-switch TX profile + Yaesu EQ on headset connect/disconnect
                    checkMicProfileSwitch()
                    checkYaesuEqAutoSwitch()
                    // Presence auto-correction: subscription/audio follow along when a
                    // radio drops out or comes back.
                    checkYaesuPresenceAutoSwitch()
                    syncThetisAutostart()
                    // Keep the engine's TX chain on the radio that is actually
                    // selected, regardless of which screen is composed.
                    syncTxChainForRadio()
                } catch (e: Exception) {
                    Log.e(TAG, "Polling error", e)
                }
            }
        }
    }

    /**
     * The local settings the engine needs, once, at app start.
     *
     * **Task A**, open since 2026-09-12. These four are engine-local: each sets one
     * variable in the client engine and none of them reaches the server, so the
     * engine keeps them across every reconnect and once is enough - but that once
     * has to happen.
     *
     * It did not. Android had three places that sent them and none of them was the
     * start of the app:
     *
     *  - the connect button on the main screen sent all four;
     *  - the connection edge sent the master volume and the mic gain again;
     *  - the connect button IN THE WIZARD sent nothing at all - so an operator
     *    setting the app up for the first time ran on the engine's defaults until
     *    he happened to touch a slider.
     *
     * That last one is why this is not cosmetic: the first connection a new user
     * makes is the one where nothing is as he left it, and it is also the bare
     * first run the video series is meant to show.
     *
     * Called from init, right after the bridge exists. No connection is needed -
     * that is the whole point of the distinction between this and a subscription.
     */
    private fun applyLocalSettingsAtStartup() {
        val prefs = getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE)
        val rx = LocalAudioPrefs.rxVolume(prefs)
        // Not the master, whatever the key is called. setLocalVolume routes this to
        // the VFO volumes; the engine's own master is left at its neutral 1.0 on
        // purpose, because since v2.7.0 it multiplies the Yaesu path too. Calling
        // it "master" in the log was wrong.
        val local = LocalAudioPrefs.localVolume(prefs)
        val tx = LocalAudioPrefs.txGain(prefs)
        val agc = LocalAudioPrefs.agcEnabled(prefs)
        setRxVolume(rx)
        setLocalVolume(local)
        setTxGain(tx)
        setAgcEnabled(agc)
        // There is no Kotlin test that can watch
        // this, so the proof that the saved settings reached the engine at startup -
        // and not at the first connect - is this line, before any "Connected".
        Log.i(
            TAG,
            "Startup settings -> engine: rx volume $rx, Thetis volume $local, tx gain $tx, TX AGC $agc"
        )
    }

    /** Push the selected radio's mic gain and compressor into the engine.
     *
     *  Same class of bug as the Thetis autostart: this used to be a
     *  LaunchedEffect inside the Yaesu tab, so switching radio while that tab
     *  was not composed left the engine on the PREVIOUS radio's mic gain and
     *  compressor - invisible, because opening the tab shows sliders read from
     *  the per-radio preferences, which then match nothing that is being sent.
     *  With TX in the path that is not a cosmetic mismatch, so it is driven from
     *  the state stream instead of from composition.
     *
     *  Values and preference keys are exactly the ones the sliders use
     *  (`thetislink_eq`), so the UI and the engine cannot disagree. */
    private fun syncTxChainForRadio() {
        // No parameter, and that is deliberate. It used to take one, read the
        // preferences for THAT radio, and then send through yaesuTxGainSel /
        // yaesuCompressor / yaesuTxAgc - every one of which routes on sel()
        // instead. The two agree today because the only caller passes sel(), but
        // reading one radio while sending to another is a defect waiting for a
        // second caller, and this patch was about to add a third control to it.
        val radio = sel()
        if (radio == lastTxChainRadio) return
        lastTxChainRadio = radio
        val prefs = getApplication<Application>()
            .getSharedPreferences(YaesuTxPrefs.STORE, Context.MODE_PRIVATE)
        sendTxChain(radio, prefs)
    }

    /** The stored TX chain of `radio` to the engine: the one place that sends it, for a
     *  radio switch, a preset load and a choice. The senders route on sel(); every
     *  caller passes the selected radio. */
    private fun sendTxChain(radio: Int, prefs: android.content.SharedPreferences) {
        val micGain = YaesuTxPrefs.micGain(prefs, radio)
        val comp = YaesuTxPrefs.compressor(prefs, radio)
        // The AGC belongs in this chain and was left behind in the screen: its
        // only push was a LaunchedEffect in ExternalDevicesScreen, so with that
        // screen closed the engine never heard about the switch at all.
        val txAgc = YaesuTxPrefs.txAgc(prefs, radio)
        Log.i(TAG, "TX chain -> radio $radio: mic gain $micGain, compressor ${comp.toInt()}, AGC $txAgc")
        yaesuTxGainSel(micGain)
        yaesuCompressor(comp.toInt())
        yaesuTxAgc(txAgc)
    }

    private fun syncThetisAutostart() {
        val on = getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, Context.MODE_PRIVATE)
            .getBoolean("thetis_autostart", false)
        val b = bridge ?: return
        if (thetisAutostartSent != on) {
            b.setThetisAutostart(on)
            thetisAutostartSent = on
        }
    }

    /** Track headset state for PTT-time TX profile switch.
     *  Does NOT send profile change: that happens only in setPtt(). */
    fun checkMicProfileSwitch() {
        lastHeadsetActive = audioRouting.headsetActive
    }

    /** Loads the preset that belongs to the SELECTED radio and the current audio
     *  route - its bands and, since build 38, its TX chain - stores and sends it,
     *  and tells the screen through [yaesuTxLoad].
     *
     *  Called on a headset change, on a presence auto-switch, and when the
     *  operator picks a radio - and, through the null starting value of
     *  lastHeadsetForEq, once on the first polling round in which a Yaesu is the
     *  operating radio. That last one is what makes it happen at startup.
     *
     *  NOT called on PTT. Two comments here said it was, including this one, and
     *  applyPttStartSideEffects does not call it - so a reader assumed every
     *  transmission would put it right. Corrected 2026-09-14. */
    private fun loadAssignedYaesuEqPreset() {
        // Same rule as the transmitter this serves: without a Thetis the switch is a
        // mute, and an operator transmitting with it off still wants his radio's own
        // EQ rather than whatever was last set.
        if (!yaesuIsTheOperatingRadio()) return
        val prefs = getApplication<Application>().getSharedPreferences(YaesuTxPrefs.STORE, android.content.Context.MODE_PRIVATE)
        val headsetNow = audioRouting.headsetActive
        val radio = sel()
        // Preset assigned per radio (slot-specific key): each radio its own choice.
        val presetName = YaesuTxPrefs.assignedPreset(prefs, radio, headsetNow)
        // A preset only writes the stored settings; it does not send them. The
        // sending happens in ONE place below, so the engine can never be told the
        // EQ is on without being told which curve.
        val preset = if (presetName.isNotBlank()) YaesuTxPrefs.preset(prefs, presetName) else null
        if (presetName.isNotBlank() && preset == null) Log.w(TAG, "EQ preset '$presetName' not found or unreadable")
        if (preset != null) YaesuTxPrefs.applyPreset(prefs, radio, preset)
        // Enable EQ when headset is active OR when a preset is assigned for this radio.
        val enableEq = headsetNow || presetName.isNotBlank()
        // The bands, ALWAYS, and before the switch.
        //
        // This used to send them only inside the preset branch. With a headset
        // connected and no preset assigned the EQ therefore went on while the
        // engine kept whatever curve it had - the previous radio's, or flat since
        // startup - and the screen showed the stored sliders beside it, so the UI
        // and the engine disagreed with nothing to show it.
        //
        // That is the same defect syncTxChainForRadio was written to fix for mic
        // gain and the compressor, in this same file; the EQ sat a screen's width
        // away and was not taken along. The preferences are the single source now:
        // a preset writes them, this reads them.
        //
        // Before the switch and not after, so the engine is never briefly on with
        // the wrong curve.
        // Through YaesuTxPrefs, which carries the fallback on the older shared key
        // that the sliders have always used. Read straight from the slot key this
        // sent five zeros to anyone whose curve predates the per-radio keys - and
        // since the bands go before the switch, that would have replaced a good
        // engine state with a flat one.
        //
        // Reading straight after the apply() above is safe: SharedPreferences
        // updates its in-memory map synchronously and only the disk write is
        // deferred, so a preset written a few lines up is already visible here.
        val bands = YaesuTxPrefs.bands(prefs, radio)
        if (enableEq) {
            for (i in 0..4) yaesuEqBandSel(i, bands[i])
        }
        yaesuEqEnabledSel(enableEq)
        YaesuTxPrefs.setEqEnabled(prefs, radio, enableEq)
        if (preset?.chain != null) sendTxChain(radio, prefs)
        // There is no Kotlin test harness, so
        // the proof that the right curve left the app is this line in a field log.
        // The bands are in it for that reason - "EQ on" without them says nothing
        // about what was actually sent.
        Log.i(
            TAG,
            "Yaesu EQ loaded (radio=$radio, headset=$headsetNow, preset=$presetName, on=$enableEq, " +
                "chain=${preset?.chain ?: "kept"}, " +
                if (enableEq) {
                    // Locale.ROOT and a separator that is not a decimal comma.
                    // The first field log of this line read
                    // "bands sent=-4,4,-1,8,2,9,7,6,12,0" - ten numbers where there
                    // are five, because "%.1f".format uses the device locale and
                    // this phone writes -4,4 for -4.4. The whole reason the values
                    // are in the line is to be able to read them.
                    "bands sent=${bands.joinToString(" ") { String.format(java.util.Locale.ROOT, "%.1f", it) }} dB)"
                } else {
                    "bands not sent: EQ off)"
                }
        )
        publishYaesuTxLoad(radio, presetName)
    }

    /** Tells the screen a preset was loaded for `radio`. */
    private fun publishYaesuTxLoad(radio: Int, preset: String) {
        _yaesuTxLoad.value = YaesuTxLoad(radio = radio, preset = preset, seq = yaesuTxLoadSeq.incrementAndGet())
    }

    /** The operator picks a preset on the Yaesu screen: its bands and, when it has
     *  one, its TX chain go to the selected radio, stored and sent, the same way a
     *  headset change does it. The EQ switch stays as it is. */
    fun chooseYaesuPreset(name: String) {
        val prefs = getApplication<Application>().getSharedPreferences(YaesuTxPrefs.STORE, android.content.Context.MODE_PRIVATE)
        val radio = sel()
        val preset = YaesuTxPrefs.preset(prefs, name)
        if (preset == null) {
            Log.w(TAG, "Yaesu preset chosen (radio=$radio, preset=$name): not found or unreadable, nothing changed")
            return
        }
        YaesuTxPrefs.applyPreset(prefs, radio, preset)
        for (i in 0..4) yaesuEqBandSel(i, preset.bands[i])
        if (preset.chain != null) sendTxChain(radio, prefs)
        Log.i(TAG, "Yaesu preset chosen (radio=$radio, preset=$name, chain=${preset.chain ?: "kept"})")
        publishYaesuTxLoad(radio, name)
    }

    /** Auto-load the Yaesu EQ when the audio route (BT headset <-> phone mic)
     *  changes - and, because lastHeadsetForEq starts as null, once on the first
     *  round in which a Yaesu is the operating radio. That null is not an
     *  accident to be tidied away: it is what loads the EQ at startup. */
    private fun checkYaesuEqAutoSwitch() {
        if (!yaesuIsTheOperatingRadio()) return
        val headsetNow = audioRouting.headsetActive
        if (headsetNow != lastHeadsetForEq) {
            loadAssignedYaesuEqPreset()
        }
        lastHeadsetForEq = headsetNow
    }

    /**
     * Measurement mode: every audio arrival and round trip to a
     * file. A new file each time it is switched on, in the app's own folder on
     * shared storage (Android/data/com.sdrremote/files/meting), so it can be
     * fetched without root - the log in filesDir cannot.
     */
    fun setMeasurement(on: Boolean) {
        val app = getApplication<Application>()
        val dir = app.getExternalFilesDir("meting") ?: java.io.File(app.filesDir, "meting")
        bridge?.setMeasurement(if (on) dir.absolutePath else null)
        // The cell, signal and GPS readings follow the engine's state in the
        // poll, not this button (build 182).
    }

    /** "Relay only" from the measurement screen (build 137). */
    fun setRelayOnly(on: Boolean) {
        bridge?.setRelayOnly(on)
    }

    /** "Force TCP" from the measurement screen (build 146). */
    fun setForceTcp(on: Boolean) {
        bridge?.setForceTcp(on)
    }

    fun connect(addr: String, password: String = "") {
        bridge?.connect(addr, password)
        AudioService.start(getApplication())
        audioRouting.start()
    }

    fun sendTotpCode(code: String) {
        bridge?.sendTotpCode(code)
    }

    fun disconnect() {
        // First, because everything below makes transmitting meaningless and a
        // press held over a disconnect is a press nobody can release: the
        // button only ever reports changes. Before this, the function was
        // no safety net for PTT at all.
        blePtt?.releaseHeld("server disconnect")
        bridge?.disconnect()
        audioRouting.stop()
        AudioService.stop(getApplication())
    }

    // Yaesu FT-991A
    fun yaesuEnable(on: Boolean) {
        _yaesuMode.value = on
        val prefs = getApplication<Application>().getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
        viewModelScope.launch(Dispatchers.IO) {
            if (on) {
                // First enable Yaesu stream, then mute local Thetis audio (not server-wide)
                bridge?.yaesuEnable(true)
                bridge?.yaesuReadMemories()
                delay(200)
                muteThetisLocally(true)
                bridge?.enableSpectrum(false)
            } else {
                // Thetis audible again. The master is left alone - it belongs to the
                // operator, not to this switch.
                muteThetisLocally(false)
                bridge?.enableSpectrum(true)
                bridge?.setSpectrumFps(prefs.getInt("spectrum_fps", 15).toUByte())
                bridge?.setSpectrumMaxBins(2048u) // otherwise the default (high) bin count → a high data rate
                sendSavedRogerBeep()
                delay(200)
                bridge?.yaesuEnable(false)
            }
        }
    }
    fun yaesuPtt(on: Boolean) { bridge?.yaesuPtt(on) }
    fun yaesuVolume(vol: Float) { bridge?.yaesuVolume(vol) }
    fun yaesuSelectVfo(vfo: Int) { bridge?.yaesuSelectVfo(vfo.toUByte()) }
    fun yaesuRecallMemory(ch: Int) { bridge?.yaesuRecallMemory(ch.toUShort()) }
    fun yaesuFreq(hz: Long) { bridge?.yaesuFreq(hz.toULong()) }
    fun yaesuMode(mode: Int) { bridge?.yaesuMode(mode.toUByte()) }
    fun yaesuButton(id: Int) { bridge?.yaesuButton(id.toUShort()) }
    // The EQ routes to the selected radio (it was always radio 1, so the EQ did
    // nothing on the FTX-1 / radio 2). The engine keeps a separate EQ per radio
    // (yaesu_eq / yaesu2_eq).
    fun yaesuEqBandSel(band: Int, gainDb: Float) {
        if (sel() == 1) bridge?.yaesu2EqBand(band.toUByte(), gainDb) else bridge?.yaesuEqBand(band.toUByte(), gainDb)
    }
    fun yaesuEqEnabledSel(on: Boolean) {
        if (sel() == 1) bridge?.yaesu2EqEnabled(on) else bridge?.yaesuEqEnabled(on)
    }
    // Client-side TX chain (shared by both radios, same microphone): compressor 0-100
    // plus an AGC toggle. Compressor and AGC are per radio (the engine has a separate
    // chain per slot): route to the selected radio, like the EQ (*Sel).
    fun yaesuCompressor(level: Int) {
        if (sel() == 1) bridge?.yaesu2Compressor(level.toUByte()) else bridge?.yaesuCompressor(level.toUByte())
    }
    fun yaesuTxAgc(on: Boolean) {
        if (sel() == 1) bridge?.yaesu2TxAgc(on) else bridge?.yaesuTxAgc(on)
    }

    // ── Radio selection & audio routing (Android operates one Yaesu radio at a time) ──
    // Both slots are subscribed after connect (discovery). "Yaesu active" and the selector
    // handle the audio purely through volume (only the active and chosen radio audible) plus a Thetis mute.
    private fun sel(): Int = _state.value.selectedRadio

    /** This client transmits, or asked to: the PTT asked for now (`SdrUiState.transmitting` is its poll). */
    private fun transmittingNow(): Boolean = ptt.asking() != null

    /** Only the active and selected Yaesu is audible; the other one (and both when inactive) stays silent. */
    private fun applyYaesuAudio() {
        val active = _yaesuMode.value
        val s = sel()
        val targetVolume = if (pttSpeakerMuted) 0f else yaesuVol
        val v0 = if (active && s == 0) targetVolume else 0f
        val v1 = if (active && s == 1) targetVolume else 0f
        // Diagnosis: audible level meters with no sound means this product is zero
        // somewhere. Print every factor rather than reason about which one it is.
        Log.i(TAG, "applyYaesuAudio active=$active sel=$s yaesuVol=$yaesuVol " +
                   "pttMuted=$pttSpeakerMuted -> slot0=$v0 slot1=$v1")
        bridge?.yaesuVolume(v0)
        bridge?.yaesu2Volume(v1)
    }

    /** Yaesu window open or closed (data saving): open -> subscribe to the selected,
     *  present radio; closed -> only an actively listened radio stays, the rest off. */
    fun setYaesuWindowOpen(open: Boolean) {
        if (yaesuWindowOpen == open) return
        yaesuWindowOpen = open
        updateYaesuSubscriptions()
    }

    /** One stream (data saving): subscribe
     *  ONLY the selected radio, and only when it is present (presence arrives
     *  separately through YaesuPresence, not through the stream) and the window is
     *  open or that radio is actually being listened to. The selector leans on
     *  presence rather than on a subscription, so "subscribe to both for the
     *  selector" is no longer needed. Reports only on a change. */
    private fun updateYaesuSubscriptions() {
        val active = _yaesuMode.value
        val s = sel()
        val st = _state.value
        val want0 = (s == 0) && st.yaesu.yaesuConnected && (yaesuWindowOpen || active)
        val want1 = (s == 1) && st.yaesu.yaesu2Connected && (yaesuWindowOpen || active)
        viewModelScope.launch(Dispatchers.IO) {
            val changed = (want0 != subbed0) || (want1 != subbed1)
            if (want0 != subbed0) {
                subbed0 = want0
                if (want0) { bridge?.yaesuVolume(0f); bridge?.yaesuEnable(true); bridge?.yaesuReadMemories() }
                else bridge?.yaesuEnable(false)
            }
            if (want1 != subbed1) {
                subbed1 = want1
                if (want1) { bridge?.yaesu2Volume(0f); bridge?.yaesu2Enable(true); bridge?.yaesu2ReadMemories() }
                else bridge?.yaesu2Enable(false)
            }
            // L5: the one-stream invariant is observable (at most one of the two true) plus an accidental switch.
            if (changed) Log.i(TAG, "Yaesu sub slot0=$want0 slot1=$want1 (sel=$s active=$active)")
            applyYaesuAudio()
        }
    }

    /** Presence auto-correction: the selectedRadio field is already remapped in the
     *  corrected when the selected radio drops out and the other is present. With
     *  one stream the subscription and audio have to switch along at that point.
     *  Runs every poll but acts only on a real change (no coroutine spam). */
    private fun checkYaesuPresenceAutoSwitch() {
        val st = _state.value
        val sel = st.selectedRadio
        val p0 = st.yaesu.yaesuConnected
        val p1 = st.yaesu.yaesu2Connected
        if (sel != prevYaesuSel || p0 != prevPresent0 || p1 != prevPresent1) {
            val selChanged = sel != prevYaesuSel
            prevYaesuSel = sel
            prevPresent0 = p0
            prevPresent1 = p1
            updateYaesuSubscriptions() // (holds the presence gate; none present → no streams)
            applyYaesuAudio()
            // On an (automatic) radio change, also load the new radio's EQ from storage, just
            // as manual selectRadio() does.
            if (selChanged) loadAssignedYaesuEqPreset()
        }
    }

    /** RX1's spectrum view as the panels hold it. */
    private data class SpectrumLook(
        val zoom: Float, val pan: Float, val ref: Float, val range: Float, val contrast: Float,
        val autoRef: Boolean, val allowBelow2x: Boolean,
    )

    private fun spectrumLook() = SpectrumLook(
        spectrumZoomState.floatValue, spectrumPanState.floatValue, spectrumRefState.floatValue,
        spectrumRangeState.floatValue, waterfallContrastState.floatValue, autoRefEnabledState.value,
        allowZoomBelow2xState.value,
    )


    /** Each value of the view the app changes, to the panels, from the start on. */
    private fun tellSpectrumLook() {
        viewModelScope.launch {
            snapshotFlow { spectrumLook() }.collect { v ->
                val a = lookAgreed
                val b = bridge ?: return@collect
                val told = listOf(
                    SpectrumValue.ZOOM to v.zoom.takeIf { a == null || it != a.zoom },
                    SpectrumValue.PAN to v.pan.takeIf { a == null || it != a.pan },
                    SpectrumValue.REF to v.ref.takeIf { a == null || it != a.ref },
                    SpectrumValue.RANGE to v.range.takeIf { a == null || it != a.range },
                    SpectrumValue.CONTRAST to v.contrast.takeIf { a == null || it != a.contrast },
                )
                b.setPhoneView(
                    told[0].second,
                    told[1].second,
                    told[2].second,
                    told[3].second,
                    told[4].second,
                    v.autoRef.takeIf { a == null || it != a.autoRef },
                    v.allowBelow2x.takeIf { a == null || it != a.allowBelow2x },
                    v.autoRef,
                )
                // An automatic reference does not count, as in Rust: it never outdates a panel's.
                for ((what, value) in told) if (value != null && !(what == SpectrumValue.REF && v.autoRef)) lookTold[what.ordinal]++
                lookAgreed = v
            }
        }
    }

    /**
     * One value of RX1's view as a panel set it: shown and kept as the screen's slider keeps it, that
     * value only; a reference also ends the automatic one, as on the desktop.
     */
    private fun panelSpectrumSet(what: SpectrumValue, value: Float, appTold: UInt) {
        val agreed = lookAgreed ?: spectrumLook()
        // The app's own value is the newer one: told after the panel set this (Rust had heard it
        // fewer times), or changed here and not told yet; an automatic reference is neither.
        val mine = spectrumLook()
        val changedHere = when (what) {
            SpectrumValue.ZOOM -> mine.zoom != agreed.zoom
            SpectrumValue.PAN -> mine.pan != agreed.pan
            SpectrumValue.REF -> mine.ref != agreed.ref && !mine.autoRef
            SpectrumValue.RANGE -> mine.range != agreed.range
            SpectrumValue.CONTRAST -> mine.contrast != agreed.contrast
        }
        if (lookTold[what.ordinal].toUInt() != appTold || changedHere) {
            Log.i(TAG, "Panels: RX1's spectrum $what from a panel, older than the app's, not shown")
            return
        }
        val edit = viewPrefs.edit()
        lookAgreed = when (what) {
            SpectrumValue.ZOOM -> {
                spectrumZoomState.floatValue = value
                edit.putFloat("spectrum_zoom", value)
                agreed.copy(zoom = value)
            }
            SpectrumValue.PAN -> {
                spectrumPanState.floatValue = value
                edit.putFloat("spectrum_pan", value)
                agreed.copy(pan = value)
            }
            SpectrumValue.REF -> {
                spectrumRefState.floatValue = value
                autoRefEnabledState.value = false
                edit.putFloat("spectrum_ref", value).putBoolean("auto_ref_enabled", false)
                agreed.copy(ref = value, autoRef = false)
            }
            SpectrumValue.RANGE -> {
                spectrumRangeState.floatValue = value
                edit.putFloat("spectrum_range", value)
                agreed.copy(range = value)
            }
            SpectrumValue.CONTRAST -> {
                waterfallContrastState.floatValue = value
                edit.putFloat("waterfall_contrast", value)
                uniffi.sdr_remote.bandOf(_state.value.frequencyHz.toULong())?.let { edit.putFloat("wf_contrast_$it", value) }
                agreed.copy(contrast = value)
            }
        }
        edit.apply()
    }

    /** A tab of the screen: devices or not, the chat over it, the device tab, and the radio chosen. */
    private data class TabShown(val devices: Boolean, val chat: Boolean, val subTab: Int, val radio: Int)

    private fun tabShown() = TabShown(showDevicesState.value, showChatState.value, deviceSubTabState.intValue, sel())

    /** Whether radio [slot] is there to be chosen. */
    private fun radioConnected(slot: Int): Boolean =
        if (slot == 0) _state.value.yaesu.yaesuConnected else _state.value.yaesu.yaesu2Connected

    /** Whether showing [tab] asks for its radio: another radio, or a radio's own (Yaesu) tab. */
    private fun needsRadio(tab: TabShown): Boolean =
        tab.radio != sel() || (tab.devices && !tab.chat && tab.subTab == YAESU_DEVICE_TAB)

    /** A tab shown, and its radio chosen as the radio buttons choose it: false when that is refused. */
    private fun show(tab: TabShown): Boolean {
        if (needsRadio(tab) && !radioConnected(tab.radio)) return false
        if (sel() != tab.radio) {
            selectRadio(tab.radio)
            if (sel() != tab.radio) return false
        }
        showDevicesState.value = tab.devices
        showChatState.value = tab.chat
        deviceSubTabState.intValue = tab.subTab
        return true
    }


    /** The screen as the panels read it: the tab up and the radio of the Yaesu tab, from the start on. */
    private fun tellScreen() {
        viewModelScope.launch {
            snapshotFlow { tabShown() }
                .combine(_state.map { it.selectedRadio }.distinctUntilChanged()) { _, _ -> }
                .collect {
                    // As it is now, not as either flow told it: a key changes the radio and then the
                    // tab, and the one between (the old tab, the new radio) is no tab by hand.
                    val tab = tabShown()
                    val radio = tab.radio
                    // Any other tab or radio, by hand: the way back is gone.
                    if (tabBeforeKey?.second != tab) tabBeforeKey = null
                    val screen = when {
                        tab.chat -> PhoneScreen.CHAT
                        !tab.devices -> PhoneScreen.RADIO
                        tab.subTab == YAESU_DEVICE_TAB -> PhoneScreen.YAESU
                        else -> PhoneScreen.DEVICES
                    }
                    bridge?.setPhoneScreen(screen, radio.toUByte())
                }
        }
    }

    /**
     * A panel's window key: the tab of RX1 (the radio tab) or of a radio (the Yaesu tab with that
     * radio), or, when that shows already, the tab and radio the key left. A radio is chosen as the
     * radio buttons choose it, so not while this client transmits.
     */
    private fun panelWindowKey(screen: PhoneScreen, radio: Int) {
        val now = tabShown()
        val shows = when (screen) {
            PhoneScreen.RADIO -> !now.devices && !now.chat
            PhoneScreen.YAESU -> now.devices && !now.chat && now.subTab == YAESU_DEVICE_TAB && sel() == radio
            else -> return
        }
        val name = if (screen == PhoneScreen.RADIO) "RX1" else "Radio ${radio + 1}"
        if (shows) {
            val before = tabBeforeKey
            // The way back holds only while the screen is as the key left it.
            if (before != null && before.second != now) {
                Log.i(TAG, "Panels: the $name window key: the tab before is gone")
                tabBeforeKey = null
            }
            val back = tabBeforeKey?.first
            if (back == null) {
                Log.i(TAG, "Panels: the $name window key: shown already, no tab to go back to")
                return
            }
            if (needsRadio(back) && !radioConnected(back.radio)) {
                Log.i(TAG, "Panels: the $name window key: radio not connected")
                tabBeforeKey = null
                return
            }
            if (!show(back)) {
                Log.i(TAG, "Panels: the $name window key: radio not switched back")
                return
            }
            Log.i(TAG, "Panels: the $name window key: back to the tab before")
            tabBeforeKey = null
            return
        }
        val to = if (screen == PhoneScreen.RADIO) now.copy(devices = false, chat = false) else TabShown(true, false, YAESU_DEVICE_TAB, radio)
        if (needsRadio(to) && !radioConnected(to.radio)) {
            Log.i(TAG, "Panels: the $name window key: radio not connected")
            return
        }
        if (!show(to)) {
            Log.i(TAG, "Panels: the $name window key: radio not switched")
            return
        }
        Log.i(TAG, "Panels: the $name window key: shown")
        tabBeforeKey = now to to
    }

    /**
     * A panel's Yaesu audio key, decided here on the main thread against what the app does now, so
     * two presses before an answer are on and off: listening to that radio already, back to Thetis;
     * else that radio chosen and listened to, as the Yaesu switch here. Nothing while this client
     * transmits: a key on a panel is easily touched, and EQ and volume would change mid-TX.
     */
    private fun panelYaesuAudioKey(slot: Int) {
        if (transmittingNow()) {
            Log.i(TAG, "Panels: the Radio ${slot + 1} audio key: not while transmitting")
            return
        }
        if (_yaesuMode.value && sel() == slot) {
            Log.i(TAG, "Panels: the Radio ${slot + 1} audio key: back to Thetis")
            setYaesuActive(false)
            return
        }
        if (sel() != slot) {
            selectRadio(slot)
            if (sel() != slot) {
                Log.i(TAG, "Panels: the Radio ${slot + 1} audio key: radio not switched")
                return
            }
        }
        Log.i(TAG, "Panels: the Radio ${slot + 1} audio key: listening to radio ${slot + 1}")
        if (!_yaesuMode.value) setYaesuActive(true)
    }

    /** "Yaesu active": switch between Thetis and the selected Yaesu radio (audio routing). */
    fun setYaesuActive(on: Boolean) {
        _yaesuMode.value = on
        // Tell the engine which radio is being heard, and let IT decide what
        // happens to the Thetis streams. The rule - keep them for a grace
        // period, then unsubscribe - lives in sdr-remote-logic/thetis_streams.rs
        // for two reasons: there is no test harness on this side, and the
        // unsubscribe has to travel through the engine's send path so a network
        // switch replays it. Until now this screen only muted Thetis locally, so
        // roughly 20 kB/s of audio nobody could hear kept arriving over mobile
        // data while the label beside the switch said "Thetis off".
        bridge?.setYaesuIsListeningRadio(on)
        updateYaesuSubscriptions() // the active radio stays subscribed even when the window closes
        val prefs = getApplication<Application>().getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
        viewModelScope.launch(Dispatchers.IO) {
            if (on) {
                applyYaesuAudio()
                muteThetisLocally(true)      // mute the local Thetis audio
                // No enableSpectrum(false) here any more. It used to stop the
                // spectrum at once, with no grace at all - the opposite mistake
                // from the audio, which never stopped. The engine now does both
                // together after the grace period.
            } else {
                muteThetisLocally(false)
                bridge?.enableSpectrum(true)
                bridge?.setSpectrumFps(prefs.getInt("spectrum_fps", 15).toUByte())
                bridge?.setSpectrumMaxBins(2048u) // otherwise the default (high) bin count → a high data rate
                applyYaesuAudio()            // both Yaesu radios silent
            }
        }
    }

    /** Pick radio 1 (0) or radio 2 (1); moves the audio to the chosen radio when active. */
    fun selectRadio(slot: Int) {
        val st = _state.value
        // Our own transmission, not the radio's. The same condition sat in the
        // screen as well and build 25 fixed only that one, so the button became
        // clickable and the switch was thrown away a layer further down - which
        // is worse than a greyed-out button, because now it looks like it
        // worked. Same rule in two places, one of them missed: the third time
        // this shape has cost something today.
        // The PTT asked for now, not the poll's copy of it, which can be a round behind a press.
        if (transmittingNow()) {
            Log.i(TAG, "Radio switch ignored: this client is transmitting")
            return
        }
        if (st.selectedRadio == slot) return
        _state.value = st.copy(selectedRadio = slot)
        updateYaesuSubscriptions() // with the window closed and active: subscribe the new one, unsubscribe the old one
        applyYaesuAudio()
        // Load the currently selected radio's EQ from storage: the sliders show those
        // values and the engine transmits with them on PTT (operator's wish: each radio
        // its own EQ).
        loadAssignedYaesuEqPreset()
    }

    // Slot-routed controls for the UI (dispatched on selectedRadio):
    /** The PTT button on the Yaesu panel - a control on the screen like any other. */
    fun yaesuPttSel(on: Boolean) {
        // The press names its radio; the release does not, so that it lets go of what
        // is actually keyed. Recomputing it here had the same shape as the default
        // of `pttUp` below: change the selected radio between the press
        // and the release and the wrong one is released, leaving the other one
        // transmitting.
        if (on) pttDown(PttSource.SCREEN, selectedYaesuPttTarget())
        else pttUp(PttSource.SCREEN)
    }
    fun yaesuVolumeSel(vol: Float) { yaesuVol = vol; applyYaesuAudio() }
    fun yaesuFreqSel(hz: Long) { if (sel() == 0) bridge?.yaesuFreq(hz.toULong()) else bridge?.yaesu2Freq(hz.toULong()) }
    fun yaesuModeSel(mode: Int) { if (sel() == 0) bridge?.yaesuMode(mode.toUByte()) else bridge?.yaesu2Mode(mode.toUByte()) }
    fun yaesuButtonSel(id: Int) { if (sel() == 0) bridge?.yaesuButton(id.toUShort()) else bridge?.yaesu2Button(id.toUShort()) }
    /** Radio power on/off (CAT PS) for the selected radio. The UI only offers this
     * clickable on the 991A (standby); the FTX-1 really switches off -> label only there. */
    fun yaesuPowerOnOffSel(on: Boolean) { if (sel() == 0) bridge?.yaesuPowerOnOff(on) else bridge?.yaesu2PowerOnOff(on) }
    fun yaesuSelectVfoSel(vfo: Int) { if (sel() == 0) bridge?.yaesuSelectVfo(vfo.toUByte()) else bridge?.yaesu2SelectVfo(vfo.toUByte()) }
    fun yaesuRecallMemorySel(ch: Int) { if (sel() == 0) bridge?.yaesuRecallMemory(ch.toUShort()) else bridge?.yaesu2RecallMemory(ch.toUShort()) }
    /** Typed DSP/function control for the selected radio. */
    fun yaesuControlSel(control: Int, value: Int) { bridge?.yaesuControl(sel().toUByte(), control.toUByte(), value.toUShort()) }
    /** ControlId channel (squelch/rfgain/power/read) for the selected radio: +0x60 for radio 2. */
    fun yaesuSetControlSel(controlId: Int, value: Int) {
        val id = if (sel() == 1) controlId + 0x60 else controlId
        bridge?.setControl(id.toUByte(), value.toUShort())
    }
    fun yaesuTxGainSel(gain: Float) { if (sel() == 0) bridge?.yaesuTxGain(gain) else bridge?.yaesu2TxGain(gain) }

    fun setAudioMode(mode: AudioRouting.Mode) {
        audioRouting.forceMode = mode
    }

    private fun selectedYaesuPttTarget(): PttTarget =
        if (sel() == 1) PttTarget.YAESU1 else PttTarget.YAESU0

    private fun currentMicGateDelayMs(target: PttTarget): Int {
        val prefs = getApplication<Application>().getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
        val key = when {
            audioRouting.headsetActive -> "mic_gate_delay_ms_android_bt"
            target == PttTarget.THETIS -> "mic_gate_delay_ms_thetis_android_mic"
            else -> "mic_gate_delay_ms_yaesu_android_mic"
        }
        val defaultMs = when {
            audioRouting.headsetActive -> 0
            target == PttTarget.THETIS -> 0
            else -> 100
        }
        return prefs.getInt(key, defaultMs).coerceIn(0, 800)
    }

    /** The names last said missing, so the notice comes once per set of names. */
    private var txProfileMissingSaid: List<String>? = null

    /**
     * The TX profile of the microphone in use, chosen as the desktop chooses
     * it (`sdr_remote_logic::tx_profile_choice`, build 19): the microphone
     * holds one name per radio software, joined by `|`, and the first profile
     * of THIS connection's list that is one of them is chosen. The list is
     * the engine's, forgotten with the session, so a place in another radio
     * software's list never goes out. None of the names in the list: said
     * once, and the profile stays as it is.
     */
    private fun applyPttStartSideEffects() {
        val prefs = getApplication<Application>().getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
        val key = if (audioRouting.headsetActive) "mic_profile_android_bt" else "mic_profile_android_mic"
        val stored = prefs.getString(key, "") ?: ""
        val names = stored.split('|').map { it.trim() }.filter { it.isNotEmpty() }
        val profiles = _state.value.txProfileNames
        val idx = profiles.indexOfFirst { it in names }
        if (idx >= 0) {
            txProfileMissingSaid = null
            bridge?.setControl(0x03u, idx.toUShort())
        } else if (names.isNotEmpty() && profiles.isNotEmpty() && idx < 0) {
            if (txProfileMissingSaid != names) {
                val app = getApplication<Application>()
                android.widget.Toast.makeText(
                    app,
                    app.getString(com.sdrremote.R.string.tx_profile_missing, names.joinToString("', '")),
                    android.widget.Toast.LENGTH_LONG,
                ).show()
            }
            txProfileMissingSaid = names
        } else {
            txProfileMissingSaid = null
        }
    }

    /**
     * Silence the Thetis audio LOCALLY, without touching the master.
     *
     * This used to be done with setLocalVolume(0f). That worked while the master
     * only covered Thetis - but since the master was made to control everything
     * (v2.7.0) it multiplies the Yaesu path too, so switching a Yaesu on silenced
     * the very radio it switched on. The level meters kept moving, because they are
     * measured before the volume is applied.
     *
     * The local RX volumes are the right knob: client-only, independent of the
     * Thetis AF gain (ZZLA/ZZLB) so the server is not touched, and independent of
     * the master so the Yaesu keeps its own level.
     */
    private fun muteThetisLocally(mute: Boolean) {
        // Unmuting restores the level the operator set, not full scale: restoring to
        // 1.0 would make Thetis blast out on every switch back from a Yaesu.
        val v = if (mute) 0f else thetisVol
        bridge?.setVfoAVolume(v)
        bridge?.setVfoBVolume(v)
    }

    private fun setPttSpeakerMuted(mute: Boolean) {
        if (pttSpeakerMuted == mute) return
        pttSpeakerMuted = mute
        bridge?.setPlaybackMute(mute)
        // On release, recompute Yaesu volume: applyYaesuAudio() may have run mid-TX
        // (e.g. a volume-slider drag) and zeroed the server-side Yaesu volume while
        // pttSpeakerMuted was true; without this it would stay 0 after release until
        // the next applyYaesuAudio() call, leaving Yaesu RX silent post-TX.
        if (!mute) applyYaesuAudio()
    }

    private fun sendActualPtt(target: PttTarget, active: Boolean) {
        if (active) {
            activePttTarget = target
        } else if (activePttTarget == target) {
            activePttTarget = null
        }
        when (target) {
            PttTarget.THETIS -> bridge?.setPtt(active)
            PttTarget.YAESU0 -> bridge?.yaesuPtt(active)
            PttTarget.YAESU1 -> bridge?.yaesu2Ptt(active)
        }
    }

    /**
     * The screen is gone - locked, or the app put in the background.
     *
     * Only the controls that die with it. The Bluetooth button keeps working
     * and so keeps transmitting: it is in your hand and you can let it go. The
     * on-screen button is not, and a transmitter left on behind a locked screen
     * can only be stopped after typing a password.
     */
    fun screenGone() {
        val before = ptt.asking()
        if (before == null) return
        ptt.screenGone()
        reconcilePtt(before)
    }

    /**
     * Nothing is being asked for any more - by letting go, or through an exit.
     *
     * Only the tidying that belongs to this side: switching off the transmitter
     * that is still on, and the speaker back. What happens to the request itself
     * has already been decided by [ptt], and that is exactly the separation this
     * step makes - there is no path left that quietly cleans up the button in its
     * own way.
     */
    private fun pttEnded() {
        activePttTarget?.let { sendActualPtt(it, false) }
        setPttSpeakerMuted(false)
    }

    /**
      * A control went down, or came up.
      *
      * What that means - latch on, hold, or stop everything - is decided in
      * `sdr-remote-logic`, not here and not by the button. The button used to
      * decide it, and kept its own `pressed` and `toggled` to remember what it
      * had decided; no exit could reach those, so the transmitter stopped while
      * the button stayed red.
      */
    fun pttDown(source: PttSource, target: PttTarget = currentPttTarget()) {
        if (wizardShown) {
            Log.i(TAG, "PTT press from $source ignored: the wizard is open")
            return
        }
        val before = ptt.asking()
        ptt.down(target, source)
        reconcilePtt(before)
    }

    /** The setup wizard is on the screen: no press keys anything, from any source. */
    private var wizardShown = false

    /**
     * The setup wizard came or went. While it is there nothing transmits: what was on
     * lets go, the Bluetooth button too, and a press from any source does nothing; a
     * release still goes through. A button held through it keys nothing afterwards,
     * because a press is an event and it already came.
     */
    fun setWizardShown(shown: Boolean) {
        if (wizardShown == shown) return
        wizardShown = shown
        // The panels keep their own PTT: they let it go and key nothing while it is up, too.
        bridge?.setPanelScreenWithoutControls(shown)
        Log.i(TAG, if (shown) "PTT off and kept off: the wizard is open" else "PTT free again: the wizard is closed")
        if (!shown) return
        val before = ptt.asking()
        ptt.screenGone()
        ptt.bluetoothGone()
        reconcilePtt(before)
    }

    /**
     * Let go of what is actually being transmitted, not of what the target would be
     * if the button were pressed right now.
     *
     * The default used to recompute the destination on release. Shift it between the
     * press and the release and the model lets go of a transmitter that was never
     * held: `asking()` stays on the old one, `reconcilePtt` sees no change and
     * returns, and the "off" is never sent. **The radio keeps transmitting until the
     * next press.**
     *
     * It was always reachable through the audio switch, and this patch added a second
     * way in: `thetisConfigured` now feeds the destination, and it arrives from the
     * server in a bulk state update that can land mid-press.
     *
     * `asking()` first, and the computed target only when nothing is held - a release
     * with nothing to release is the one case where there is no better answer.
     */
    fun pttUp(source: PttSource, target: PttTarget = ptt.asking() ?: currentPttTarget()) {
        val before = ptt.asking()
        ptt.up(target, source)
        reconcilePtt(before)
    }

    /**
      * Hold to transmit, or one press on and the next off.
      *
      * Changing this releases whatever was being transmitted - the operator
      * changed what a press means, and a latched transmission would have no
      * press left that could end it. So it has to go through [reconcilePtt] like
      * every other mutator, or the model lets go and the radio does not.
      *
      * It did not, between builds 60 and 62. Before that the rule lived in the
      * Bluetooth gate, which returned an action that went out over the link;
      * moving the rule to the shared type dropped the wiring on the floor. Set
      * toggle, tap PTT, open the settings dialog (no onStop, so no screenGone),
      * switch to momentary: intents cleared, button grey, transmitter on the
      * air. The Rust test stayed green because it tests the model, not the
      * wiring.
      */
    fun setPttToggleMode(toggle: Boolean) {
        val before = ptt.asking()
        ptt.setToggleMode(toggle)
        reconcilePtt(before)
    }

    /**
     * Where the main PTT button sends its request.
     *
     * The switch that used to decide this alone is called "Yaesu active" when there
     * is a Thetis and plain "Audio" when there is not - the label already changes on
     * `thetisConfigured` (ExternalDevicesScreen). With a Thetis, switching it off
     * means "listen to Thetis instead", and moving the transmitter along with the
     * audio is exactly right.
     *
     * Without a Thetis there is nothing to move to, and it moved anyway: a button
     * saying "Audio" silently stopped the operator transmitting, with nothing on
     * screen to say so. A user with a single 991A reported that, and it took until
     * his configuration was rebuilt here to see what he meant.
     *
     * So the same condition that already renames the button now also decides this.
     * Muting is muting: the volume slider has always silenced audio without touching
     * the transmitter, and a mute that blocks transmitting in one of the two paths is
     * not a safety measure, it is a surprise. There are real reasons to key up
     * without listening - running the tuner, reading power and SWR, checking a
     * repeater.
     *
     * `thetisConfigured` defaults to true, so nothing changes before the first status
     * has arrived.
     */
    private fun currentPttTarget(): PttTarget =
        if (yaesuIsTheOperatingRadio()) selectedYaesuPttTarget() else PttTarget.THETIS

    /**
     * Is a Yaesu what this client is operating - for transmitting and for everything
     * that follows the transmitter, such as the per-radio EQ?
     *
     * Two ways to be true. The operator switched to it, or there is no Thetis to
     * switch away to, in which case the switch is only a mute.
     *
     * One function rather than the same condition written out at each site: one
     * fact living in several places drifts apart, and the second reader of that
     * condition (the EQ) was already out of step with the first within an hour of
     * the first being written.
     */
    /** Public because the screen decides the same thing for the volume slider, and
     *  a fourth copy of this condition is how the third one came to be wrong. */
    fun yaesuIsTheOperatingRadio(): Boolean =
        _yaesuMode.value || !_state.value.thetisConfigured

    /**
     * Make the outside world match what the shared type now says.
     *
     * One place, so that starting and stopping cannot drift apart: everything
     * that begins a transmission is here, and everything that ends one goes
     * through [pttEnded].
     */
    private fun reconcilePtt(before: PttTarget?) {
        val now = ptt.asking()
        // BEFORE the early return, and that placement is the whole point.
        //
        // It sat below it, and "nothing changed" is exactly how the stuck
        // transmitter announced itself: let go, the model does not move, no line.
        // As a regression detector it was silent in precisely the failure mode it
        // was asked for. A release that did nothing now prints THETIS -> THETIS,
        // which is the shape to grep for.
        Log.i(TAG, "PTT $before -> $now (yaesuMode=${_yaesuMode.value} " +
                   "thetisConfigured=${_state.value.thetisConfigured} radio=${sel()})")
        if (now == before) return
        if (now == null) {
            pttEnded()
            return
        }
        // Switching transmitters goes through here too: the shared rule has
        // already let the old one go, and this is what tells it.
        activePttTarget?.takeIf { it != now }?.let { sendActualPtt(it, false) }
        setPttSpeakerMuted(true)
        bridge?.setMicGateDelayMs(currentMicGateDelayMs(now).toUInt())
        applyPttStartSideEffects()
        sendActualPtt(now, true)
    }

    /**
     * The Bluetooth PTT button (GATT), which has a life of its own.
     *
     * Not the same as the screen: this button keeps working when the screen goes
     * off, so it should not let go because the on-screen button was tapped -
     * except when that tap means switching off, which is the
     * way out - see PhonePtt::operator_stop.
     *
     * Note: the page-turner and volume keys are NOT this. Those arrive as key
     * events to the foreground activity and are therefore bound to the screen.
     */
    fun setPttFromBluetooth(active: Boolean) {
        val source = PttSource.BLUETOOTH
        if (active) pttDown(source) else pttUp(source)
    }

    /**
     * The Bluetooth link is gone, so that button is holding nothing.
     *
     * An exit, not a release: a release means nothing in toggle mode, and this
     * has to stop the transmitter either way. The supervision timeout of the
     * button is four seconds, which is how long an unattended carrier would
     * last without this.
     */
    fun pttBluetoothGone() {
        val before = ptt.asking()
        ptt.bluetoothGone()
        reconcilePtt(before)
    }
    /// The roger beep, on its way to the shared engine.
    ///
    /// Nothing about the tone lives here: the engine holds PTT, makes the tone
    /// and decides which modes it belongs in. This hands over the settings and
    /// nothing else.
    fun setRogerBeep(
        freqHz: Float,
        volume: Float,
        durationMs: Int,
        includeFm: Boolean,
        onThetis: Boolean,
        onRadio1: Boolean,
        onRadio2: Boolean,
    ) {
        bridge?.setRogerBeep(
            uniffi.sdr_remote.BridgeRogerBeep(
                freqHz = freqHz,
                volume = volume,
                durationMs = durationMs.toUInt(),
                includeFm = includeFm,
                onThetis = onThetis,
                onRadio1 = onRadio1,
                onRadio2 = onRadio2,
            )
        )
    }

    /// Hand the saved settings over, not only when the panel is touched - a saved
    /// setting that takes effect after you fiddle with it is not a saved setting.
    ///
    /// Called from `init`, once the bridge exists, and again when the radio switch
    /// hands the audio back to Thetis. This comment used to say "on connect" while
    /// nothing called it there; it was the radio switch or nothing.
    private fun sendSavedRogerBeep() {
        val p = getApplication<Application>()
            .getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
        setRogerBeep(
            p.getFloat("roger_freq_hz", 1000f),
            p.getFloat("roger_volume", 0.25f),
            p.getInt("roger_duration_ms", 150),
            p.getBoolean("roger_include_fm", true),
            p.getBoolean("roger_on_thetis", false),
            p.getBoolean("roger_on_radio1", false),
            p.getBoolean("roger_on_radio2", false),
        )
    }

    fun setDxSpotsEnabled(enabled: Boolean) { bridge?.setDxSpotsEnabled(enabled) }
    fun setRxVolume(volume: Float) { bridge?.setRxVolume(volume) }
    fun setLocalVolume(volume: Float) {
        // Drives THETIS, not the master. The master multiplies every path including the
        // Yaesu, so putting this slider on it made it a hidden attenuator: a setting
        // that is right for Thetis then leaves a Yaesu far too quiet while its own
        // slider reads full open. The master stays at its neutral 1.0.
        thetisVol = volume
        // The third reader of the same switch, and it cannot be left
        // behind. It read `!_yaesuMode.value` while the transmitter and the EQ
        // had moved to `yaesuIsTheOperatingRadio()`, so without a Thetis this slider
        // went on driving Thetis volumes that nobody can hear, in a configuration
        // where the other two had already agreed the Yaesu is the radio being
        // operated. One switch, one meaning.
        if (!yaesuIsTheOperatingRadio()) {
            // In Yaesu mode Thetis is muted on purpose - remember the new level and
            // apply it when Thetis comes back.
            bridge?.setVfoAVolume(volume)
            bridge?.setVfoBVolume(volume)
        }
    }
    fun setTxGain(gain: Float) { bridge?.setTxGain(gain) }
    fun setFrequency(hz: Long) { bridge?.setFrequency(hz.toULong()) }
    fun setMode(mode: Int) { bridge?.setMode(mode.toUByte()) }
    fun setControl(controlId: Int, value: Int) { bridge?.setControl(controlId.toUByte(), value.toUShort()) }
    fun setAgcEnabled(enabled: Boolean) { bridge?.setAgcEnabled(enabled) }
    fun enableSpectrum(enabled: Boolean) { bridge?.enableSpectrum(enabled) }
    /** The live buffer view. Called only by the graph while it is shown: the call
     *  is what asks the server for its buffers, and the ask lapses by itself. */
    fun bufferView(): uniffi.sdr_remote.BridgeBufferView? = bridge?.bufferView()
    /** Spectrum on/off for the 30 s screen grace (point 1). Switching it on also
     *  restores the saved FPS (as when leaving Yaesu mode). */
    fun setSpectrumActive(enabled: Boolean) {
        if (enabled) {
            val prefs = getApplication<Application>().getSharedPreferences(LocalAudioPrefs.STORE, android.content.Context.MODE_PRIVATE)
            bridge?.enableSpectrum(true)
            bridge?.setSpectrumFps(prefs.getInt("spectrum_fps", 15).toUByte())
            bridge?.setSpectrumMaxBins(2048u) // otherwise the default (high) bin count → a high data rate
        } else {
            bridge?.enableSpectrum(false)
        }
    }
    fun setSpectrumFps(fps: Int) { bridge?.setSpectrumFps(fps.toUByte()) }
    fun setSpectrumMaxBins(bins: Int) { bridge?.setSpectrumMaxBins(bins.toUShort()) }
    fun setSpectrumZoom(zoom: Float) { bridge?.setSpectrumZoom(zoom) }
    fun setSpectrumPan(pan: Float) { bridge?.setSpectrumPan(pan) }
    fun setAmplitecSwitchA(pos: Int) { bridge?.setAmplitecSwitchA(pos.toUByte()) }
    fun setAmplitecSwitchB(pos: Int) { bridge?.setAmplitecSwitchB(pos.toUByte()) }
    fun tunerTune() { bridge?.tunerTune() }
    fun tunerAbort() { bridge?.tunerAbort() }
    /** One setting of one tuner, by its number from `tunerSettings()`, on the release of its slider. */
    fun setTunerSetting(slot: UByte, setting: UByte, value: Float) {
        viewModelScope.launch(Dispatchers.IO) { bridge?.setTunerSetting(slot, setting, value) }
    }
    fun speOperate() { bridge?.speOperate() }
    fun speTune() { bridge?.speTune() }
    fun speAntenna() { bridge?.speAntenna() }
    fun speInput() { bridge?.speInput() }
    fun spePower() { bridge?.spePower() }
    fun speBandUp() { bridge?.speBandUp() }
    fun speBandDown() { bridge?.speBandDown() }
    fun speOff() { bridge?.speOff() }
    fun spePowerOn() { bridge?.spePowerOn() }
    fun speDriveDown() { bridge?.speDriveDown() }
    fun speDriveUp() { bridge?.speDriveUp() }
    fun rf2kOperate(on: Boolean) { bridge?.rf2kOperate(on) }
    fun thetisTunePress() { bridge?.thetisTunePress() }
    fun rf2kTune() { bridge?.rf2kTune() }
    fun rf2kAnt1() { bridge?.rf2kAnt1() }
    fun rf2kAnt2() { bridge?.rf2kAnt2() }
    fun rf2kAnt3() { bridge?.rf2kAnt3() }
    fun rf2kAnt4() { bridge?.rf2kAnt4() }
    fun rf2kAntExt() { bridge?.rf2kAntExt() }
    fun rf2kErrorReset() { bridge?.rf2kErrorReset() }
    fun rf2kClose() { bridge?.rf2kClose() }
    fun rf2kDriveUp() { bridge?.rf2kDriveUp() }
    fun rf2kDriveDown() { bridge?.rf2kDriveDown() }
    fun rf2kTunerMode(mode: UByte) { bridge?.rf2kTunerMode(mode) }
    fun rf2kTunerBypass(on: Boolean) { bridge?.rf2kTunerBypass(on) }
    fun rf2kTunerReset() { bridge?.rf2kTunerReset() }
    fun rf2kTunerStore() { bridge?.rf2kTunerStore() }
    fun rf2kTunerLUp() { bridge?.rf2kTunerLUp() }
    fun rf2kTunerLDown() { bridge?.rf2kTunerLDown() }
    fun rf2kTunerCUp() { bridge?.rf2kTunerCUp() }
    fun rf2kTunerCDown() { bridge?.rf2kTunerCDown() }
    fun rf2kTunerK() { bridge?.rf2kTunerK() }
    fun ubRetract() { bridge?.ubRetract() }
    fun ubSetFrequency(khz: Int, direction: Int) { bridge?.ubSetFrequency(khz.toUShort(), direction.toUByte()) }
    fun ubReadElements() { bridge?.ubReadElements() }
    fun rotorGoTo(angleX10: Int) { bridge?.rotorGoto(angleX10.toUShort()) }
    fun rotorStop() { bridge?.rotorStop() }
    fun rotorCw() { bridge?.rotorCw() }
    fun rotorCcw() { bridge?.rotorCcw() }
    fun serverReboot() { bridge?.serverReboot() }
    fun serverShutdown() { bridge?.serverShutdown() }

    override fun onCleared() {
        cleared = true
        panelUsb?.stop()
        pollingJob?.cancel()
        chatPollingJob?.cancel()
        // Before the bridge goes: the button releases through the same gate as
        // any other way of losing the link, so a teardown mid-press cannot
        // leave a transmitter keyed.
        blePtt?.close()
        // Before the bridge goes, so no network event reaches a bridge that is shutting down.
        stopWatchingNetwork()
        // The same for the measurement's readings (build 181), for good: a poll
        // round still running may post a start after this.
        networkMeter.close()
        bridge?.shutdown()
        super.onCleared()
    }
}
