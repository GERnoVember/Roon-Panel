package de.gernovember.roonpanel

import android.content.Context
import android.graphics.Bitmap
import android.os.SystemClock
import android.util.LruCache
import org.json.JSONArray
import org.json.JSONObject

data class Output(
    val id: String,
    val kind: String,
    val min: Double,
    val max: Double,
    val value: Double,
    val step: Double,
    val muted: Boolean,
    val label: String,
) {
    val frac: Double get() = if (max > min) ((value - min) / (max - min)).coerceIn(0.0, 1.0) else 0.0
}

data class Track(
    val title: String,
    val artist: String,
    val album: String,
    val imageKey: String?,
    val length: Double?,
)

data class Zone(
    val id: String,
    val name: String,
    val state: String,
    val seek: Double?,
    /** Zeitpunkt (elapsedRealtime), zu dem seek galt */
    val seekAt: Long,
    val key: String?,
    val track: Track?,
    val outputs: List<Output>,
    val canPrev: Boolean,
    val canNext: Boolean,
    val canPlay: Boolean,
    val canPause: Boolean,
) {
    val playing: Boolean get() = state == "playing"

    /** Aktuelle Position, zwischen zwei Seek-Meldungen hochgerechnet */
    fun position(): Double? {
        val s = seek ?: return null
        val p = if (playing) s + (SystemClock.elapsedRealtime() - seekAt) / 1000.0 else s
        val len = track?.length
        return if (len != null) p.coerceIn(0.0, len) else p
    }
}

data class QueueEntry(val id: Long, val title: String, val artist: String, val length: Double?)

/** Gespielter Titel; rating: -2 unbekannt, -1 nicht in Bibliothek, 0 keine, 1..10 halbe Sterne */
data class HistoryEntry(
    val id: String,
    val playedAt: Long,
    val title: String,
    val artist: String,
    val album: String,
    val length: Double?,
    val libraryId: Long?,
    val rating: Int,
)

/** Gemeinsamer Zustand für Dienst, Widget und Listen. Nur auf dem UI-Thread benutzen. */
object Store {
    const val RATING_NOT_IN_LIBRARY = -1
    /** Bewertung konnte nicht gelesen werden (z. B. internes Protokoll geändert) */
    const val RATING_ERROR = -2

    val zones = LinkedHashMap<String, Zone>()
    var status: String = "Nicht verbunden"
    var needsAuth: String? = null
    var connected = false
    val covers = LruCache<String, Bitmap>(6)
    /** Track-Key → -2 (Fehler), -1 (nicht in Bibliothek), 0 (keine), 1..10 (halbe Sterne). Fehlt der Eintrag: wird geladen. */
    val ratings = HashMap<String, Int>()
    val ratingPending = HashSet<String>()
    val coverPending = HashSet<String>()
    /** Zuletzt angezeigte Zone im Automatik-Modus */
    private var lastAuto: String? = null

    var queueZone: String? = null
    var queue: List<QueueEntry>? = null
    var queueError: String? = null

    /** Gespielte Titel, neueste zuerst; null = wird geladen */
    var history: List<HistoryEntry>? = null
    var historyError: String? = null
    val historyBusy = HashSet<Long>()

    private val listeners = LinkedHashSet<() -> Unit>()

    fun addListener(l: () -> Unit) { listeners.add(l) }
    fun removeListener(l: () -> Unit) { listeners.remove(l) }
    fun changed() { listeners.toList().forEach { it() } }

    private fun prefs(ctx: Context) = ctx.getSharedPreferences("roonpanel", Context.MODE_PRIVATE)

    /** Gewählte Zone; null = automatisch die spielende */
    fun chosenZone(ctx: Context): String? = prefs(ctx).getString("zone", null)

    fun chooseZone(ctx: Context, id: String?) {
        prefs(ctx).edit().apply { if (id == null) remove("zone") else putString("zone", id) }.apply()
        changed()
    }

    /** Die Zone, die Widget und Benachrichtigung zeigen */
    fun current(ctx: Context): Zone? {
        chosenZone(ctx)?.let { id -> zones[id]?.let { return it } }
        val last = lastAuto?.let { zones[it] }
        val pick = when {
            last != null && last.playing -> last
            else -> zones.values.firstOrNull { it.playing } ?: last ?: zones.values.firstOrNull { it.track != null } ?: zones.values.firstOrNull()
        }
        lastAuto = pick?.id
        return pick
    }

    fun parseZone(json: String): Zone {
        val o = JSONObject(json)
        val t = o.optJSONObject("track")
        val outs = o.optJSONArray("outputs") ?: JSONArray()
        return Zone(
            id = o.getString("id"),
            name = o.optString("name"),
            state = o.optString("state"),
            seek = o.optDoubleOrNull("seek"),
            seekAt = SystemClock.elapsedRealtime(),
            key = o.optStringOrNull("key"),
            track = t?.let {
                Track(
                    title = it.optString("title"),
                    artist = it.optString("artist"),
                    album = it.optString("album"),
                    imageKey = it.optStringOrNull("image_key"),
                    length = it.optDoubleOrNull("length"),
                )
            },
            outputs = (0 until outs.length()).map { i ->
                val v = outs.getJSONObject(i)
                Output(
                    id = v.getString("id"),
                    kind = v.optString("kind"),
                    min = v.optDouble("min", 0.0),
                    max = v.optDouble("max", 100.0),
                    value = v.optDouble("value", 0.0),
                    step = v.optDouble("step", 1.0),
                    muted = v.optBoolean("muted"),
                    label = v.optString("label"),
                )
            },
            canPrev = o.optBoolean("can_prev"),
            canNext = o.optBoolean("can_next"),
            canPlay = o.optBoolean("can_play"),
            canPause = o.optBoolean("can_pause"),
        )
    }

    fun parseQueue(json: String): List<QueueEntry> {
        val a = JSONArray(json)
        return (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            QueueEntry(o.getLong("id"), o.optString("title"), o.optString("artist"), o.optDoubleOrNull("length"))
        }
    }

    fun parseHistory(json: String): List<HistoryEntry> {
        val a = JSONArray(json)
        return (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            HistoryEntry(
                id = o.optString("id"),
                playedAt = o.optLong("played_at"),
                title = o.optString("title"),
                artist = o.optString("artist"),
                album = o.optString("album"),
                length = o.optDoubleOrNull("length"),
                libraryId = if (o.isNull("library_id")) null else o.optLong("library_id"),
                rating = o.optInt("rating", -2),
            )
        }
    }

    fun reset() {
        zones.clear()
        queue = null
    }
}

private fun JSONObject.optStringOrNull(k: String): String? = if (isNull(k) || !has(k)) null else optString(k)
private fun JSONObject.optDoubleOrNull(k: String): Double? =
    if (isNull(k) || !has(k)) null else optDouble(k).takeIf { !it.isNaN() }

fun fmtTime(secs: Double): String {
    val t = secs.coerceAtLeast(0.0).toLong()
    val h = t / 3600
    val m = (t / 60) % 60
    val s = t % 60
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}
