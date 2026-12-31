// SPDX-License-Identifier: GPL-2.0-or-later
package com.sdrremote.panels

import android.app.Application
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.hardware.usb.UsbManager
import android.hardware.usb.UsbRequest
import android.os.Build
import androidx.core.content.ContextCompat
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeoutException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.sdr_remote.PanelException
import uniffi.sdr_remote.PanelUsbLink
import uniffi.sdr_remote.SdrBridge
import uniffi.sdr_remote.isPanelDevice
import uniffi.sdr_remote.logLine

/**
 * The control panels on USB (OTG): finding them, the permission, and their bytes.
 *
 * Only what Android has to do. Which device is a panel, what it is, whether it is open already and
 * everything it does is in the Rust (`panels.rs` and the shared engine), as on the desktop. The
 * phone has no search round of its own like the desktop's, so this offers every panel it may open
 * once a second ([OFFER_EVERY_MS]): a panel that came back, or one whose module stopped while it
 * stayed plugged in, is taken again without a replug.
 */
class PanelUsb(private val app: Application, private val bridge: SdrBridge, private val scope: CoroutineScope) {
    private val usb = app.getSystemService(Context.USB_SERVICE) as UsbManager
    private val permissionAction = app.packageName + ".PANEL_USB_PERMISSION"

    /** The devices that are open, by their path; a link takes itself out when it is closed. */
    private val open = ConcurrentHashMap<String, Link>()

    /** The devices permission was asked for, once each until they go. */
    private val asked: MutableSet<String> = ConcurrentHashMap.newKeySet()

    /** The devices whose serial could not be read, said once each until they go. */
    private val noSerial: MutableSet<String> = ConcurrentHashMap.newKeySet()

    private var job: Job? = null

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val device = deviceOf(intent) ?: return
            when (intent.action) {
                UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                    asked.remove(device.deviceName)
                    noSerial.remove(device.deviceName)
                    if (isPanelDevice(device.vendorId.toUShort(), device.productId.toUShort())) {
                        logLine("Panels: ${ids(device)} went from ${device.deviceName}")
                        // Not on the main thread: nothing of the panels runs there.
                        val name = device.deviceName
                        scope.launch(Dispatchers.IO) { bridge.panelDetached(name) }
                    }
                }
                UsbManager.ACTION_USB_DEVICE_ATTACHED -> offerSoon()
                permissionAction -> {
                    val granted = intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)
                    logLine("Panels: permission for ${ids(device)} ${if (granted) "given" else "refused"}")
                    if (granted) offerSoon()
                }
            }
        }
    }

    fun start() {
        val filter = IntentFilter().apply {
            addAction(UsbManager.ACTION_USB_DEVICE_ATTACHED)
            addAction(UsbManager.ACTION_USB_DEVICE_DETACHED)
            addAction(permissionAction)
        }
        ContextCompat.registerReceiver(app, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
        job = scope.launch(Dispatchers.IO) {
            while (isActive) {
                offer()
                delay(OFFER_EVERY_MS)
            }
        }
    }

    /** Before the bridge goes: nothing is offered any more. The open links close with the panels. */
    fun stop() {
        job?.cancel()
        try {
            app.unregisterReceiver(receiver)
        } catch (e: IllegalArgumentException) {
            // Not registered: start did not get that far.
        }
    }

    private fun offerSoon() {
        scope.launch(Dispatchers.IO) { offer() }
    }

    /**
     * Every panel that is there and not open: permission asked once, or opened and given to the
     * panels. One at a time, from the loop and from a broadcast alike.
     */
    @Synchronized
    private fun offer() {
        val devices = try {
            usb.deviceList.values.toList()
        } catch (e: Exception) {
            return
        }
        for (device in devices) {
            val name = device.deviceName
            if (open.containsKey(name)) continue
            val vendor = device.vendorId.toUShort()
            val product = device.productId.toUShort()
            if (!isPanelDevice(vendor, product)) continue
            if (!usb.hasPermission(device)) {
                if (asked.add(name)) askPermission(device)
                continue
            }
            val serial = try {
                device.serialNumber
            } catch (e: SecurityException) {
                null
            }
            if (serial == null) {
                if (noSerial.add(name)) logLine("Panels: ${ids(device)} on $name has no serial yet; tried again")
                continue
            }
            if (!bridge.panelWanted(vendor, product, serial)) continue
            openAndGive(device, serial)
        }
    }

    private fun askPermission(device: UsbDevice) {
        logLine("Panels: permission asked for ${ids(device)} on ${device.deviceName}")
        // Mutable: the system puts the device and the answer in it. Explicit, as Android 14 asks.
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val intent = Intent(permissionAction).setPackage(app.packageName)
        val pending = PendingIntent.getBroadcast(app, device.deviceId, intent, flags or PendingIntent.FLAG_UPDATE_CURRENT)
        usb.requestPermission(device, pending)
    }

    private fun openAndGive(device: UsbDevice, serial: String) {
        val name = device.deviceName
        // The panel's own interface: the first HID one (a Streonor panel or an N4 Pro has its
        // vendor collection there, a keyboard beside it).
        val iface = (0 until device.interfaceCount).map { device.getInterface(it) }
            .firstOrNull { it.interfaceClass == UsbConstants.USB_CLASS_HID }
        if (iface == null) {
            logLine("Panels: ${ids(device)} $serial has no HID interface; left out")
            return
        }
        val endpoints = (0 until iface.endpointCount).map { iface.getEndpoint(it) }
            .filter { it.type == UsbConstants.USB_ENDPOINT_XFER_INT }
        val input = endpoints.firstOrNull { it.direction == UsbConstants.USB_DIR_IN }
        val output = endpoints.firstOrNull { it.direction == UsbConstants.USB_DIR_OUT }
        if (input == null) {
            logLine("Panels: ${ids(device)} $serial has no input endpoint; left out")
            return
        }
        val connection = usb.openDevice(device)
        if (connection == null) {
            logLine("Panels: ${ids(device)} $serial could not be opened")
            return
        }
        if (!connection.claimInterface(iface, true)) {
            logLine("Panels: ${ids(device)} $serial could not be claimed")
            connection.close()
            return
        }
        val link = Link(connection, iface, input, output) { open.remove(name) }
        open[name] = link
        noSerial.remove(name)
        // False: the Rust closed it already.
        bridge.panelAttached(device.vendorId.toUShort(), device.productId.toUShort(), serial, name, link)
    }

    private fun deviceOf(intent: Intent): UsbDevice? =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(UsbManager.EXTRA_DEVICE, UsbDevice::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(UsbManager.EXTRA_DEVICE)
        }

    private fun ids(device: UsbDevice) = "%04x:%04x".format(device.vendorId, device.productId)

    /**
     * One panel's bytes, as hidapi has them: a report's first byte is its number, and number 0 is
     * not sent (USB does not carry it) but counted. Read and written from the module's thread only;
     * closed by the Rust only, once.
     */
    private class Link(
        private val connection: UsbDeviceConnection,
        private val iface: UsbInterface,
        private val input: UsbEndpoint,
        private val output: UsbEndpoint?,
        private val onClose: () -> Unit,
    ) : PanelUsbLink {
        /** The one read waiting on the device, kept over a timeout: a second would be a second answer. */
        private var pending: UsbRequest? = null
        private var buffer: ByteBuffer? = null
        @Volatile private var closed = false

        override fun read(max: UInt, ms: Int): ByteArray {
            if (closed) throw PanelException.Failed("closed")
            val request = pending ?: UsbRequest().also { r ->
                if (!r.initialize(connection, input)) throw PanelException.Failed("read could not start")
                val b = ByteBuffer.allocate(maxOf(max.toInt(), input.maxPacketSize))
                if (!r.queue(b)) {
                    r.close()
                    throw PanelException.Failed("read could not be queued")
                }
                pending = r
                buffer = b
            }
            val done = try {
                connection.requestWait(maxOf(ms, 1).toLong())
            } catch (e: TimeoutException) {
                return ByteArray(0)
            }
            // Null is a failure (the device went), not "nothing came": the module has to know.
            if (done == null || done !== request) throw PanelException.Failed("read failed")
            val b = buffer!!
            // All that came, also past what was asked (the buffer is at least a packet): the Rust
            // takes what it asked for and says when more came.
            val n = b.position()
            val out = ByteArray(n)
            b.flip()
            b.get(out, 0, n)
            b.clear()
            if (!request.queue(b)) {
                request.close()
                pending = null
                buffer = null
            }
            return out
        }

        override fun write(report: ByteArray): UInt {
            if (closed) throw PanelException.Failed("closed")
            if (report.isEmpty()) return 0u
            val id = report[0].toInt() and 0xff
            val data = if (id == 0) report.copyOfRange(1, report.size) else report
            val sent = if (output != null) {
                connection.bulkTransfer(output, data, data.size, WRITE_TIMEOUT_MS)
            } else {
                connection.controlTransfer(0x21, 0x09, (2 shl 8) or id, iface.id, data, data.size, WRITE_TIMEOUT_MS)
            }
            if (sent < 0) throw PanelException.Failed("write failed")
            return (if (id == 0) sent + 1 else sent).toUInt()
        }

        override fun sendFeature(report: ByteArray) {
            if (closed) throw PanelException.Failed("closed")
            if (report.isEmpty()) throw PanelException.Failed("empty feature report")
            val id = report[0].toInt() and 0xff
            val data = if (id == 0) report.copyOfRange(1, report.size) else report
            val sent = connection.controlTransfer(0x21, 0x09, (3 shl 8) or id, iface.id, data, data.size, WRITE_TIMEOUT_MS)
            // Fewer bytes than the report is no report: the module did not get it.
            if (sent != data.size) throw PanelException.Failed("feature report: $sent of ${data.size} bytes went")
        }

        override fun getFeature(id: UByte, max: UInt): ByteArray {
            if (closed) throw PanelException.Failed("closed")
            val number = id.toInt()
            // Number 0 does not come back from the device: put in front, as hidapi does.
            val room = if (number == 0) max.toInt() - 1 else max.toInt()
            val buf = ByteArray(maxOf(room, 0))
            val got = connection.controlTransfer(0xA1, 0x01, (3 shl 8) or number, iface.id, buf, buf.size, WRITE_TIMEOUT_MS)
            if (got < 0) throw PanelException.Failed("feature report could not be read")
            return if (number == 0) byteArrayOf(0) + buf.copyOf(got) else buf.copyOf(got)
        }

        override fun close() {
            synchronized(this) {
                if (closed) return
                closed = true
            }
            // Each step on its own: one that throws (the device may be gone already) leaves the
            // others to run, the connection's close always. Nothing throws into the Rust.
            try {
                pending?.cancel()
            } catch (e: Throwable) {
            }
            try {
                pending?.close()
            } catch (e: Throwable) {
            }
            pending = null
            try {
                connection.releaseInterface(iface)
            } catch (e: Throwable) {
            }
            try {
                connection.close()
            } catch (e: Throwable) {
            }
            onClose()
        }
    }

    private companion object {
        const val OFFER_EVERY_MS = 1000L
        const val WRITE_TIMEOUT_MS = 500
    }
}
