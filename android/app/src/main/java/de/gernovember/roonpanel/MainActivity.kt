package de.gernovember.roonpanel

import android.Manifest
import android.app.Activity
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.util.TypedValue
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/** Einstiegsseite: Status, Freigabe-Hinweis, Berechtigungen, Widget hinzufügen, Log. */
class MainActivity : Activity() {
    private lateinit var status: TextView
    private lateinit var hint: TextView
    private lateinit var nowPlaying: TextView
    private lateinit var btnNotif: Button
    private lateinit var btnBattery: Button
    private lateinit var btnStartStop: Button
    private val listener: () -> Unit = { render() }

    private fun dpi(v: Float) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics).toInt()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AppLog.init(this)
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dpi(20f), dpi(28f), dpi(20f), dpi(28f))
        }
        fun text(size: Float, color: Int, bold: Boolean = false) = TextView(this).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
            setTextColor(color)
            if (bold) typeface = Typeface.DEFAULT_BOLD
            setPadding(0, dpi(4f), 0, dpi(4f))
        }
        fun button(label: String, onClick: () -> Unit) = Button(this).apply {
            text = label
            isAllCaps = false
            setOnClickListener { onClick() }
        }
        val version = packageManager.getPackageInfo(packageName, 0).versionName
        col.addView(text(24f, Color.WHITE, bold = true).apply { text = getString(R.string.app_name) })
        col.addView(text(13f, Color.argb(140, 255, 255, 255)).apply { text = getString(R.string.version, version) })
        status = text(16f, Color.argb(230, 255, 255, 255)).apply { setPadding(0, dpi(18f), 0, dpi(4f)) }
        col.addView(status)
        hint = text(14f, Color.argb(255, 255, 200, 120))
        col.addView(hint)
        nowPlaying = text(14f, Color.argb(170, 255, 255, 255))
        col.addView(nowPlaying)

        val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dpi(8f) }
        btnNotif = button(getString(R.string.allow_notifications)) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        btnBattery = button(getString(R.string.battery)) {
            startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
        }
        val btnWidget = button(getString(R.string.add_widget)) {
            val mgr = AppWidgetManager.getInstance(this)
            if (mgr.isRequestPinAppWidgetSupported) {
                mgr.requestPinAppWidget(ComponentName(this, PanelWidget::class.java), null, null)
            }
        }
        val btnZone = button(getString(R.string.choose_zone)) {
            startActivity(Intent(this, ListActivity::class.java).putExtra(ListActivity.EXTRA_MODE, ListActivity.MODE_ZONES))
        }
        val btnLog = button(getString(R.string.share_log)) { shareLog() }
        btnStartStop = button("") {
            if (RoonService.running) {
                startService(RoonService.intent(this, RoonService.ACTION_STOP))
                window.decorView.postDelayed({ render() }, 400)
            } else {
                RoonService.start(this)
            }
        }
        for (b in listOf(btnNotif, btnBattery, btnWidget, btnZone, btnLog, btnStartStop)) col.addView(b, lp)
        col.addView(text(12f, Color.argb(110, 255, 255, 255)).apply {
            text = getString(R.string.about)
            setPadding(0, dpi(20f), 0, 0)
        })
        setContentView(ScrollView(this).apply { addView(col) })

        if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        if (!RoonService.running) RoonService.start(this)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        render()
    }

    override fun onResume() {
        super.onResume()
        Store.addListener(listener)
        render()
    }

    override fun onPause() {
        Store.removeListener(listener)
        super.onPause()
    }

    private fun render() {
        val running = RoonService.running
        status.text = if (running) Store.status else getString(R.string.stopped)
        val auth = Store.needsAuth
        hint.text = if (running && auth != null) getString(R.string.enable_in_roon, auth) else ""
        hint.visibility = if (hint.text.isNullOrEmpty()) android.view.View.GONE else android.view.View.VISIBLE
        val z = if (running) Store.current(this) else null
        nowPlaying.text = when {
            z == null -> ""
            z.track == null -> getString(R.string.zone_line, z.name, getString(R.string.nothing_playing))
            else -> getString(R.string.zone_line, z.name, "${z.track.title} – ${z.track.artist}")
        }
        btnNotif.visibility = if (checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) android.view.View.GONE else android.view.View.VISIBLE
        val pm = getSystemService(PowerManager::class.java)
        btnBattery.visibility = if (pm.isIgnoringBatteryOptimizations(packageName)) android.view.View.GONE else android.view.View.VISIBLE
        btnStartStop.text = getString(if (running) R.string.stop else R.string.start)
    }

    private fun shareLog() {
        val f = AppLog.file(this)
        val body = if (f.exists()) f.readText().takeLast(60_000) else getString(R.string.log_empty)
        val i = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, "Roon Panel Log")
            putExtra(Intent.EXTRA_TEXT, body)
        }
        startActivity(Intent.createChooser(i, getString(R.string.share_log)))
    }
}
