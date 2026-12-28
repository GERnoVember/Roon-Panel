# Roon Now Playing Overlay

[English](README.md) · **Deutsch**

Zeigt, was [Roon](https://roon.app) gerade spielt, steuert die Wiedergabe und **bewertet jeden Titel mit
Sternen**, auch mit halben. Es gibt zwei Programme, einzeln oder zusammen nutzbar:

| | Windows-Panel | Web-App |
|---|---|---|
| Datei | `RoonNowPlaying.exe` | `RoonPanelWeb.exe` |
| Läuft auf | dem eigenen PC mit Windows 11 | dem Windows-Rechner mit dem Roon Core, als Dienst |
| Zu sehen | als kleines Panel auf dem Desktop | im Browser, z. B. als Vollbild auf dem iPad |
| Anleitung | [Windows-Panel](#windows-panel) | [Web-App](#web-app) |

Beide zeigen Cover, Titel, Interpret, Album und Fortschritt und bieten Wiedergabesteuerung, Springen im
Titel, Lautstärke, Wiedergabeliste, Zonenwahl und die Sterne-Bewertung.

<p align="center">
  <img src="docs/panel.png" alt="Schmales Panel mit Cover, Titel, Fortschritt, Steuerung und Sterne-Bewertung" width="430">
  <img src="docs/panel-expanded.png" alt="Panel mit eingeblendeten Rand-Buttons und nach oben aufgeklappter Wiedergabeliste" width="430">
</p>
<p align="center"><sub>Links: im Ruhezustand. Rechts: Maus an den Rändern, Wiedergabeliste offen. Mit dem Renderer der App erzeugt; Titel und Cover sind ausgedacht.</sub></p>

> **Status:** Version 1.2.0, Dezember 2026. Das Panel läuft unter Windows 11 Pro mit Roon 2.75 und 2.76.
> Die Sterne-Bewertung nutzt Roons *inoffizielles* internes Protokoll (siehe [Sterne-Bewertung](#sterne-bewertung)).

## Download

Die aktuelle Version liegt auf der [Releases-Seite](https://github.com/GERnoVember/Roon-Panel/releases/latest):

| Datei | Inhalt |
|---|---|
| `RoonNowPlaying.exe` | Windows-Panel |
| `RoonNowPlaying-<Version>-windows-x64.zip` | Windows-Panel mit Lizenz, Hinweisen und dieser README |
| `RoonPanelWeb.exe` | Web-App (Dienst) |
| `SHA256SUMS.txt` | Prüfsummen |

## Windows-Panel

- Eine einzelne EXE (ca. 2,5 MB), ohne Installation und ohne Runtime
- Sitzt an einer wählbaren Bildschirmposition und bleibt entweder stehen oder erscheint nur bei einem neuen Titel
- Nimmt keinen Fokus, erscheint nicht in Taskleiste oder Alt+Tab
- Scharf bei jeder Windows-Skalierung (Per-Monitor-DPI)

### Erste Schritte

1. `RoonNowPlaying.exe` starten.
   - SmartScreen-Warnung (unsignierte EXE): „Weitere Informationen“ → „Trotzdem ausführen“.
   - Firewall-Abfrage: Zugriff für **private Netzwerke** erlauben, sonst wird der Core nicht gefunden.
2. In Roon unter **Einstellungen → Erweiterungen** bei „Now Playing Overlay“ auf **Aktivieren** klicken
   (einmalig, die Kopplung wird gespeichert).
3. Das Programm läuft im Infobereich der Taskleiste (ggf. hinter dem Pfeil ^):
   - **Rechtsklick:** Menü mit Modus, Position (6 Positionen + Mitte), Monitor, Zone, Einblenddauer,
     Größe, Abstand zum Rand, [Verbindung](#verbindung), Fortschrittsbalken, Autostart, Demo-Modus
     und „Info“ mit der Versionsnummer
   - **Linksklick** oder **Strg+Alt+N:** Panel sofort ein- oder ausblenden
   - **Maus über dem Symbol:** Panel wird angezeigt, solange die Maus dort bleibt

### Bedienung

| Bereich | Funktion |
|---|---|
| Klick auf die Karte | Holt Roon in den Vordergrund bzw. startet es (`%LOCALAPPDATA%\Roon\Application\Roon.exe`) |
| Titel, Interpret, Album | Lange Zeilen enden mit „…“; mit der Maus darüber läuft der Rest durch |
| Zeitzeile | Position und Titellänge; ein Klick auf den Fortschrittsbalken springt an diese Stelle im Titel |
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

### Einstellungen und Dateien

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

### Verbindung

Im Tray-Menü → „Verbindung“ steht, woher das Panel seine Infos bekommt. Beim Umstellen startet es neu.

- **„Direkt mit Roon“** (Standard): Das Panel verbindet sich selbst mit Roon, über seine Erweiterung
  „Now Playing Overlay“.
- **„Über den Web-App-Dienst“**: Das Panel geht über den Dienst der [Web-App](#web-app). In Roon braucht es
  dann nur die eine Freigabe „Now Playing Web“. Den Dienst findet das Panel im lokalen Netz von selbst
  (UDP-Broadcast auf Port 9410).

## Web-App

> **Status:** Neu in 1.2.0. Die Verbindung zu einem echten Core und das Aktualisieren über eine
> vorhandene Installation funktionieren; noch nicht jede Funktion ist am echten Core geprüft.

`RoonPanelWeb.exe` ist ein kleiner Dienst für den Windows-Rechner, auf dem der Roon Core läuft (auch
Windows Server). Er hält die Verbindung zu Roon und liefert eine Seite aus, die sich in jedem aktuellen
Browser im Heimnetz öffnen lässt. Auf dem iPad muss nichts installiert werden.

Die Funktionen sind die des Panels, ohne Anpinnen und Monitorwahl. Quer- und Hochformat werden
unterstützt. Tippen oder Ziehen auf dem Fortschrittsbalken springt im Titel, ein Tipp auf den
Lautstärkewert schaltet stumm.

### Einrichten

1. `RoonPanelWeb.exe` auf den Rechner mit dem Core kopieren und doppelklicken. Windows fragt nach
   Administratorrechten. Das Programm
   - kopiert sich nach `%ProgramFiles%\RoonPanelWeb`,
   - richtet den Dienst „Roon Panel Web“ ein (Konto LocalService, startet automatisch),
   - gibt seinen Port in der Firewall frei, nur für das lokale Subnetz.
2. In Roon unter **Einstellungen → Erweiterungen** bei **„Now Playing Web“** auf **Aktivieren** klicken.
3. Auf dem iPad in Safari `http://<Name des Rechners>:9410/` öffnen und **Teilen → „Zum
   Home-Bildschirm“** wählen. Die Seite startet dann im Vollbild wie eine App.

Den Core findet der Dienst selbst; eine Adresse wird nirgends eingetragen.

### Aktualisieren, entfernen, ausprobieren

- **Aktualisieren:** die neue EXE doppelklicken. Sie ersetzt die alte Version; Einstellungen und die
  Freigabe in Roon bleiben erhalten.
- **Entfernen:** `RoonPanelWeb.exe uninstall` in einer Eingabeaufforderung als Administrator.
- **Anderer Port:** `RoonPanelWeb.exe install --port 9500` in einer Eingabeaufforderung als Administrator.
- **Ohne Dienst ausprobieren:** `RoonPanelWeb.exe run`, oder mit Beispieldaten und ohne Roon:
  `RoonPanelWeb.exe run --demo`.

Einstellungen (`config.json`: `port`, `bind`), Kopplung und `log.txt` liegen in `%ProgramData%\RoonPanelWeb`.

### Grenzen

- **Die Seite hat keine Anmeldung.** Jeder im Heimnetz kann sie öffnen. Nicht ins Internet freigeben.
- Sie funktioniert nur, solange der Dienst läuft.
- Die Seite kann den Bildschirm des iPads nicht anlassen, weil Browser das nur über HTTPS erlauben. Für
  eine Daueranzeige auf dem iPad **Einstellungen → Anzeige & Helligkeit → Automatische Sperre** auf „Nie“ stellen.
- Kein Widget auf dem Home-Bildschirm und keine Steuerung auf dem Sperrbildschirm; das können Web-Apps
  auf dem iPad nicht.

## Sterne-Bewertung

Roon kennt keine Sterne pro Titel (nur Herz und Sperren), und die offizielle
Erweiterungs-API kann Tags weder lesen noch setzen. Panel und Web-App nutzen deshalb **Roons internes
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

## Aufbau

| Pfad | Inhalt |
|---|---|
| `src/app.rs` | Windows-Teil: Layered Windows, Animationen, Tray-Menü, Hotkey, Maus, Listen |
| `src/roon.rs` | Hintergrund-Thread (tokio), auch für die Web-App: Core-Suche (SOOD), Kopplung, Zonen, Wiedergabeliste, Cover, Steuerung |
| `src/internal.rs` | Minimaler Client für Roons internes Protokoll: Bewertung lesen/setzen über Tags |
| `src/relay.rs` | Verbindung zwischen Panel und Web-App-Dienst, Suche im lokalen Netz |
| `src/render.rs` | Zeichnet Karte und Listen (tiny-skia + ab_glyph), plattformunabhängig |
| `src/config.rs`, `src/model.rs`, `src/demo.rs` | Einstellungen, Datenmodell, Demo-Modus |
| `vendor/roon-api` | Kopie von `roon-api` 0.5.3, ergänzt um `get_queue` und `play_from_here` |
| `assets/` | Symbol, Manifest (DPI), Versionsinfo |
| `docs/` | Bilder für diese README |
| `examples/` | Render-Test (PNG), README-Bilder (`screenshots`), Tests des internen Protokolls gegen einen Fake-Core |
| `tools/fake-core/` | Kleine Fake-Cores in Python für diese Tests |
| `web/` | Web-App: Dienst (`src/`, axum, Windows-Dienst) und Seite (`static/`, eingebettet) |

## Bauen

### Auf GitHub (Release)

Der Workflow `.github/workflows/build.yml` lässt die Tests laufen und baut beide EXE-Dateien. Er läuft
nicht bei jedem Push, sondern nur in diesen Fällen:

- **Version im Browser veröffentlichen:** `version` in `Cargo.toml` setzen (die Versionsinfo der EXE wird
  daraus übernommen) und pushen. Dann unter *Releases → Draft a new release* den Tag `v` + Version anlegen
  (z. B. `v1.2.0`) und *Publish release* klicken. Der Workflow hängt die unter [Download](#download)
  genannten Dateien an. Passen Tag und `Cargo.toml` nicht zusammen, bricht er ab.
- **Ohne Browser veröffentlichen** (z. B. in der GitHub-App): *Actions → Build → Run workflow*, Branch
  `main`, **„Release veröffentlichen“** einschalten. Der Workflow erstellt das Release selbst, mit
  Versionshinweisen aus den Commits. Gibt es das Release schon, bricht er ab; dann zuerst die Version erhöhen.
- **Nur bauen:** genauso, aber ohne den Schalter. Die EXE-Dateien liegen danach auf der Seite des Laufs
  unter *Artifacts*.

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

### Web-App

Der Dienst ist ein eigenes Crate in `web/`; die Seite in `web/static/` wird in die EXE eingebettet.

```
cd web
cargo build --release --target x86_64-pc-windows-gnu
cargo run --release -- run --demo                  # mit Beispieldaten ausprobieren: http://localhost:9410/
```

Ergebnis: `web/target/x86_64-pc-windows-gnu/release/roonpanel-web.exe`, im Release heißt sie `RoonPanelWeb.exe`.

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
