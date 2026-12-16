package de.gernovember.roonpanel

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.Rating
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** Einfaches Log in filesDir/log.txt (in der App über „Log teilen“ abrufbar). */
object AppLog {
    private var file: File? = null
    private val fmt = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.ROOT)

    fun init(ctx: Context) {
        if (file != null) return
        val f = File(ctx.filesDir, "log.txt")
        if (f.length() > 512 * 1024) f.delete()
        file = f
    }

    fun file(ctx: Context) = File(ctx.filesDir, "log.txt")

    @Synchronized
    fun log(msg: String) {
        Log.i("RoonPanel", msg)
        try {
            file?.appendText("${fmt.format(Date())}  $msg\n")
        } catch (_: Exception) {
        }
    }
}

/**
 * Hält die Verbindung zum Roon Core, versorgt Widget und Mediensteuerung
 * (Benachrichtigung, Sperrbildschirm, Lautstärketasten).
 */
class RoonService : Service(), Bridge {
    companion object {
        const val ACTION_START = "de.gernovember.roonpanel.START"
        const val ACTION_STOP = "de.gernovember.roonpanel.STOP"
        const val ACTION_PLAY_PAUSE = "de.gernovember.roonpanel.PLAY_PAUSE"
        const val ACTION_PREV = "de.gernovember.roonpanel.PREV"
        const val ACTION_NEXT = "de.gernovember.roonpanel.NEXT"
        const val ACTION_VOL_UP = "de.gernovember.roonpanel.VOL_UP"
        const val ACTION_VOL_DOWN = "de.gernovember.roonpanel.VOL_DOWN"
        const val ACTION_MUTE = "de.gernovember.roonpanel.MUTE"
        const val ACTION_RATE = "de.gernovember.roonpanel.RATE"
        const val EXTRA_STARS = "stars"

        private const val CHANNEL = "playback"
        private const val NOTIF_ID = 1

        @Volatile
        var running = false
            private set

        /** Laufender Dienst (nur auf dem UI-Thread benutzen) */
        var instance: RoonService? = null
            private set

        fun intent(ctx: Context, action: String) = Intent(ctx, RoonService::class.java).setAction(action)

        /** Für Widget und Benachrichtigung: startet den Dienst bei Bedarf als Vordergrunddienst. */
        fun pending(ctx: Context, action: String, code: Int, stars: Int = 0): PendingIntent {
            val i = intent(ctx, action).putExtra(EXTRA_STARS, stars)
            return PendingIntent.getForegroundService(ctx, code, i, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }

        fun start(ctx: Context) {
            ctx.startForegroundService(intent(ctx, ACTION_START))
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private lateinit var session: MediaSession
    private var volumeProvider: RemoteVolume? = null
    private var multicast: WifiManager.MulticastLock? = null
    private var shownKey: String? = null
    private var lastWidgetSeek = 0L
    private var lastSessionState: Pair<Int, Double>? = null
    private var lastSessionMetaKey: String? = null
    private val listener: () -> Unit = { refreshAll() }

    private val screenOn = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            PanelWidget.update(this@RoonService)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        AppLog.init(this)
        AppLog.log("Dienst startet, Version ${packageManager.getPackageInfo(packageName, 0).versionName}")
        running = true
        instance = this
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.channel_name), NotificationManager.IMPORTANCE_LOW).apply {
                setShowBadge(false)
            },
        )
        session = MediaSession(this, "RoonPanel").apply {
            setRatingType(Rating.RATING_5_STARS)
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = playPause(wantPlaying = true)
                override fun onPause() = playPause(wantPlaying = false)
                override fun onStop() = playPause(wantPlaying = false)
                override fun onSkipToNext() = control(2)
                override fun onSkipToPrevious() = control(1)
                override fun onSetRating(rating: Rating) {
                    val halves = if (rating.isRated) Math.round(rating.starRating * 2f) else 0
                    rate(halves, toggle = false)
                }
            })
            setSessionActivity(PanelWidget.openRoonIntent(this@RoonService))
            isActive = true
        }
        goForeground()
        multicast = (applicationContext.getSystemService(WIFI_SERVICE) as WifiManager)
            .createMulticastLock("roonpanel-sood").apply {
                setReferenceCounted(false)
                acquire()
            }
        registerReceiver(screenOn, IntentFilter(Intent.ACTION_SCREEN_ON), RECEIVER_NOT_EXPORTED)
        Store.addListener(listener)
        Native.start(filesDir.absolutePath, this)
        refreshAll()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!goForeground()) return START_NOT_STICKY
        when (intent?.action) {
            ACTION_STOP -> {
                AppLog.log("Dienst beendet (Nutzer)")
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_PLAY_PAUSE -> { cancelJump(); playPause(null) }
            ACTION_PREV -> { cancelJump(); control(1) }
            ACTION_NEXT -> { cancelJump(); control(2) }
            ACTION_VOL_UP -> volumeStep(1)
            ACTION_VOL_DOWN -> volumeStep(-1)
            ACTION_MUTE -> toggleMute()
            ACTION_RATE -> rate(intent.getIntExtra(EXTRA_STARS, 0), toggle = true)
        }
        return START_STICKY
    }

    override fun onDestroy() {
        running = false
        instance = null
        jump = null
        Store.removeListener(listener)
        try {
            unregisterReceiver(screenOn)
        } catch (_: Exception) {
        }
        multicast?.release()
        session.isActive = false
        session.release()
        PanelWidget.update(this)
        super.onDestroy()
    }

    /** Muss nach jedem startForegroundService aufgerufen werden. */
    private fun goForeground(): Boolean = try {
        startForeground(NOTIF_ID, buildNotification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        true
    } catch (e: Exception) {
        AppLog.log("startForeground fehlgeschlagen: $e")
        stopSelf()
        false
    }

    // ------------------------------------------------------------------ Befehle

    private fun zone(): Zone? = Store.current(this)

    private fun control(ctl: Int) {
        val z = zone() ?: return
        Native.control(z.id, ctl)
    }

    private fun playPause(wantPlaying: Boolean?) {
        val z = zone() ?: return
        if (wantPlaying != null && wantPlaying == z.playing) return
        Native.control(z.id, 0)
    }

    private fun volumeStep(dir: Int) {
        val z = zone() ?: return
        val outs = z.outputs.map { it.id }.toTypedArray()
        if (outs.isNotEmpty()) Native.volumeStep(outs, dir)
    }

    private fun toggleMute() {
        val z = zone() ?: return
        if (z.outputs.isEmpty()) return
        val on = !z.outputs.all { it.muted }
        Native.mute(z.outputs.map { it.id }.toTypedArray(), on)
    }

    /** toggle: Tipp auf die aktuelle Bewertung entfernt sie (wie am Windows-Panel) */
    private fun rate(stars: Int, toggle: Boolean) {
        val z = zone() ?: return
        val key = z.key ?: return
        val t = z.track ?: return
        val cur = Store.ratings[key] ?: return // noch nicht geladen
        if (cur < 0) return // nicht in der Bibliothek oder Fehler: nie etwas zur Bibliothek hinzufügen
        if (key in Store.ratingPending) return
        val target = if (toggle && cur == stars) 0 else stars.coerceIn(0, 10)
        if (target == cur) return
        Store.ratingPending.add(key)
        AppLog.log("Bewertung setzen: ${t.title} → $target")
        Native.setRating(z.id, key, t.title, t.length ?: Double.NaN, target)
        Store.changed()
    }

    // ------------------------------------------------------------------ Zurückspringen

    /** Schritt für Schritt „Zurück“, bis der gewünschte (gespielte) Titel läuft */
    private class Jump(
        val zone: String,
        val title: String,
        val length: Double?,
        val wasPlaying: Boolean,
        var stepping: Boolean = false,
        var steps: Int = 0,
        var misses: Int = 0,
        var keyAtSend: String? = null,
        var sentAt: Long = SystemClock.elapsedRealtime(),
    )

    private var jump: Jump? = null
    private val jumpTick = object : Runnable {
        override fun run() {
            if (jump == null) return
            jumpStep()
            if (jump != null) main.postDelayed(this, 150)
        }
    }

    private fun isTarget(title: String, length: Double?): Boolean {
        val t = zone()?.track ?: return false
        val lenOk = t.length == null || length == null || kotlin.math.abs(t.length - length) <= 1.5
        return lenOk && t.title.trim().equals(title.trim(), ignoreCase = true)
    }

    fun jumpTo(title: String, length: Double?) {
        val z = zone() ?: return
        if (isTarget(title, length)) return
        if (!z.canPrev) {
            android.widget.Toast.makeText(this, getString(R.string.jump_impossible), android.widget.Toast.LENGTH_LONG).show()
            return
        }
        AppLog.log("Zurückspringen zu „$title“ (läuft: ${z.playing})")
        jump = Jump(z.id, title, length, z.playing)
        if (z.playing) Native.control(z.id, 0)
        main.removeCallbacks(jumpTick)
        main.postDelayed(jumpTick, 150)
    }

    private fun cancelJump() {
        if (jump != null) AppLog.log("Zurückspringen abgebrochen (Bedienung)")
        jump = null
        main.removeCallbacks(jumpTick)
    }

    private fun jumpSendPrev(j: Jump) {
        j.keyAtSend = zone()?.key
        j.sentAt = SystemClock.elapsedRealtime()
        j.stepping = true
        Native.control(j.zone, 1)
    }

    private fun jumpFinish(ok: Boolean) {
        val j = jump ?: return
        jump = null
        main.removeCallbacks(jumpTick)
        val z = zone()
        if (z != null && z.id == j.zone && z.playing != j.wasPlaying) Native.control(z.id, 0)
        AppLog.log("Zurückspringen zu „${j.title}“: ${if (ok) "erreicht" else "abgebrochen"} nach ${j.steps} Schritten")
        if (!ok) {
            android.widget.Toast.makeText(this, getString(R.string.jump_not_found, j.title), android.widget.Toast.LENGTH_LONG).show()
        }
    }

    private fun jumpStep() {
        val j = jump ?: return
        val z = zone()
        if (z == null || z.id != j.zone) {
            jump = null
            return
        }
        val elapsed = SystemClock.elapsedRealtime() - j.sentAt
        if (!j.stepping) {
            // Erst pausieren, damit die Titel dazwischen nicht anspielen
            if (!z.playing || elapsed > 1500) jumpSendPrev(j)
            return
        }
        if (z.key != j.keyAtSend) {
            j.steps++
            j.misses = 0
            when {
                isTarget(j.title, j.length) -> jumpFinish(true)
                j.steps >= 20 || !z.canPrev -> jumpFinish(false)
                else -> jumpSendPrev(j)
            }
        } else if (elapsed > 2000) {
            // Kein Wechsel: erster Druck sprang nur an den Titelanfang – noch einmal
            j.misses++
            if (j.misses >= 2 || !z.canPrev) jumpFinish(false) else jumpSendPrev(j)
        }
    }

    // ------------------------------------------------------------------ Anzeige

    private fun refreshAll() {
        val z = zone()
        // Cover und Bewertung für den angezeigten Titel anfordern
        if (z != null && z.key != null && z.track != null) {
            val key = z.key
            val img = z.track.imageKey
            if (img != null && Store.covers.get(img) == null && img !in Store.coverPending) {
                Store.coverPending.add(img)
                Native.cover(img)
            }
            if (key != shownKey || (Store.ratings[key] == null && key !in Store.ratingPending)) {
                if (Store.ratings[key] == null && key !in Store.ratingPending) {
                    Store.ratingPending.add(key)
                    Native.readRating(z.id, key, z.track.title, z.track.length ?: Double.NaN)
                }
            }
            shownKey = key
        }
        updateSession(z)
        updateVolume(z)
        getSystemService(NotificationManager::class.java).notify(NOTIF_ID, buildNotification())
        PanelWidget.update(this)
    }

    private fun updateVolume(z: Zone?) {
        val out = z?.outputs?.firstOrNull()
        if (out == null) {
            if (volumeProvider != null) {
                session.setPlaybackToLocal(android.media.AudioAttributes.Builder().build())
                volumeProvider = null
            }
            return
        }
        val cur = (out.frac * 100).toInt()
        val vp = volumeProvider
        if (vp == null) {
            val p = RemoteVolume(cur)
            session.setPlaybackToRemote(p)
            volumeProvider = p
        } else if (vp.currentVolume != cur) {
            vp.currentVolume = cur
        }
    }

    private inner class RemoteVolume(cur: Int) : VolumeProvider(VOLUME_CONTROL_RELATIVE, 100, cur) {
        override fun onAdjustVolume(direction: Int) {
            if (direction != 0) main.post { volumeStep(if (direction > 0) 1 else -1) }
        }
    }

    private fun updateSession(z: Zone?) {
        val t = z?.track
        val metaKey = listOf(z?.key, t?.imageKey?.let { Store.covers.get(it) != null }, z?.key?.let { Store.ratings[it] }).toString()
        if (metaKey != lastSessionMetaKey) {
            lastSessionMetaKey = metaKey
            val m = MediaMetadata.Builder()
            if (t != null) {
                m.putString(MediaMetadata.METADATA_KEY_TITLE, t.title)
                m.putString(MediaMetadata.METADATA_KEY_ARTIST, t.artist)
                m.putString(MediaMetadata.METADATA_KEY_ALBUM, t.album)
                t.length?.let { m.putLong(MediaMetadata.METADATA_KEY_DURATION, (it * 1000).toLong()) }
                t.imageKey?.let { Store.covers.get(it) }?.let { m.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
                val r = z.key?.let { Store.ratings[it] }
                if (r != null && r >= 0) {
                    m.putRating(
                        MediaMetadata.METADATA_KEY_USER_RATING,
                        if (r == 0) Rating.newUnratedRating(Rating.RATING_5_STARS) else Rating.newStarRating(Rating.RATING_5_STARS, r / 2f),
                    )
                }
            }
            session.setMetadata(m.build())
        }
        val state = when {
            z == null || t == null -> PlaybackState.STATE_NONE
            z.playing -> PlaybackState.STATE_PLAYING
            z.state == "loading" -> PlaybackState.STATE_BUFFERING
            z.state == "paused" -> PlaybackState.STATE_PAUSED
            else -> PlaybackState.STATE_STOPPED
        }
        val pos = z?.position() ?: 0.0
        val last = lastSessionState
        // Nur aktualisieren, wenn sich Zustand ändert oder die Position spürbar abweicht
        if (last == null || last.first != state || kotlin.math.abs(last.second - pos) > 2.0) {
            var actions = PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                PlaybackState.ACTION_STOP or PlaybackState.ACTION_SET_RATING
            if (z?.canNext == true) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
            if (z?.canPrev == true) actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
            session.setPlaybackState(
                PlaybackState.Builder()
                    .setActions(actions)
                    .setState(state, (pos * 1000).toLong(), if (state == PlaybackState.STATE_PLAYING) 1f else 0f, SystemClock.elapsedRealtime())
                    .build(),
            )
        }
        lastSessionState = state to pos
    }

    private fun buildNotification(): Notification {
        val z = if (::session.isInitialized) zone() else null
        val t = z?.track
        val b = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat)
            .setOngoing(true)
            .setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setContentIntent(PanelWidget.openRoonIntent(this))
        if (t != null) {
            b.setContentTitle(t.title).setContentText(t.artist).setSubText(z.name)
            t.imageKey?.let { Store.covers.get(it) }?.let { b.setLargeIcon(it) }
        } else {
            b.setContentTitle(getString(R.string.app_name)).setContentText(Store.status)
        }
        if (::session.isInitialized) {
            val playing = z?.playing == true
            b.addAction(Notification.Action.Builder(null, getString(R.string.prev), pending(this, ACTION_PREV, 101)).build())
            b.addAction(
                Notification.Action.Builder(
                    null,
                    getString(if (playing) R.string.pause else R.string.play),
                    pending(this, ACTION_PLAY_PAUSE, 102),
                ).build(),
            )
            b.addAction(Notification.Action.Builder(null, getString(R.string.next), pending(this, ACTION_NEXT, 103)).build())
            b.setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
        }
        return b.build()
    }

    /** Fortschritt im Widget: höchstens einmal pro Sekunde und nur bei eingeschaltetem Bildschirm */
    private fun seekTick() {
        val now = SystemClock.elapsedRealtime()
        if (now - lastWidgetSeek < 900) return
        if (!(getSystemService(POWER_SERVICE) as PowerManager).isInteractive) return
        lastWidgetSeek = now
        PanelWidget.updateProgress(this)
    }

    // ------------------------------------------------------------------ Bridge (Hintergrund-Threads)

    override fun onLog(msg: String) = AppLog.log(msg)

    override fun onStatus(msg: String) = main.post {
        Store.status = msg
        if (msg.startsWith("Verbunden")) {
            Store.needsAuth = null
            Store.connected = true
        } else {
            Store.connected = false
        }
        Store.changed()
    }.let { }

    override fun onNeedsAuth(core: String) = main.post {
        Store.needsAuth = core
        Store.changed()
    }.let { }

    override fun onReset() = main.post {
        Store.reset()
        Store.changed()
    }.let { }

    override fun onZone(json: String) = main.post {
        try {
            val z = Store.parseZone(json)
            Store.zones[z.id] = z
            Store.changed()
        } catch (e: Exception) {
            AppLog.log("Zone nicht lesbar: $e")
        }
    }.let { }

    override fun onRemoved(zone: String) = main.post {
        Store.zones.remove(zone)
        Store.changed()
    }.let { }

    override fun onSeek(zone: String, seek: Double) = main.post {
        val z = Store.zones[zone] ?: return@post
        Store.zones[zone] = z.copy(seek = if (seek.isNaN()) null else seek, seekAt = SystemClock.elapsedRealtime())
        if (zone == Store.current(this)?.id) {
            updateSession(Store.zones[zone])
            seekTick()
        }
    }.let { }

    override fun onCover(key: String, width: Int, height: Int, argb: IntArray?) {
        val bmp = if (argb != null && width > 0 && height > 0) {
            Bitmap.createBitmap(argb, width, height, Bitmap.Config.ARGB_8888)
        } else {
            null
        }
        main.post {
            Store.coverPending.remove(key)
            if (bmp != null) Store.covers.put(key, bmp)
            Store.changed()
        }
    }

    override fun onQueue(zone: String, json: String?, error: String?) = main.post {
        Store.queueZone = zone
        Store.queue = json?.let { runCatching { Store.parseQueue(it) }.getOrNull() }
        Store.queueError = error
        Store.changed()
    }.let { }

    override fun onHistory(json: String?, error: String?) = main.post {
        if (json != null) {
            Store.history = runCatching { Store.parseHistory(json) }.getOrElse {
                Store.historyError = "Verlauf nicht lesbar"
                emptyList()
            }
            Store.historyError = null
        } else {
            Store.history = emptyList()
            Store.historyError = error ?: "Fehler"
            AppLog.log("Verlauf: $error")
        }
        Store.changed()
    }.let { }

    override fun onHistoryRating(libraryId: Long, stars: Int, error: String?) = main.post {
        Store.historyBusy.remove(libraryId)
        if (error != null) AppLog.log("Verlauf, Bewertung: $error")
        Store.history = Store.history?.map { if (it.libraryId == libraryId) it.copy(rating = stars) else it }
        // Läuft derselbe Titel gerade, Sterne im Widget neu lesen
        val z = zone()
        val t = z?.track
        val h = Store.history?.firstOrNull { it.libraryId == libraryId }
        if (z?.key != null && t != null && h != null && h.title.equals(t.title, ignoreCase = true) && z.key !in Store.ratingPending) {
            Store.ratings.remove(z.key)
        }
        Store.changed()
    }.let { }

    override fun onRating(key: String, stars: Int, error: String?) = main.post {
        Store.ratingPending.remove(key)
        if (error == null) {
            Store.ratings[key] = stars
            // Gleichen Titel im Verlauf mitziehen (Abgleich über Titel und Länge)
            val t = Store.zones.values.firstOrNull { it.key == key }?.track
            if (t != null && stars >= 0) {
                Store.history = Store.history?.map {
                    val sameLen = it.length == null || t.length == null || kotlin.math.abs(it.length - t.length) <= 1.5
                    if (it.rating >= 0 && sameLen && it.title.equals(t.title, ignoreCase = true)) it.copy(rating = stars) else it
                }
            }
        } else {
            AppLog.log("Bewertung: $error")
            // Bei Fehler bleibt die bisherige Anzeige; fehlt sie, zeigt das Widget keine Sterne
            if (Store.ratings[key] == null) Store.ratings[key] = Store.RATING_ERROR
        }
        Store.changed()
    }.let { }
}
