package com.umbra3l.spectacles.nativeapp

import com.umbra3l.spectacles.core.Book
import com.umbra3l.spectacles.core.Progress
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone
import kotlin.math.roundToInt

enum class SortMode(val key: String, val label: String) {
    Newest("newest", "Newest"),
    Title("title", "Title A–Z"),
    Size("size", "Largest");

    companion object {
        fun fromKey(value: String?): SortMode = entries.firstOrNull { it.key == value } ?: Newest
    }
}

enum class LibraryView(val key: String) {
    Grid("grid"),
    List("list");

    companion object {
        fun fromKey(value: String?): LibraryView = entries.firstOrNull { it.key == value } ?: Grid
    }
}

val FORMAT_FILTERS = listOf("all", "epub", "pdf", "markdown", "txt")

fun formatFilterLabel(format: String): String = when (format) {
    "all" -> "All"
    "epub" -> "EPUB"
    "pdf" -> "PDF"
    "markdown" -> "MD"
    "txt" -> "TXT"
    else -> format.uppercase(Locale.ROOT)
}

/** At/above this fraction a book counts as finished and leaves "Continue reading". */
const val FINISHED_THRESHOLD = 0.99
private const val STARTED_THRESHOLD = 0.005

fun formatCounts(books: List<Book>): Map<String, Int> {
    val counts = mutableMapOf("epub" to 0, "pdf" to 0, "markdown" to 0, "txt" to 0)
    for (book in books) counts[book.format] = (counts[book.format] ?: 0) + 1
    return counts
}

fun filterBooks(books: List<Book>, query: String, format: String): List<Book> {
    val needle = query.trim().lowercase(Locale.ROOT)
    return books.filter { book ->
        if (format != "all" && book.format != format) return@filter false
        if (needle.isEmpty()) return@filter true
        bookTitle(book).lowercase(Locale.ROOT).contains(needle) ||
            book.path.lowercase(Locale.ROOT).contains(needle)
    }
}

fun sortBooks(books: List<Book>, mode: SortMode): List<Book> {
    val byHash = compareBy<Book> { it.hash }
    return when (mode) {
        SortMode.Newest -> books.sortedWith(compareByDescending<Book> { it.addedAt }.then(byHash))
        SortMode.Title -> books.sortedWith(
            compareBy<Book> { bookTitle(it).lowercase(Locale.ROOT) }.then(byHash),
        )
        SortMode.Size -> books.sortedWith(compareByDescending<Book> { it.size }.then(byHash))
    }
}

fun filterAndSortBooks(
    books: List<Book>,
    query: String,
    format: String,
    sort: SortMode,
): List<Book> = sortBooks(filterBooks(books, query, format), sort)

/** Started but unfinished books, most recently read first. Does not mutate inputs. */
fun continueBooks(books: List<Book>, progress: Map<String, Progress>): List<Book> =
    books.filter { book ->
        val entry = progress[book.hash]
        entry != null && entry.percent > STARTED_THRESHOLD && entry.percent < FINISHED_THRESHOLD
    }.sortedWith(
        compareByDescending<Book> { progress[it.hash]?.updatedAt ?: Long.MIN_VALUE }
            .thenByDescending { progress[it.hash]?.percent ?: 0.0 }
            .thenBy { it.hash },
    )

fun percentLabel(percent: Double): String =
    "${(percent.coerceIn(0.0, 1.0) * 100).roundToInt()}%"

private val ADDED_MONTHS = arrayOf(
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN",
    "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
)

/** Catalogue-style date: 01 JAN 1970. UTC so the index reads identically everywhere. */
fun formatAdded(unixSeconds: Long): String {
    val calendar = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply {
        timeInMillis = unixSeconds * 1000L
    }
    val day = calendar.get(Calendar.DAY_OF_MONTH).toString().padStart(2, '0')
    return "$day ${ADDED_MONTHS[calendar.get(Calendar.MONTH)]} ${calendar.get(Calendar.YEAR)}"
}
