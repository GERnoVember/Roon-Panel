package de.gernovember.roonpanel

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.view.View
import android.widget.RemoteViews

/** Startbildschirm-Widget. Den Inhalt liefert RoonService; ohne Dienst zeigt es „Tippen zum Verbinden“. */
class PanelWidget : AppWidgetProvider() {

    override fun onUpdate(ctx: Context, mgr: AppWidgetManager, ids: IntArray) {
        mgr.updateAppWidget(ids, build(ctx))
    }

    companion object {
        private val STARS = intArrayOf(R.id.star1, R.id.star2, R.id.star3, R.id.star4, R.id.star5)
        private val STARS_L = intArrayOf(R.id.star1_l, R.id.star2_l, R.id.star3_l, R.id.star4_l, R.id.star5_l)
        private val STARS_R = intArrayOf(R.id.star1_r, R.id.star2_r, R.id.star3_r, R.id.star4_r, R.id.star5_r)
        private var widgetCover: Pair<String, Bitmap>? = null

        private fun ids(ctx: Context): IntArray =
            AppWidgetManager.getInstance(ctx).getAppWidgetIds(ComponentName(ctx, PanelWidget::class.java))

        fun update(ctx: Context) {
            val ids = ids(ctx)
            if (ids.isEmpty()) return
            AppWidgetManager.getInstance(ctx).updateAppWidget(ids, build(ctx))
        }

        /** Nur Zeitangaben und Fortschritt (jede Sekunde) */
        fun updateProgress(ctx: Context) {
            val ids = ids(ctx)
            if (ids.isEmpty()) return
            val v = RemoteViews(ctx.packageName, R.layout.widget_panel)
            setProgress(v, Store.current(ctx))
            AppWidgetManager.getInstance(ctx).partiallyUpdateAppWidget(ids, v)
        }

        /** Öffnet die Roon-App (sonst Roon ARC, sonst diese App) */
        fun openRoonIntent(ctx: Context): PendingIntent {
            val pm = ctx.packageManager
            val i = pm.getLaunchIntentForPackage("com.roon.mobile")
                ?: pm.getLaunchIntentForPackage("com.roon.onthego")
                ?: Intent(ctx, MainActivity::class.java)
            i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            return PendingIntent.getActivity(ctx, 1, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }

        private fun listIntent(ctx: Context, mode: String, code: Int): PendingIntent {
            val i = Intent(ctx, ListActivity::class.java)
                .putExtra(ListActivity.EXTRA_MODE, mode)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            return PendingIntent.getActivity(ctx, code, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }

        private fun setProgress(v: RemoteViews, z: Zone?) {
            val len = z?.track?.length
            val pos = z?.position()
            v.setTextViewText(R.id.time_pos, pos?.let { fmtTime(it) } ?: "")
            v.setTextViewText(R.id.time_len, len?.let { fmtTime(it) } ?: "")
            val p = if (len != null && len > 0 && pos != null) ((pos / len) * 1000).toInt().coerceIn(0, 1000) else 0
            v.setProgressBar(R.id.progress, 1000, p, false)
            v.setViewVisibility(R.id.progress_row, if (z?.track != null) View.VISIBLE else View.INVISIBLE)
        }

        /** Cover fürs Widget verkleinern (spart Speicher bei jeder Aktualisierung) */
        private fun widgetBitmap(key: String, full: Bitmap): Bitmap {
            widgetCover?.let { if (it.first == key) return it.second }
            val px = 240
            val b = if (full.width > px) Bitmap.createScaledBitmap(full, px, px * full.height / full.width, true) else full
            widgetCover = key to b
            return b
        }

        fun build(ctx: Context): RemoteViews {
            val v = RemoteViews(ctx.packageName, R.layout.widget_panel)
            val z = if (RoonService.running) Store.current(ctx) else null
            val t = z?.track

            // Cover und Karte: Roon öffnen; ohne Dienst: Dienst starten
            if (!RoonService.running) {
                val start = RoonService.pending(ctx, RoonService.ACTION_START, 200)
                v.setOnClickPendingIntent(R.id.root, start)
                v.setOnClickPendingIntent(R.id.cover, start)
                v.setOnClickPendingIntent(R.id.texts, start)
                v.setTextViewText(R.id.title, ctx.getString(R.string.app_name))
                v.setTextViewText(R.id.artist, ctx.getString(R.string.tap_to_connect))
                v.setTextViewText(R.id.album, "")
                v.setImageViewResource(R.id.cover, R.drawable.cover_placeholder)
                setStars(ctx, v, null, null)
                setProgress(v, null)
                setControls(ctx, v, null)
                return v
            }
            val open = openRoonIntent(ctx)
            v.setOnClickPendingIntent(R.id.cover, open)
            v.setOnClickPendingIntent(R.id.texts, open)
            v.setOnClickPendingIntent(R.id.btn_queue, listIntent(ctx, ListActivity.MODE_QUEUE, 300))
            v.setOnClickPendingIntent(R.id.btn_zone, listIntent(ctx, ListActivity.MODE_ZONES, 301))

            if (t == null) {
                v.setTextViewText(R.id.title, z?.name ?: ctx.getString(R.string.app_name))
                v.setTextViewText(
                    R.id.artist,
                    when {
                        Store.needsAuth != null -> ctx.getString(R.string.enable_in_roon_short)
                        z != null -> ctx.getString(R.string.nothing_playing)
                        else -> Store.status
                    },
                )
                v.setTextViewText(R.id.album, "")
                v.setImageViewResource(R.id.cover, R.drawable.cover_placeholder)
            } else {
                v.setTextViewText(R.id.title, t.title)
                v.setTextViewText(R.id.artist, t.artist)
                v.setTextViewText(R.id.album, t.album)
                val bmp = t.imageKey?.let { k -> Store.covers.get(k)?.let { widgetBitmap(k, it) } }
                if (bmp != null) v.setImageViewBitmap(R.id.cover, bmp) else v.setImageViewResource(R.id.cover, R.drawable.cover_placeholder)
            }
            setStars(ctx, v, z, t)
            setProgress(v, z)
            setControls(ctx, v, z)
            return v
        }

        private fun setStars(ctx: Context, v: RemoteViews, z: Zone?, t: Track?) {
            val key = z?.key
            val r = if (key != null && t != null) Store.ratings[key] else null
            val pending = key != null && key in Store.ratingPending
            when {
                t == null || key == null -> {
                    v.setViewVisibility(R.id.stars, View.INVISIBLE)
                    v.setViewVisibility(R.id.rating_note, View.GONE)
                }
                r == Store.RATING_NOT_IN_LIBRARY || r == Store.RATING_ERROR -> {
                    v.setViewVisibility(R.id.stars, View.GONE)
                    v.setViewVisibility(R.id.rating_note, View.VISIBLE)
                    v.setTextViewText(
                        R.id.rating_note,
                        ctx.getString(if (r == Store.RATING_ERROR) R.string.rating_unavailable else R.string.not_in_library),
                    )
                }
                else -> {
                    v.setViewVisibility(R.id.stars, View.VISIBLE)
                    v.setViewVisibility(R.id.rating_note, View.GONE)
                    val n = r ?: 0
                    // Während des Ladens/Schreibens blass
                    v.setFloat(R.id.stars, "setAlpha", if (r == null || pending) 0.35f else 1f)
                    // n in halben Sternen: linke Hälfte eines Sterns = halber Stern
                    for (i in 0 until 5) {
                        val img = when {
                            n >= 2 * (i + 1) -> R.drawable.ic_star_on
                            n == 2 * i + 1 -> R.drawable.ic_star_half
                            else -> R.drawable.ic_star_off
                        }
                        v.setImageViewResource(STARS[i], img)
                        v.setOnClickPendingIntent(STARS_L[i], RoonService.pending(ctx, RoonService.ACTION_RATE, 400 + 2 * i, 2 * i + 1))
                        v.setOnClickPendingIntent(STARS_R[i], RoonService.pending(ctx, RoonService.ACTION_RATE, 401 + 2 * i, 2 * i + 2))
                    }
                }
            }
        }

        private fun setControls(ctx: Context, v: RemoteViews, z: Zone?) {
            val on = z != null
            v.setImageViewResource(R.id.btn_play, if (z?.playing == true) R.drawable.ic_pause else R.drawable.ic_play)
            v.setFloat(R.id.btn_prev, "setAlpha", if (z?.canPrev == true) 1f else 0.3f)
            v.setFloat(R.id.btn_next, "setAlpha", if (z?.canNext == true) 1f else 0.3f)
            v.setFloat(R.id.btn_play, "setAlpha", if (z != null && (z.canPlay || z.canPause)) 1f else 0.3f)
            val outs = z?.outputs ?: emptyList()
            val volOn = outs.isNotEmpty()
            v.setViewVisibility(R.id.btn_vol_down, if (volOn) View.VISIBLE else View.INVISIBLE)
            v.setViewVisibility(R.id.btn_vol_up, if (volOn) View.VISIBLE else View.INVISIBLE)
            v.setViewVisibility(R.id.vol_label, if (volOn) View.VISIBLE else View.INVISIBLE)
            val muted = volOn && outs.all { it.muted }
            v.setTextViewText(
                R.id.vol_label,
                when {
                    muted -> ctx.getString(R.string.muted)
                    outs.firstOrNull()?.label.isNullOrEmpty() -> "♪"
                    else -> outs.first().label
                },
            )
            if (on) {
                v.setOnClickPendingIntent(R.id.btn_prev, RoonService.pending(ctx, RoonService.ACTION_PREV, 210))
                v.setOnClickPendingIntent(R.id.btn_play, RoonService.pending(ctx, RoonService.ACTION_PLAY_PAUSE, 211))
                v.setOnClickPendingIntent(R.id.btn_next, RoonService.pending(ctx, RoonService.ACTION_NEXT, 212))
                v.setOnClickPendingIntent(R.id.btn_vol_down, RoonService.pending(ctx, RoonService.ACTION_VOL_DOWN, 213))
                v.setOnClickPendingIntent(R.id.btn_vol_up, RoonService.pending(ctx, RoonService.ACTION_VOL_UP, 214))
                v.setOnClickPendingIntent(R.id.vol_label, RoonService.pending(ctx, RoonService.ACTION_MUTE, 215))
            }
        }
    }
}
