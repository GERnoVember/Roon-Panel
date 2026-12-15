# Roon Now Playing Overlay

Kleines „Wird gespielt“-Panel für [Roon](https://roon.app) unter Windows 11.
Es zeigt Cover, Titel, Interpret, Album und Fortschritt in einer dezenten Karte an einer wählbaren
Bildschirmposition. Es blendet sich entweder nur bei einem neuen Titel ein oder bleibt dauerhaft stehen.

- Eine einzelne EXE (ca. 2 MB), ohne Installation und ohne Runtime
- Klick aufs Panel holt Roon in den Vordergrund (oder startet es)
- Button **Wiedergabeliste**: zeigt die nächsten Titel, ein Klick spielt ab diesem Titel
- Button **Wiedergabegerät**: wählt, von welcher Zone das Panel die Infos zeigt
- Position im Titel und Titellänge am Fortschrittsbalken
- Zurück, Play/Pause, Vor und Lautstärke (Regler, Stummschalten, Mausrad)
- Erscheint auch, solange die Maus über dem Tray-Symbol schwebt
- Nimmt keinen Fokus, erscheint nicht in Taskleiste oder Alt+Tab; Menüs folgen dem dunklen Windows-Design
- Scharf bei jeder Windows-Skalierung (Per-Monitor-DPI)
- Bedienung über das Tray-Symbol, Einstellungen werden gespeichert

> **Status:** Noch nicht auf einem echten Windows-Rechner mit Roon getestet.

## Benutzung

1. `RoonNowPlaying.exe` starten.
   - SmartScreen-Warnung (unsignierte EXE): „Weitere Informationen“, dann „Trotzdem ausführen“.
   - Firewall-Abfrage: Zugriff für **private Netzwerke** erlauben, sonst wird der Core nicht gefunden.
2. In Roon unter **Einstellungen → Erweiterungen** bei „Now Playing Overlay“ auf **Aktivieren** klicken
   (einmalig, die Freigabe wird gespeichert).
3. Das Programm läuft im Infobereich der Taskleiste (ggf. über den Pfeil ^):
   - **Rechtsklick:** Menü mit Modus, Position (6 Positionen + Mitte), Monitor, Zone, Einblenddauer,
     Größe, Abstand zum Rand, Fortschrittsbalken, Autostart, Demo-Modus
   - **Linksklick** oder **Strg+Alt+N:** Overlay sofort ein- oder ausblenden
   - **Maus über dem Symbol:** Panel wird angezeigt, solange die Maus dort bleibt
4. Auf dem Panel:
   - **Klick auf die Karte:** Roon in den Vordergrund holen bzw. starten
     (gesucht wird `Roon.exe` unter `%LOCALAPPDATA%\Roon\Application`)
   - **Listen-Button (oben rechts):** Wiedergabeliste klappt hinter dem Panel heraus (nach oben bzw. nach unten,
     wenn das Panel oben sitzt); Klick auf einen Titel spielt ab dort, Mausrad scrollt
   - **Lautsprecher-Button (unten rechts, auf Höhe der Bedienzeile):** Wiedergabegerät (Zone) wählen, dessen Infos das Panel zeigt
   - Erneuter Klick auf den Button oder ein Klick daneben klappt die Liste wieder zu
   - **⏮ ⏯ ⏭:** Zurück, Play/Pause, Vor (nicht verfügbare Aktionen sind abgeblendet)
   - **Lautstärke:** Regler ziehen oder klicken, Lautsprechersymbol schaltet stumm,
     Mausrad über dem Panel ändert die Lautstärke. Geräte ohne festen Wert zeigen −/+.
     Bei gruppierten Zonen werden alle Ausgänge anteilig mitgeregelt.
   - Die Buttons links und rechts erscheinen erst, wenn die Maus an den jeweiligen Rand kommt:
     die Karte wächst dann auf dieser Seite (am Bildschirmrand rückt sie dafür etwas nach innen).
     Eine hauchdünne senkrechte Linie an der Kante zeigt die Stelle.
   - **Pinnnadel (oben links):** senkrecht = dauerhaft anzeigen, schräg = automatisch ausblenden
   - **Monitor-Button (unten links, auf Höhe der Sterne):** Monitor wählen, auf dem das Panel erscheint
   - **Sterne unter dem Cover:** Bewertung 1–5. Klick auf einen Stern setzt die Stufe, Klick auf
     die aktuelle Stufe entfernt sie. Gespeichert als Roon-Tags „Rating: 1“ … „Rating: 5“ über das
     *inoffizielle* interne Protokoll der Roon-App (TCP 9332); fehlende Tags legt das Panel an.
     Titel außerhalb der Bibliothek zeigen „nicht in Bibliothek“ – das Panel fügt **niemals**
     etwas zur Bibliothek hinzu.
   - **Lange Zeilen** enden mit „…“; mit der Maus darüber läuft der Rest durch.
   - Solange die Maus über dem Panel ist, bleibt es sichtbar

Einstellungen, Roon-Kopplung und `log.txt` liegen in `%APPDATA%\RoonNowPlayingOverlay`.
Liegt eine `config.json` neben der EXE, wird stattdessen dieser Ordner benutzt (portabler Betrieb).

### config.json

| Schlüssel | Bedeutung | Standard |
|---|---|---|
| `mode` | `toast` (bei neuem Titel) oder `persistent` (dauerhaft) | `toast` |
| `corner` | `top-left`, `top-center`, `top-right`, `bottom-left`, `bottom-center`, `bottom-right`, `center` | `bottom-right` |
| `margin` | Abstand zum Rand in px | `24` |
| `monitor` | Gerätename, z. B. `\\.\DISPLAY2`; `null` = Hauptmonitor | `null` |
| `toast_seconds` | Einblenddauer | `7` |
| `zone` | Zonenname; `null` = automatisch die spielende Zone | `null` |
| `show_progress` | Fortschrittsbalken | `true` |
| `hide_when_paused` | im Dauerhaft-Modus bei Pause ausblenden | `false` |
| `size_percent` | Größe zusätzlich zur Windows-Skalierung | `100` |
| `hotkey` | z. B. `Ctrl+Alt+N`, `Ctrl+Shift+F9` | `Ctrl+Alt+N` |

## Aufbau

| Datei | Inhalt |
|---|---|
| `src/app.rs` | Windows-Teil: Layered Window, Animation, Tray-Menü, Hotkey, Autostart |
| `src/roon.rs` | Hintergrund-Thread (tokio): Core-Suche (SOOD), Kopplung, Zonen-Abo, Cover |
| `src/render.rs` | Zeichnet die Karte (tiny-skia + ab_glyph), plattformunabhängig |
| `src/config.rs`, `src/model.rs`, `src/demo.rs` | Einstellungen, Datenmodell, Demo-Modus |
| `assets/` | Symbol, Manifest (DPI), Versionsinfo |
| `examples/render_test.rs` | Rendert Beispielkarten als PNG (zum Testen unter Linux) |

Die Roon-Anbindung nutzt die Crates [`roon-api`](https://crates.io/crates/roon-api) und `roon-sood`.
`src/internal.rs` ist ein minimaler Client für Roons internes Protokoll, portiert aus
[arthursoares/roon-api-reverse-engineering](https://github.com/arthursoares/roon-api-reverse-engineering) und
[Vulkandr/roon-library-controls](https://github.com/Vulkandr/roon-library-controls) (beide MIT). Inoffiziell:
kann mit jedem Roon-Update brechen.

`vendor/roon-api` ist eine lokale Kopie von roon-api 0.5.3 (MIT/Apache-2.0), ergänzt um
`Transport::get_queue` und `Transport::play_from_here`; eingebunden über `[patch.crates-io]`.

## Bauen

### Unter Windows

```
rustup target add x86_64-pc-windows-gnu   # oder MSVC-Standardtoolchain
cargo build --release
```

Symbol, Manifest und Versionsinfo werden nur beim GNU-Target eingebunden (`build.rs` ruft
`x86_64-w64-mingw32-windres` auf). Ohne sie läuft das Programm trotzdem; die DPI-Einstellung wird
zusätzlich zur Laufzeit gesetzt.

### Cross-Compile unter Linux (so wurde die EXE gebaut)

Mit rustup:

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

Ohne Zugriff auf `static.rust-lang.org` ging es mit den Ubuntu-Paketen `rustc-1.97 cargo-1.97 rust-1.97-src`
und `-Z build-std`. Dazu muss in der Paketquelle `library/std/Cargo.toml` die Windows-Abhängigkeit, die Debian
entfernt hat, wieder ergänzt werden:

```toml
[target.'cfg(windows)'.dependencies.windows-link]
path = "../windows_link"
```

```
RUSTC=/usr/bin/rustc-1.97 RUSTC_BOOTSTRAP=1 cargo-1.97 build --release \
  -Z build-std=std,panic_abort --target x86_64-pc-windows-gnu
```

Ergebnis: `target/x86_64-pc-windows-gnu/release/roon-nowplaying.exe`
