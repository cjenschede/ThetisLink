// SPDX-License-Identifier: GPL-2.0-or-later

package com.sdrremote.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * A fold: the one arrow of the app, always between two lines (2026-11-27), as
 * on the desktop (`sdr_remote_theme::fold`). The line below is under the last
 * thing that belongs to it: under the arrow when closed, under the body when
 * open. `lineAbove = false` only where another fold's line is directly above,
 * so two folds in a row share one line. `leading` goes before the arrow in its
 * row (a checkbox that belongs to the group).
 *
 * The only place that draws the arrow; `every_fold_is_between_two_lines` in
 * `sdr-remote-theme/src/lib.rs` reads the app's sources and keeps a second one
 * out.
 */
@Composable
fun Fold(
    expanded: Boolean,
    onToggle: () -> Unit,
    title: String,
    fontSize: TextUnit = 13.sp,
    lineAbove: Boolean = true,
    leading: @Composable RowScope.() -> Unit = {},
    body: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        if (lineAbove) HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            leading()
            Text(
                (if (expanded) "▼ " else "▶ ") + title,
                fontWeight = FontWeight.Bold,
                fontSize = fontSize,
                modifier = Modifier.weight(1f).clickable(onClick = onToggle).padding(vertical = 4.dp),
            )
        }
        if (expanded) body()
        HorizontalDivider(modifier = Modifier.padding(vertical = 4.dp))
    }
}
