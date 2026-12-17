package de.gernovember.roonpanel

import android.app.Activity
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.util.TypedValue
import android.annotation.SuppressLint
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/** Wiedergabeliste bzw. Zonenwahl im Stil des Panels (dunkle Karte über dem Startbildschirm). */
class ListActivity : Activity() {
    companion object {
        const val EXTRA_MODE = "mode"
        const val MODE_QUEUE = "queue"
        const val MODE_ZONES = "zones"
        const val HISTORY_ROWS = 20
    }

    private lateinit var rows: LinearLayout
    private lateinit var header: TextView
    private lateinit var detail: TextView
    private lateinit var scroll: ScrollView
    private var scrolledToCurrent = false
    private var mode = MODE_QUEUE
    private var zoneId: String? = null
    private val listener: () -> Unit = { render() }

    private fun dp(v: Float) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics)
    private fun dpi(v: Float) = dp(v).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        mode = intent.getStringExtra(EXTRA_MODE) ?: MODE_QUEUE

        val card = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                setColor(Color.argb(240, 22, 22, 26))
                cornerRadius = dp(20f)
                setStroke(dpi(1f), Color.argb(40, 255, 255, 255))
            }
            setPadding(dpi(8f), dpi(10f), dpi(8f), dpi(10f))
        }
        val head = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(dpi(12f), dpi(4f), dpi(12f), dpi(10f))
        }
        header = TextView(this).apply {
            setTextColor(Color.argb(150, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            letterSpacing = 0.06f
            typeface = Typeface.DEFAULT_BOLD
        }
        detail = TextView(this).apply {
            setTextColor(Color.argb(120, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            gravity = Gravity.END
        }
        head.addView(header, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        head.addView(detail)
        card.addView(head)
        card.addView(View(this).apply { setBackgroundColor(Color.argb(30, 255, 255, 255)) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dpi(1f)))
        rows = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        scroll = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            addView(rows)
        }
        card.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        // Klick neben die Karte schließt
        val outer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dpi(16f), dpi(48f), dpi(16f), dpi(48f))
            setOnClickListener { finish() }
        }
        card.isClickable = true
        outer.addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        setContentView(outer)

        if (!RoonService.running) RoonService.start(this)
        zoneId = Store.current(this)?.id
        if (mode == MODE_QUEUE) {
            Store.queue = null
            Store.queueError = null
            Store.history = null
            Store.historyError = null
            zoneId?.let { Native.queue(it) }
            if (RoonService.running) Native.history(HISTORY_ROWS)
        }
        render()
    }

    override fun onStart() {
        super.onStart()
        Store.addListener(listener)
    }

    override fun onStop() {
        Store.removeListener(listener)
        super.onStop()
        finish()
    }

    private fun row(text: String, right: String, marked: Boolean, mark: String, enabled: Boolean = true, onClick: (() -> Unit)?) {
        val r = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dpi(46f)
            setPadding(dpi(12f), 0, dpi(12f), 0)
            background = getDrawable(R.drawable.row_bg)
            if (onClick != null && enabled) setOnClickListener { onClick() }
            alpha = if (enabled) 1f else 0.4f
        }
        val m = TextView(this).apply {
            this.text = if (marked) mark else ""
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setWidth(dpi(22f))
        }
        val t = TextView(this).apply {
            this.text = text
            setTextColor(if (marked) Color.WHITE else Color.argb(220, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            if (marked) typeface = Typeface.DEFAULT_BOLD
            isSingleLine = true
            ellipsize = android.text.TextUtils.TruncateAt.END
        }
        val d = TextView(this).apply {
            this.text = right
            setTextColor(Color.argb(140, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setPadding(dpi(10f), 0, 0, 0)
            isSingleLine = true
        }
        r.addView(m)
        r.addView(t, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        r.addView(d)
        rows.addView(r, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun note(text: String) {
        rows.addView(TextView(this).apply {
            this.text = text
            setTextColor(Color.argb(150, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setPadding(dpi(16f), dpi(14f), dpi(16f), dpi(14f))
        })
    }

    private fun render() {
        rows.removeAllViews()
        if (mode == MODE_ZONES) renderZones() else renderQueue()
    }

    private fun renderZones() {
        header.text = getString(R.string.zone_header)
        detail.text = ""
        val chosen = Store.chosenZone(this)
        row(getString(R.string.zone_auto), getString(R.string.zone_auto_detail), chosen == null, "✓") {
            Store.chooseZone(this, null)
            finish()
        }
        if (Store.zones.isEmpty()) {
            note(if (RoonService.running) Store.status else getString(R.string.tap_to_connect))
            return
        }
        for (z in Store.zones.values) {
            val st = when {
                z.playing -> "▶ " + (z.track?.title ?: "")
                z.state == "paused" -> "❚❚ " + (z.track?.title ?: "")
                else -> ""
            }
            row(z.name, st, chosen == z.id, "✓") {
                Store.chooseZone(this, z.id)
                finish()
            }
        }
    }

    /** Gespielter Titel mit fünf Sternen rechts (linke Hälfte eines Sterns = halber Stern) */
    @SuppressLint("ClickableViewAccessibility")
    private fun historyRow(h: HistoryEntry) {
        val r = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dpi(46f)
            setPadding(dpi(34f), 0, dpi(10f), 0)
        }
        val t = TextView(this).apply {
            text = if (h.artist.isNotEmpty()) "${h.title} – ${h.artist}" else h.title
            setTextColor(Color.argb(150, 255, 255, 255))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            isSingleLine = true
            ellipsize = android.text.TextUtils.TruncateAt.END
        }
        r.addView(t, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        // Tipp auf den Titel: in der Wiedergabeliste dorthin zurückspringen
        r.background = getDrawable(R.drawable.row_bg)
        r.setOnClickListener {
            RoonService.instance?.jumpTo(h.title, h.length)
            finish()
        }
        if (h.rating < 0) {
            r.addView(TextView(this).apply {
                text = getString(if (h.rating == Store.RATING_NOT_IN_LIBRARY) R.string.not_in_library else R.string.rating_unavailable)
                setTextColor(Color.argb(110, 255, 255, 255))
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                setPadding(dpi(10f), 0, 0, 0)
            })
        } else {
            val busy = h.libraryId != null && h.libraryId in Store.historyBusy
            val stars = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(dpi(10f), 0, 0, 0)
                alpha = if (busy) 0.4f else 1f
            }
            for (i in 0 until 5) {
                stars.addView(ImageView(this).apply {
                    setImageResource(
                        when {
                            h.rating >= 2 * (i + 1) -> R.drawable.ic_star_on
                            h.rating == 2 * i + 1 -> R.drawable.ic_star_half
                            else -> R.drawable.ic_star_off
                        },
                    )
                    setPadding(dpi(2f), dpi(8f), dpi(2f), dpi(8f))
                }, LinearLayout.LayoutParams(dpi(24f), dpi(40f)))
            }
            stars.setOnTouchListener { v, ev ->
                if (ev.action == MotionEvent.ACTION_UP && !busy) {
                    val x = ev.x - v.paddingLeft
                    val w = (v.width - v.paddingLeft) / 5f
                    if (x >= 0 && w > 0) {
                        val k = (x / w).toInt().coerceIn(0, 4)
                        val halves = 2 * k + if (x - k * w < w / 2) 1 else 2
                        rateHistory(h, halves)
                    }
                }
                true
            }
            r.addView(stars)
        }
        rows.addView(r, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun rateHistory(h: HistoryEntry, halves: Int) {
        val lib = h.libraryId ?: return // nie etwas zur Bibliothek hinzufügen
        if (h.rating < 0 || lib in Store.historyBusy) return
        val target = if (h.rating == halves) 0 else halves
        AppLog.log("Verlauf: Bewertung ${h.title} → $target")
        Store.historyBusy.add(lib)
        Store.history = Store.history?.map { if (it.libraryId == lib) it.copy(rating = target) else it }
        Native.setHistoryRating(lib, h.title, h.length ?: Double.NaN, target)
        Store.changed()
    }

    private fun renderQueue() {
        header.text = getString(R.string.queue_header)
        val z = zoneId?.let { Store.zones[it] }
        val q = if (Store.queueZone == zoneId) Store.queue else null
        detail.text = q?.let { getString(R.string.queue_count, it.size) } ?: ""
        // Gespielte Titel (älteste oben), darunter laufender und kommende Titel
        val hist = Store.history
        when {
            !RoonService.running -> {}
            hist == null -> note(getString(R.string.history_loading))
            Store.historyError != null -> note(getString(R.string.history_unavailable))
            else -> {
                // Roon trägt den laufenden Titel schon beim Start in den Verlauf ein – nicht doppelt zeigen
                val t = z?.track
                val newest = hist.firstOrNull()
                val skip = t != null && newest != null && newest.title.trim().equals(t.title.trim(), ignoreCase = true) &&
                    (newest.length == null || t.length == null || kotlin.math.abs(newest.length - t.length) <= 1.5)
                (if (skip) hist.drop(1) else hist).asReversed().forEach { historyRow(it) }
            }
        }
        val firstQueueRow = rows.childCount
        if (hist != null && !scrolledToCurrent && q != null) {
            scrolledToCurrent = true
            scroll.post {
                val target = rows.getChildAt(firstQueueRow) ?: return@post
                scroll.scrollTo(0, (target.top - dpi(92f)).coerceAtLeast(0))
            }
        }
        when {
            z == null -> note(if (RoonService.running) Store.status else getString(R.string.tap_to_connect))
            Store.queueError != null && Store.queueZone == zoneId -> note(Store.queueError ?: "")
            q == null -> note(getString(R.string.loading))
            q.isEmpty() -> note(getString(R.string.queue_empty))
            else -> q.forEachIndexed { i, e ->
                val text = if (e.artist.isNotEmpty()) "${e.title} – ${e.artist}" else e.title
                row(text, e.length?.let { fmtTime(it) } ?: "", i == 0, "▶") {
                    Native.playFromHere(z.id, e.id)
                    finish()
                }
            }
        }
    }
}
