package com.umbra3l.spectacles.nativeapp

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.umbra3l.spectacles.nativeapp.ui.theme.Stillwater

// Drawn glyphs: the app carries no Material icons dependency.

@Composable
fun BackGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.86f, h * 0.5f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.45f, h * 0.21f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.16f, h * 0.5f), Offset(w * 0.45f, h * 0.79f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun DownloadGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.5f, h * 0.08f), Offset(w * 0.5f, h * 0.66f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.26f, h * 0.43f), Offset(w * 0.5f, h * 0.68f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.74f, h * 0.43f), Offset(w * 0.5f, h * 0.68f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.14f, h * 0.92f), Offset(w * 0.86f, h * 0.92f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun CloseGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.2f, h * 0.2f), Offset(w * 0.8f, h * 0.8f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.8f, h * 0.2f), Offset(w * 0.2f, h * 0.8f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun SearchGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawCircle(
            color = color,
            radius = size.minDimension * 0.27f,
            center = Offset(w * 0.44f, h * 0.44f),
            style = Stroke(width = stroke),
        )
        drawLine(color, Offset(w * 0.65f, h * 0.65f), Offset(w * 0.86f, h * 0.86f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun SlidersGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        for (fraction in listOf(0.24f, 0.5f, 0.76f)) {
            drawLine(color, Offset(w * 0.1f, h * fraction), Offset(w * 0.9f, h * fraction), strokeWidth = stroke, cap = StrokeCap.Round)
        }
        drawCircle(color, radius = w * 0.11f, center = Offset(w * 0.34f, h * 0.24f))
        drawCircle(color, radius = w * 0.11f, center = Offset(w * 0.66f, h * 0.5f))
        drawCircle(color, radius = w * 0.11f, center = Offset(w * 0.44f, h * 0.76f))
    }
}

@Composable
fun GridGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val pad = w * 0.15f
        val gap = w * 0.1f
        val cellW = (w - 2 * pad - gap) / 2f
        val cellH = (h - 2 * pad - gap) / 2f
        val corner = CornerRadius(1.5.dp.toPx())
        for (col in 0..1) {
            for (row in 0..1) {
                drawRoundRect(
                    color = color,
                    topLeft = Offset(pad + col * (cellW + gap), pad + row * (cellH + gap)),
                    size = Size(cellW, cellH),
                    cornerRadius = corner,
                )
            }
        }
    }
}

@Composable
fun ListGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        for (fraction in listOf(0.24f, 0.5f, 0.76f)) {
            drawCircle(color, radius = w * 0.065f, center = Offset(w * 0.16f, h * fraction))
            drawLine(color, Offset(w * 0.34f, h * fraction), Offset(w * 0.88f, h * fraction), strokeWidth = stroke, cap = StrokeCap.Round)
        }
    }
}

@Composable
fun CheckGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.16f, h * 0.52f), Offset(w * 0.42f, h * 0.77f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.42f, h * 0.77f), Offset(w * 0.85f, h * 0.24f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun PlayGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val path = Path().apply {
            moveTo(w * 0.26f, h * 0.14f)
            lineTo(w * 0.86f, h * 0.5f)
            lineTo(w * 0.26f, h * 0.86f)
            close()
        }
        drawPath(path, color)
    }
}

@Composable
fun ChevronDownGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.2f, h * 0.35f), Offset(w * 0.5f, h * 0.66f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.5f, h * 0.66f), Offset(w * 0.8f, h * 0.35f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun ChevronRightGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.35f, h * 0.2f), Offset(w * 0.66f, h * 0.5f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.66f, h * 0.5f), Offset(w * 0.35f, h * 0.8f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun FolderGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        val path = Path().apply {
            moveTo(w * 0.08f, h * 0.26f)
            lineTo(w * 0.38f, h * 0.26f)
            lineTo(w * 0.47f, h * 0.38f)
            lineTo(w * 0.92f, h * 0.38f)
            lineTo(w * 0.92f, h * 0.82f)
            lineTo(w * 0.08f, h * 0.82f)
            close()
        }
        drawPath(
            path = path,
            color = color,
            style = Stroke(width = stroke, join = StrokeJoin.Round, cap = StrokeCap.Round),
        )
    }
}

@Composable
fun DotsGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val radius = size.minDimension * 0.095f
        val centerY = size.height * 0.5f
        for (fraction in listOf(0.2f, 0.5f, 0.8f)) {
            drawCircle(color = color, radius = radius, center = Offset(size.width * fraction, centerY))
        }
    }
}

@Composable
fun ShareGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        val top = Offset(w * 0.76f, h * 0.2f)
        val left = Offset(w * 0.24f, h * 0.5f)
        val bottom = Offset(w * 0.76f, h * 0.8f)
        drawLine(color, left, top, strokeWidth = stroke * 0.85f, cap = StrokeCap.Round)
        drawLine(color, left, bottom, strokeWidth = stroke * 0.85f, cap = StrokeCap.Round)
        drawCircle(color, radius = w * 0.12f, center = top)
        drawCircle(color, radius = w * 0.12f, center = left)
        drawCircle(color, radius = w * 0.12f, center = bottom)
    }
}

@Composable
fun TrashGlyph(color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        val stroke = 2.dp.toPx()
        drawLine(color, Offset(w * 0.14f, h * 0.28f), Offset(w * 0.86f, h * 0.28f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.36f, h * 0.28f), Offset(w * 0.39f, h * 0.15f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.39f, h * 0.15f), Offset(w * 0.61f, h * 0.15f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.61f, h * 0.15f), Offset(w * 0.64f, h * 0.28f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.23f, h * 0.28f), Offset(w * 0.29f, h * 0.87f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.77f, h * 0.28f), Offset(w * 0.71f, h * 0.87f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.29f, h * 0.87f), Offset(w * 0.71f, h * 0.87f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.42f, h * 0.42f), Offset(w * 0.44f, h * 0.72f), strokeWidth = stroke, cap = StrokeCap.Round)
        drawLine(color, Offset(w * 0.58f, h * 0.42f), Offset(w * 0.56f, h * 0.72f), strokeWidth = stroke, cap = StrokeCap.Round)
    }
}

@Composable
fun BackButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = Stillwater.colors
    Box(
        modifier = modifier
            .size(40.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = "Back" },
        contentAlignment = Alignment.Center,
    ) {
        BackGlyph(color = colors.ink, modifier = Modifier.size(20.dp))
    }
}

/** 44dp round icon button with a merged content description. */
@Composable
fun GlyphButton(
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable () -> Unit,
) {
    Box(
        modifier = modifier
            .size(44.dp)
            .clip(CircleShape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) { this.contentDescription = contentDescription },
        contentAlignment = Alignment.Center,
    ) {
        content()
    }
}
