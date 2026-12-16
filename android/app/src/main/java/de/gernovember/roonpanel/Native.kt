package de.gernovember.roonpanel

/** Native Bibliothek (Rust, android/rust): Roon-Anbindung und Bewertung über das interne Protokoll. */
object Native {
    init {
        System.loadLibrary("roonpanel")
    }

    /** Startet die Verbindung (nur beim ersten Aufruf); danach wird nur der Empfänger ersetzt. */
    @JvmStatic external fun start(dataDir: String, bridge: Bridge)

    @JvmStatic external fun cover(key: String)

    /** ctl: 0 = Play/Pause, 1 = Zurück, 2 = Vor */
    @JvmStatic external fun control(zone: String, ctl: Int)

    @JvmStatic external fun volumeStep(outputs: Array<String>, steps: Int)

    @JvmStatic external fun volume(outputs: Array<String>, values: DoubleArray)

    @JvmStatic external fun mute(outputs: Array<String>, on: Boolean)

    /** length: NaN = unbekannt */
    @JvmStatic external fun readRating(zone: String, key: String, title: String, length: Double)

    /** stars: 0 = Bewertung entfernen, 1..10 = halbe Sterne */
    @JvmStatic external fun setRating(zone: String, key: String, title: String, length: Double, stars: Int)

    /** Die letzten gespielten Titel aus Roons Verlauf (Antwort: Bridge.onHistory) */
    @JvmStatic external fun history(limit: Int)

    /** Bewertung eines gespielten Titels; stars: 0 = entfernen, 1..10 = halbe Sterne */
    @JvmStatic external fun setHistoryRating(libraryId: Long, title: String, length: Double, stars: Int)

    @JvmStatic external fun queue(zone: String)

    @JvmStatic external fun playFromHere(zone: String, id: Long)
}

/** Rückrufe aus Rust. Kommen auf Hintergrund-Threads an. */
interface Bridge {
    fun onLog(msg: String)
    fun onStatus(msg: String)
    fun onNeedsAuth(core: String)
    fun onReset()
    fun onZone(json: String)
    fun onRemoved(zone: String)
    /** seek: NaN = unbekannt */
    fun onSeek(zone: String, seek: Double)
    /** argb null = Cover nicht geladen */
    fun onCover(key: String, width: Int, height: Int, argb: IntArray?)
    fun onQueue(zone: String, json: String?, error: String?)
    /** stars: -1 = nicht in der Bibliothek, 0 = keine Bewertung, 1..10 = halbe Sterne */
    fun onRating(key: String, stars: Int, error: String?)
    /** JSON-Liste der gespielten Titel (neueste zuerst) oder Fehler */
    fun onHistory(json: String?, error: String?)
    /** stars wie bei onRating, -2 = unbekannt */
    fun onHistoryRating(libraryId: Long, stars: Int, error: String?)
}
