// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.repeatOnLifecycle
import com.sdrremote.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import uniffi.sdr_remote.BridgeBufferPoint
import uniffi.sdr_remote.BridgeBufferView

// The desktop's dark colours (`sdr-remote-client/src/ui/buffer_view.rs`): the
// app is dark only.
private val B1 = Color(0xFF78C8FF)
private val B2 = Color(0xFFFFBE50)
private val B3 = Color(0xFFE66EE6)
private val RX_SERVER = Color(0xFF5AD2D2)
private val RX_JITTER = Color(0xFF78DC78)
private val RX_RING = Color(0xFFAAAAAA)
private val FRAME = Color(0xFF888888)

/**
 * The live buffers of the transmit and receive chains over the last 30 seconds,
 * drawn from the history the desktop draws too. While it is shown it fetches
 * the view ten times a second; that call is the ask for the server's buffers,
 * so it stops when the panel leaves the screen or the app goes to the
 * background, and the server stops sending by itself.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BufferViewPanel(fetch: () -> BridgeBufferView?) {
    var view by remember { mutableStateOf<BridgeBufferView?>(null) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                view = withContext(Dispatchers.Default) { fetch() }
                delay(100)
            }
        }
    }
    val v = view
    Column(modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        if (v != null && v.serverDoesNotSend) {
            Text(stringResource(R.string.buffers_no_server), color = FRAME, fontSize = 11.sp)
        }
        val points = v?.points ?: emptyList()
        val top = v?.topMs ?: 100f
        // The span from the bridge (`buffer_view::SPAN`), as the desktop's.
        val span = (v?.spanMs ?: 30_000u).toFloat()
        Canvas(modifier = Modifier.fillMaxWidth().height(120.dp)) {
            drawRect(FRAME, style = Stroke(width = 1.dp.toPx()))
            line(points, top, span, RX_RING) { it.rxRing }
            line(points, top, span, RX_JITTER) { it.rxJitter }
            line(points, top, span, RX_SERVER) { it.rxServer }
            line(points, top, span, B2, dotted = true) { it.b2Target }
            line(points, top, span, B1) { it.b1 }
            line(points, top, span, B2) { it.b2 }
            line(points, top, span, B3) { it.b3 }
            for (p in points) {
                if (p.caughtUp) {
                    val x = xOf(p, span)
                    drawLine(B2, Offset(x, size.height - 6.dp.toPx()), Offset(x, size.height), strokeWidth = 1.5.dp.toPx())
                }
            }
        }
        Text("%.0f ms".format(top), color = FRAME, fontSize = 10.sp)
        val last = points.lastOrNull()
        // Two rows, as on the desktop: the receive chain on top, the transmit
        // chain under it, each in the order the audio goes through it.
        FlowRow {
            Value(stringResource(R.string.buffer_rx_server), RX_SERVER, last?.rxServer)
            Value(stringResource(R.string.buffer_rx_jitter), RX_JITTER, last?.rxJitter)
            Value(stringResource(R.string.buffer_rx_ring), RX_RING, last?.rxRing)
        }
        FlowRow {
            Value(stringResource(R.string.buffer_1), B1, last?.b1)
            Value(stringResource(R.string.buffer_2), B2, last?.b2)
            Value(stringResource(R.string.buffer_3), B3, last?.b3)
        }
    }
}

@Composable
private fun Value(label: String, colour: Color, ms: Float?) {
    Text(
        // The translated label stays out of the format string.
        if (ms != null) label + " " + "%.0f ms".format(ms) else "$label -",
        color = colour,
        fontSize = 11.sp,
        modifier = Modifier.padding(end = 8.dp),
    )
}

private fun DrawScope.xOf(p: BridgeBufferPoint, span: Float): Float =
    size.width - (p.ageMs.toFloat() / span).coerceIn(0f, 1f) * size.width

/** One series; a point without a value breaks the line (a gap, not a zero). */
private fun DrawScope.line(
    points: List<BridgeBufferPoint>,
    top: Float,
    span: Float,
    colour: Color,
    dotted: Boolean = false,
    of: (BridgeBufferPoint) -> Float?,
) {
    val stroke = if (dotted) {
        Stroke(width = 1.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(3.dp.toPx(), 3.dp.toPx())))
    } else {
        Stroke(width = 1.5.dp.toPx())
    }
    var path: Path? = null
    var count = 0
    fun flush() {
        val p = path
        if (p != null && count >= 2) drawPath(p, colour, style = stroke)
        path = null
        count = 0
    }
    for (pt in points) {
        val ms = of(pt)
        if (ms == null) {
            flush()
            continue
        }
        val x = xOf(pt, span)
        val y = size.height - (ms / top).coerceIn(0f, 1f) * size.height
        val p = path ?: Path().also { path = it }
        if (count == 0) p.moveTo(x, y) else p.lineTo(x, y)
        count++
    }
    flush()
}
