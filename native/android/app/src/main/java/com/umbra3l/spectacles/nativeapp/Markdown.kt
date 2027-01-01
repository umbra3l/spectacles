package com.umbra3l.spectacles.nativeapp

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight

/** Block-level Markdown element produced by [parseMarkdownBlocks]. */
sealed interface MdBlock {
    data class Heading(val level: Int, val text: String) : MdBlock
    data class Paragraph(val text: String) : MdBlock
    data class ListItem(val marker: String, val depth: Int, val text: String) : MdBlock
    data class Quote(val text: String) : MdBlock
    data class Code(val code: String) : MdBlock
    data object Rule : MdBlock
}

/**
 * Splits Markdown into renderable blocks: ATX headings, paragraphs, lists,
 * blockquotes, fenced code and thematic breaks. Anything fancier stays literal
 * text, which is the right failure mode for a reader.
 */
internal fun parseMarkdownBlocks(source: String): List<MdBlock> {
    val blocks = ArrayList<MdBlock>()
    val paragraph = StringBuilder()
    val quote = StringBuilder()
    val code = StringBuilder()
    var inCode = false
    var fenceChar = '`'
    var fenceLength = 0

    fun flushParagraph() {
        if (paragraph.isNotEmpty()) {
            blocks += MdBlock.Paragraph(paragraph.toString())
            paragraph.clear()
        }
    }

    fun flushQuote() {
        if (quote.isNotEmpty()) {
            blocks += MdBlock.Quote(quote.toString())
            quote.clear()
        }
    }

    fun flushText() {
        flushParagraph()
        flushQuote()
    }

    fun flushCode() {
        blocks += MdBlock.Code(code.toString())
        code.clear()
        inCode = false
    }

    for (raw in source.lineSequence()) {
        val trimmed = raw.trimStart()
        if (inCode) {
            if (isFenceClose(trimmed, fenceChar, fenceLength)) {
                flushCode()
            } else {
                if (code.isNotEmpty()) code.append('\n')
                code.append(raw.trimEnd())
            }
            continue
        }
        if (trimmed.isEmpty()) {
            flushText()
            continue
        }
        val fence = fenceOpen(trimmed)
        if (fence != null) {
            flushText()
            inCode = true
            fenceChar = fence.first
            fenceLength = fence.second
            code.clear()
            continue
        }
        val heading = parseHeading(trimmed)
        if (heading != null) {
            flushText()
            blocks += heading
            continue
        }
        if (isHorizontalRule(trimmed)) {
            flushText()
            blocks += MdBlock.Rule
            continue
        }
        if (trimmed.startsWith(">")) {
            flushParagraph()
            val body = trimmed.removePrefix(">").let { if (it.startsWith(" ")) it.drop(1) else it }
            if (quote.isNotEmpty()) quote.append('\n')
            quote.append(body.trimEnd())
            continue
        }
        flushQuote()
        val item = parseListItem(raw)
        if (item != null) {
            flushParagraph()
            blocks += item
            continue
        }
        if (paragraph.isNotEmpty()) paragraph.append(' ')
        paragraph.append(trimmed.trimEnd())
    }
    if (inCode) flushCode()
    flushText()
    return blocks
}

/** Plain-text files: blank-line separated paragraphs with hard wraps reflowed. */
internal fun parsePlainParagraphs(source: String): List<String> {
    val paragraphs = ArrayList<String>()
    val current = StringBuilder()
    fun flush() {
        if (current.isNotEmpty()) {
            paragraphs += current.toString()
            current.clear()
        }
    }
    for (raw in source.lineSequence()) {
        val line = raw.trim()
        if (line.isEmpty()) {
            flush()
        } else {
            if (current.isNotEmpty()) current.append(' ')
            current.append(line)
        }
    }
    flush()
    return paragraphs
}

private fun fenceOpen(trimmed: String): Pair<Char, Int>? {
    val ch = trimmed.firstOrNull() ?: return null
    if (ch != '`' && ch != '~') return null
    val run = trimmed.takeWhile { it == ch }.length
    if (run < 3) return null
    if (ch == '`' && trimmed.indexOf('`', run) >= 0) return null
    return ch to run
}

private fun isFenceClose(trimmed: String, ch: Char, minLength: Int): Boolean {
    if (trimmed.isEmpty() || trimmed[0] != ch) return false
    val run = trimmed.takeWhile { it == ch }.length
    return run >= minLength && trimmed.substring(run).isBlank()
}

private fun parseHeading(trimmed: String): MdBlock.Heading? {
    val hashes = trimmed.takeWhile { it == '#' }.length
    if (hashes !in 1..6) return null
    if (hashes < trimmed.length && !trimmed[hashes].isWhitespace()) return null
    var text = trimmed.substring(hashes).trim()
    if (text.endsWith("#")) {
        val without = text.trimEnd('#')
        if (without.isEmpty() || without.last().isWhitespace()) text = without.trimEnd()
    }
    if (text.isEmpty()) return null
    return MdBlock.Heading(hashes, text)
}

private fun isHorizontalRule(trimmed: String): Boolean {
    val compact = trimmed.filterNot { it == ' ' || it == '\t' }
    if (compact.length < 3) return false
    val ch = compact[0]
    if (ch != '-' && ch != '*' && ch != '_') return false
    return compact.all { it == ch }
}

private fun parseListItem(raw: String): MdBlock.ListItem? {
    val indent = raw.indexOfFirst { it != ' ' && it != '\t' }
    if (indent < 0) return null
    val depth = (indent / 2).coerceAtMost(4)
    val trimmed = raw.substring(indent)
    if (trimmed.length >= 2 && trimmed[0] in "-*+" && trimmed[1].isWhitespace()) {
        val text = trimmed.substring(1).trimStart()
        if (text.isNotEmpty()) return MdBlock.ListItem("•", depth, text)
    }
    val digits = trimmed.takeWhile { it.isDigit() }
    if (digits.isNotEmpty() && digits.length <= 9) {
        val rest = trimmed.substring(digits.length)
        if (rest.length >= 2 && (rest[0] == '.' || rest[0] == ')') && rest[1].isWhitespace()) {
            val text = rest.substring(1).trimStart()
            if (text.isNotEmpty()) return MdBlock.ListItem("$digits.", depth, text)
        }
    }
    return null
}

internal val InlineCodeStyle = SpanStyle(fontFamily = FontFamily.Monospace)

/**
 * Inline formatting: `**bold**`, `*italic*` and `` `code` ``. Unmatched markers
 * stay literal. Pure so the parser can be exercised without a device.
 */
internal fun parseInline(text: String, codeStyle: SpanStyle = InlineCodeStyle): AnnotatedString =
    buildAnnotatedString { appendInline(text, SpanStyle(), codeStyle) }

private fun AnnotatedString.Builder.appendInline(text: String, style: SpanStyle, codeStyle: SpanStyle) {
    val plain = StringBuilder()
    fun flushPlain() {
        if (plain.isEmpty()) return
        pushStyle(style)
        append(plain.toString())
        pop()
        plain.clear()
    }
    var i = 0
    while (i < text.length) {
        val c = text[i]
        if (c == '`') {
            val end = text.indexOf('`', i + 1)
            if (end > i + 1) {
                flushPlain()
                pushStyle(style + codeStyle)
                append(text.substring(i + 1, end))
                pop()
                i = end + 1
                continue
            }
        } else if (c == '*') {
            if (i + 1 < text.length && text[i + 1] == '*') {
                val end = text.indexOf("**", i + 2)
                if (end > i + 2) {
                    flushPlain()
                    appendInline(text.substring(i + 2, end), style + SpanStyle(fontWeight = FontWeight.Bold), codeStyle)
                    i = end + 2
                    continue
                }
            } else {
                val end = italicClose(text, i)
                if (end > i + 1) {
                    flushPlain()
                    appendInline(text.substring(i + 1, end), style + SpanStyle(fontStyle = FontStyle.Italic), codeStyle)
                    i = end + 1
                    continue
                }
            }
        }
        plain.append(c)
        i++
    }
    flushPlain()
}

private fun italicClose(text: String, open: Int): Int {
    if (open + 1 >= text.length || text[open + 1].isWhitespace()) return -1
    var j = open + 1
    while (j < text.length) {
        if (text[j] == '*') {
            if (j + 1 < text.length && text[j + 1] == '*') {
                j += 2
                continue
            }
            return if (j > open + 1 && !text[j - 1].isWhitespace()) j else -1
        }
        j++
    }
    return -1
}
