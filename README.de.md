# Roon Now Playing Overlay

[English](README.md) · **Deutsch**

Ein kleines „Wird gespielt“-Panel für [Roon](https://roon.app) unter Windows 11, dazu ein Widget für
den Android-Startbildschirm ([unten](#android-widget)) und eine Web-App fürs iPad ([unten](#web-app-ipad-android-browser)). Es zeigt Cover,
Titel, Interpret, Album und Fortschritt und bietet Wiedergabesteuerung, Lautstärke, Wiedergabeliste,
Zonenwahl und eine **Sterne-Bewertung pro Titel** (auch halbe Sterne). Das Panel sitzt an einer wählbaren
Bildschirmposition und bleibt entweder stehen oder erscheint nur, wenn ein neuer Titel beginnt.

- Eine einzelne EXE (ca. 2 MB), ohne Installation und ohne Runtime
- Nimmt keinen Fokus, erscheint nicht in Taskleiste oder Alt+Tab
- Scharf bei jeder Windows-Skalierung (Per-Monitor-DPI)
- Bedienung im Panel selbst und über das Tray-Symbol, Einstellungen werden gespeichert

<p align="center">
  <img src="docs/panel.png" alt="Schmales Panel mit Cover, Titel, Fortschritt, Steuerung und Sterne-Bewertung" width="430">
  <img src="docs/panel-expanded.png" alt="Panel mit eingeblendeten Rand-Buttons und nach oben aufgeklappter Wiedergabeliste" width="430">
</p>
<p align="center"><sub>Links: im Ruhezustand. Rechts: Maus an den Rändern, Wiedergabeliste offen. Mit dem Renderer der App erzeugt; Titel und Cover sind ausgedacht.</sub></p>

> **Status:** Getestet unter Windows 11 Pro mit Roon 2.75 (Build 1727, production), Dezember 2026.
> Die Sterne-Bewertung nutzt Roons *inoffizielles* internes Protokoll (siehe [Sterne-Bewertung](#sterne-bewertung)).

## Download

Alles hängt an jedem Release auf der
[Releases-Seite](https://github.com/GERnoVember/Roon-Panel/releases): `RoonNowPlaying.exe` einzeln,
als ZIP zusammen mit Lizenz und Hinweisen, und `RoonPanel.apk` für Android, `RoonPanelWeb.exe` für die Web-App. `SHA256SUMS.txt` enthält
die Prüfsummen.

## Erste Schritte

1. `RoonNowPlaying.exe` starten.
   - SmartScreen-Warnung (unsignierte EXE): „Weitere Informationen“ → „Trotzdem ausführen“.
   - Firewall-Abfrage: Zugriff für **private Netzwerke** erlauben, sonst wird der Core nicht gefunden.
2. In Roon unter **Einstellungen → Erweiterungen** bei „Now Playing Overlay“ auf **Aktivieren** klicken
   (einmalig, die Kopplung wird gespeichert).
3. Das Programm läuft im Infobereich der Taskleiste (ggf. hinter dem Pfeil ^):
   - **Rechtsklick:** Menü mit Modus, Position (6 Positionen + Mitte), Monitor, Zone, Einblenddauer,
     Größe, Abstand zum Rand, Fortschrittsbalken, Autostart, Demo-Modus
   - **Linksklick** oder **Strg+Alt+N:** Panel sofort ein- oder ausblenden
   - **Maus über dem Symbol:** Panel wird angezeigt, solange die Maus dort bleibt

## Das Panel

| Bereich | Funktion |
|---|---|
| Klick auf die Karte | Holt Roon in den Vordergrund bzw. startet es (`%LOCALAPPDATA%\Roon\Application\Roon.exe`) |
| Titel, Interpret, Album | Lange Zeilen enden mit „…“; mit der Maus darüber läuft der Rest durch |
| Zeitzeile | Position und Titellänge am Fortschrittsbalken |
| ⏮ ⏯ ⏭ | Zurück, Play/Pause, Vor (abgeblendet, wenn Roon es nicht erlaubt) |
| Lautstärke | Regler ziehen oder klicken, Lautsprecher schaltet stumm, Mausrad über dem Panel ändert die Lautstärke. Geräte ohne festen Wert zeigen −/+. Gruppierte Zonen werden anteilig mitgeregelt. |
| Sterne unter dem Cover | Bewertung des Titels, siehe [Sterne-Bewertung](#sterne-bewertung) |
| Linker Rand | **Pinnnadel** (oben): senkrecht = dauerhaft anzeigen, schräg = automatisch ausblenden. **Monitor** (unten): Bildschirm wählen |
| Rechter Rand | **Wiedergabeliste** (oben): die letzten 20 gespielten Titel, die noch in der Wiedergabeliste der Zone stehen, mit ihren Sternen (nachträglich bewertbar), darunter die nächsten Titel – weitere Alben Titel für Titel aufgeklappt; Klick springt direkt zum Titel. **Ausgabegerät** (unten): Zone wählen, deren Infos das Panel zeigt |

Die Buttons links und rechts erscheinen erst, wenn die Maus an den jeweiligen Rand kommt. Die Karte
wächst dann auf dieser Seite, am Bildschirmrand rückt sie dafür etwas nach innen. Eine hauchdünne
Linie an der Kartenkante markiert die Stelle. Wiedergabeliste, Zonen- und Monitorwahl klappen im
gleichen Stil hinter dem Panel heraus. Ein erneuter Klick auf den Button oder ein Klick daneben
schließt sie. Solange die Maus über dem Panel ist, bleibt es sichtbar.

## Sterne-Bewertung

Roon kennt keine Sterne pro Titel (nur Herz und Sperren), und die offizielle
Erweiterungs-API kann Tags weder lesen noch setzen. Das Panel nutzt deshalb **Roons internes
Protokoll**, das auch die Roon-App selbst verwendet (TCP-Port 9332 am Core):

- Bewertungen werden als Roon-Tags **„Rating: 0.5“**, **„Rating: 1“**, **„Rating: 1.5“** … **„Rating: 5“**
  gespeichert. In Roon lässt sich danach filtern und mit Focus suchen.
- Ein Klick auf die linke Hälfte eines Sterns setzt einen halben, auf die rechte Hälfte einen ganzen
  Stern. Andere „Rating:“-Tags des Titels werden entfernt; ein Klick auf die aktuelle Bewertung
  entfernt sie. Fehlende Tags werden beim ersten Gebrauch angelegt.
- Die Wiedergabeliste zeigt zusätzlich die **letzten 20 gespielten Titel**, die noch in der
  Wiedergabeliste der Zone stehen (neueste zuerst; Titel unter 5 Sekunden und doppelte bleiben
  draußen), mit ihren Sternen. So lassen sich Titel nachträglich bewerten. Auch alle Titel des
  laufenden und der nächsten Einträge (Alben Titel für Titel aufgeklappt, wie „Zeige Sätze“ in Roon)
  haben Sterne. Vor einer Änderung prüft das Panel Titel und Länge in der Bibliothek.
- Ein Klick auf einen Titel der Liste springt direkt dorthin. Vorher prüft das Panel, ob an dieser
  Stelle noch derselbe Titel steht; klappt der Sprung nicht, erscheint ein kurzer Hinweis, und an der
  Wiedergabe ändert sich nichts.
- **Das Panel fügt niemals etwas zur Bibliothek hinzu.** Titel außerhalb der Bibliothek zeigen statt
  Sternen den Streaminganbieter (z. B. TIDAL oder Qobuz), oder „nicht in Bibliothek“, falls Roon keinen
  mitliefert, und es wird nichts geändert.
- Vor jeder Änderung prüft das Panel, ob der Titel, der im Core läuft, der angezeigte ist (Titel und,
  falls bekannt, Länge). Sonst tut es nichts.
- Jede Aktion öffnet eine kurze Verbindung zum Core und schließt sie sofort wieder. Jeder Schritt
  steht im Log.

**Bitte beachten:** Das Protokoll ist keine öffentliche Schnittstelle. Roon kann es mit jedem Update
ändern, und Roon Labs weist darauf hin, dass falsche Nutzung im Core Speicher oder Rechenzeit
verschwenden kann. Verschwinden die Sterne nach einem Roon-Update, hat sich vermutlich das Protokoll
geändert. Der Rest des Panels läuft weiter, weil er die offizielle Erweiterungs-API nutzt. Die
Protokoll-Arbeit beruht auf
[roon-api-reverse-engineering](https://github.com/arthursoares/roon-api-reverse-engineering) von
Arthur Soares und [roon-library-controls](https://github.com/Vulkandr/roon-library-controls) von
Vulkandr (beide MIT), siehe [Danksagung](#danksagung).

## Android-Widget

> **Status:** neu, wird auf GitHub gebaut; noch nicht auf einem Handy getestet.

`RoonPanel.apk` (Android 12 oder neuer, 64-Bit-ARM) bringt ein 4×2-Widget für den Startbildschirm
mit denselben Funktionen wie das Windows-Panel, außer den Windows-eigenen (Anpinnen, Monitor): Cover,
Titel, Interpret, Album, Fortschritt, Zurück/Play/Pause/Vor, Lautstärke −/+ (Tipp auf den Wert schaltet
stumm), Wiedergabeliste mit den letzten 20 gespielten Titeln (nachträglich bewerten; Tipp auf einen
kommenden Titel spielt ab dort), Zonenwahl und die **Sterne-Bewertung** mit halben Sternen (linke
Hälfte eines Sterns) – mit derselben Regel: Titel außerhalb der Bibliothek werden nie verändert oder
hinzugefügt.

1. APK installieren (einmalig „Unbekannte Apps installieren“ für Browser oder Dateimanager erlauben).
2. „Roon Panel“ öffnen, Benachrichtigungen erlauben und die Akku-Optimierung ausschalten (empfohlen).
3. In Roon unter **Einstellungen → Erweiterungen** bei **„Now Playing Widget (Android)“** auf
   **Aktivieren** klicken.
4. Widget auf den Startbildschirm legen (lange tippen → Widgets, oder über den Button in der App).

Die App hält im Hintergrund die Verbindung zum Core, sichtbar als Medien-Benachrichtigung. Dadurch
gibt es die Steuerung auch auf dem Sperrbildschirm, und die Lautstärketasten regeln die
Roon-Lautstärke, solange Roon spielt. Das funktioniert nur im Heimnetz (der Core wird per Multicast
gefunden) oder über ein VPN. Bei Problemen teilt „Log teilen“ in der App das Log.

## Web-App (iPad, Android, Browser)

> **Status:** neu; mit Beispieldaten getestet, noch nicht an einem echten Core.

`RoonPanelWeb.exe` ist ein kleiner Dienst für den Windows-Rechner (auch Windows Server), auf dem der
Roon Core läuft. Er hält die Verbindung zu Roon und liefert eine Web-App aus, die in jedem Browser im
Heimnetz läuft und sich auf dem iPad über **Teilen → „Zum Home-Bildschirm“** (Android: **„Zum
Startbildschirm hinzufügen“**) als Vollbild-App ablegen lässt. Funktionen wie beim Panel, außer den
Windows-eigenen: Cover, Titel, Fortschritt, Steuerung, Lautstärke (Tipp auf den Wert schaltet stumm),
Sterne mit halben Stufen (bei Streaming-Titeln außerhalb der Bibliothek der Anbieter), Wiedergabeliste wie im
Panel 1.2.0 (gespielte Titel der Zone, direkter Sprung, Alben aufgeklappt) und Zonenwahl. Quer- und Hochformat; auf Wunsch bleibt der Bildschirm an.

1. `RoonPanelWeb.exe` auf den Rechner mit dem Core legen und doppelklicken (Windows fragt nach
   Administratorrechten). Alternativ in einer Eingabeaufforderung als Administrator
   `RoonPanelWeb.exe install` ausführen (optional `--port 9410`). Das kopiert das Programm
   nach `%ProgramFiles%\RoonPanelWeb`, richtet den Dienst „Roon Panel Web“ (Konto LocalService,
   startet automatisch) ein und erlaubt den Port in der Firewall nur für das lokale Subnetz.
2. In Roon unter **Einstellungen → Erweiterungen** bei **„Now Playing Web“** auf **Aktivieren** klicken.
3. Auf dem iPad `http://<Name des Rechners>:9410/` öffnen und zum Home-Bildschirm hinzufügen.

Den Core findet der Dienst selbst über Roons Netzwerksuche; eingetragen wird keine Adresse.
Einstellungen (`config.json`: `port`, `bind`), Kopplung und `log.txt` liegen in
`%ProgramData%\RoonPanelWeb`. Ein Update: die neue EXE einfach wieder doppelklicken. Sie ersetzt die alte Version; Einstellungen und
die Freigabe in Roon bleiben erhalten. Entfernen:
`RoonPanelWeb.exe uninstall`. Zum Ausprobieren ohne Dienst: `RoonPanelWeb.exe run`, ohne Roon mit
Beispieldaten: `RoonPanelWeb.exe run --demo`.

Das Windows-Panel kann den Dienst als Quelle nutzen (Einstellung `source`, siehe unten). Dann braucht es in
Roon nur die eine Freigabe „Now Playing Web“; das Panel findet den Dienst per UDP-Suche (Port 9410) selbst.

Grenzen der Web-App: kein Widget auf dem Home-Bildschirm, keine Steuerung auf dem Sperrbildschirm, und
sie braucht den laufenden Dienst. Die Seite hat keine Anmeldung; jeder im Heimnetz kann sie öffnen.
Nicht ins Internet freigeben.

## Einstellungen und Dateien

Einstellungen, Roon-Kopplung und `log.txt` liegen in `%APPDATA%\RoonNowPlayingOverlay`
(Tray-Menü → „Einstellungsordner öffnen“). Liegt eine `config.json` neben der EXE, wird stattdessen
dieser Ordner benutzt (portabler Betrieb).

| Schlüssel in `config.json` | Bedeutung | Standard |
|---|---|---|
| `mode` | `toast` (bei neuem Titel) oder `persistent` (dauerhaft) | `toast` |
| `corner` | `top-left`, `top-center`, `top-right`, `bottom-left`, `bottom-center`, `bottom-right`, `center` | `bottom-right` |
| `margin` | Abstand zum Bildschirmrand in px (zur schmalen Karte) | `24` |
| `monitor` | Gerätename, z. B. `\\.\DISPLAY2`; `null` = Hauptmonitor | `null` |
| `toast_seconds` | Einblenddauer nach einem Titelwechsel | `7` |
| `zone` | Zonenname; `null` = automatisch die spielende Zone | `null` |
| `show_progress` | Zeitzeile mit Fortschrittsbalken | `true` |
| `hide_when_paused` | Im Dauerhaft-Modus bei Pause ausblenden | `false` |
| `size_percent` | Größe zusätzlich zur Windows-Skalierung | `100` |
| `hotkey` | z. B. `Ctrl+Alt+N`, `Ctrl+Shift+F9` | `Ctrl+Alt+N` |
| `source` | `direct` (eigene Verbindung zu Roon) oder `service` (über den Web-App-Dienst) | `direct` |
| `service_address` | Nur falls der Dienst nicht von selbst gefunden wird: `rechner` oder `rechner:port` | – |

**Verbindung** (Tray-Menü → „Verbindung“): „Direkt mit Roon“ nutzt die eigene Roon-Erweiterung des
Panels. „Über den Web-App-Dienst“ verbindet sich stattdessen mit dem Dienst der Web-App; in Roon muss
dann nur dessen Erweiterung („Now Playing Web“) freigegeben sein. Das Panel findet den Dienst im
lokalen Netz von selbst (UDP-Broadcast auf Port 9410); beim Umstellen startet es neu.

## Aufbau

| Pfad | Inhalt |
|---|---|
| `src/app.rs` | Windows-Teil: Layered Windows, Animationen, Tray-Menü, Hotkey, Maus, Listen |
| `src/roon.rs` | Hintergrund-Thread (tokio), auch für Android: Core-Suche (SOOD), Kopplung, Zonen, Wiedergabeliste, Cover, Steuerung |
| `src/internal.rs` | Minimaler Client für Roons internes Protokoll: Bewertung lesen/setzen über Tags |
| `src/render.rs` | Zeichnet Karte und Listen (tiny-skia + ab_glyph), plattformunabhängig |
| `src/config.rs`, `src/model.rs`, `src/demo.rs` | Einstellungen, Datenmodell, Demo-Modus |
| `vendor/roon-api` | Kopie von `roon-api` 0.5.3, ergänzt um `get_queue` und `play_from_here` |
| `assets/` | Symbol, Manifest (DPI), Versionsinfo |
| `docs/` | Bilder für diese README |
| `examples/` | Render-Test (PNG), README-Bilder (`screenshots`), Tests des internen Protokolls gegen einen Fake-Core |
| `tools/fake-core/` | Kleine Fake-Cores in Python für diese Tests |
| `android/app` | Android-App (Kotlin, nur Android-Framework): Dienst, Widget, Listen |
| `android/rust` | JNI-Brücke: baut `libroonpanel.so` aus demselben Rust-Kern |
| `web/` | Web-App: Dienst (`src/`, axum, Windows-Dienst) und Seite (`static/`, eingebettet) |

## Bauen

### Auf GitHub (Release)

Der Workflow `.github/workflows/build.yml` baut die EXE auf GitHub:

- Jeder Push auf `main` und jeder Pull Request lässt die Tests laufen und baut EXE und APK. Sie lassen
  sich auf der Seite des Laufs unter *Artifacts* herunterladen.
- Eine Version veröffentlichen: `version` in `Cargo.toml` setzen (die Versionsinfo der EXE wird
  daraus übernommen) und pushen. Dann auf GitHub unter *Releases → Draft a new release* den Tag `v`
  + Version anlegen (z. B. `v1.0.0`) und *Publish release* klicken. Der Workflow hängt danach
  `RoonNowPlaying.exe`, das ZIP, `RoonPanel.apk` und `SHA256SUMS.txt` an das Release. Passen Tag und `Cargo.toml`
  nicht zusammen, bricht er ab.
- Alternativ ohne Browser, z. B. in der GitHub-App: *Actions → Build → Run workflow*, Branch `main`,
  **„Release veröffentlichen“** einschalten und starten. Der Workflow baut die EXE und erstellt das
  Release `v` + Version aus `Cargo.toml`, mit Versionshinweisen aus den Commits. Gibt es das Release
  schon, bricht er ab; dann zuerst die Version erhöhen. Ohne den Schalter wird nur gebaut.

### Android

```
rustup target add aarch64-linux-android
cargo install cargo-ndk
cd android/rust && cargo ndk -t arm64-v8a -P 31 -o ../app/src/main/jniLibs build --release
cd .. && gradle assembleRelease     # Gradle 8.14, JDK 17, Android SDK 36
```

Ohne die Signatur-Secrets wird die APK mit einem Debug-Schlüssel signiert.

### Unter Windows

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Symbol, Manifest und Versionsinfo werden nur beim GNU-Target eingebunden (`build.rs` ruft
`x86_64-w64-mingw32-windres` auf). Ohne sie läuft das Programm trotzdem, die DPI-Einstellung wird
zusätzlich zur Laufzeit gesetzt.

### Cross-Compile unter Linux (so wird die EXE gebaut)

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

Ohne Zugriff auf `static.rust-lang.org` geht es mit den Ubuntu-Paketen
`rustc-1.97 cargo-1.97 rust-1.97-src` und `-Z build-std`. Debian hat die Windows-Abhängigkeit aus der
paketierten `library/std/Cargo.toml` entfernt; sie muss wieder ergänzt werden:

```toml
[target.'cfg(windows)'.dependencies.windows-link]
path = "../windows_link"
```

```
RUSTC=/usr/bin/rustc-1.97 RUSTC_BOOTSTRAP=1 cargo-1.97 build --release \
  -Z build-std=std,panic_abort --target x86_64-pc-windows-gnu
```

Ergebnis: `target/x86_64-pc-windows-gnu/release/roon-nowplaying.exe`

### Tests (Linux)

```
cargo test --lib                                   # Kodierung, Broker-ID, Objektgraph, Tag-Namen
cargo run --release --example render_test          # rendert Beispielkarten nach /tmp/card*.png
python3 tools/fake-core/fakecore_rating.py lib &   # Fake-Core auf 127.0.0.1:9332
cargo run --release --example rating_test          # Bewertung dagegen lesen/setzen/entfernen
```

`fakecore_read.py` und `fakecore_write.py` gehören zu den Beispielen `internal_test` und
`internal_write_test`. Die Fake-Cores prüfen nur, ob das Panel seine Nachrichten richtig kodiert. Ob
ein echter Core sie annimmt, lässt sich nur am echten Core testen.

## Danksagung

- [roon-api-reverse-engineering](https://github.com/arthursoares/roon-api-reverse-engineering),
  Copyright (c) 2026 Arthur Soares, MIT-Lizenz: Reverse Engineering und Dokumentation von Roons
  internem Protokoll, Methodenkatalog, Struktur-Schemata.
- [roon-library-controls](https://github.com/Vulkandr/roon-library-controls),
  Copyright (c) 2026 Vulkandr, MIT-Lizenz: Handshake mit der Core-ID, Titelsuche über Zonen, Umgang
  mit Titeln in und außerhalb der Bibliothek.
- [roon-rs / roon-api](https://github.com/shin1ohno/roon-rs), Copyright (c) 2026 shin1ohno,
  MIT OR Apache-2.0: Rust-Client für Roons offizielle Erweiterungs-API (als Kopie in `vendor/roon-api`).

Die vollständigen Lizenztexte und eine Liste aller weiteren verwendeten Rust-Bibliotheken stehen in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Lizenz

[MIT](LICENSE) © 2026 GERnoVember. Fremder Code behält seine eigene Lizenz, siehe
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Roon ist eine Marke von Roon Labs LLC. Dieses Projekt steht in keiner Verbindung zu Roon Labs und wird
von Roon Labs weder unterstützt noch empfohlen.
