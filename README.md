# Roon Now Playing Overlay

**English** · [Deutsch](README.de.md)

A small "now playing" panel for [Roon](https://roon.app) on Windows 11, plus a home screen widget
for Android ([below](#android-widget)) and a web app for the iPad ([below](#web-app-ipad-android-browser)): cover art, title, artist,
album, progress, playback controls, volume, queue, zone selection and a **star rating per track** (half stars included).
It sits at a screen position of your choice and either stays visible or appears only when a new track
starts.

- One single EXE (about 2 MB), no installation, no runtime
- Takes no focus, does not show up in the taskbar or Alt+Tab
- Sharp at any Windows scaling (per-monitor DPI)
- Controlled from the panel itself and from the tray icon; settings are saved

<p align="center">
  <img src="docs/panel.png" alt="Compact panel with cover, title, progress, controls and star rating" width="430">
  <img src="docs/panel-expanded.png" alt="Panel with edge buttons shown and the queue opened above it" width="430">
</p>
<p align="center"><sub>Left: at rest. Right: mouse at the edges, queue opened. Rendered with the app's own renderer; titles and covers are made up.</sub></p>

> **Status:** Tested on Windows 11 Pro with Roon 2.75 (build 1727, production), December 2026.
> The star rating uses Roon's *unofficial* internal protocol (see [Star rating](#star-rating)).

## Download

Everything is attached to each release on the
[Releases page](https://github.com/GERnoVember/Roon-Panel/releases): `RoonNowPlaying.exe` on its own,
a ZIP with the EXE, license and notices, and `RoonPanel.apk` for Android, `RoonPanelWeb.exe` for the web app. `SHA256SUMS.txt` holds the
checksums.

## Getting started

1. Start `RoonNowPlaying.exe`.
   - SmartScreen warning (unsigned EXE): "More info" → "Run anyway".
   - Firewall prompt: allow access on **private networks**, otherwise the Core will not be found.
2. In Roon, go to **Settings → Extensions** and click **Enable** for "Now Playing Overlay"
   (once; the pairing is saved).
3. The app lives in the notification area of the taskbar (possibly behind the ^ arrow):
   - **Right-click:** menu with mode, position (6 positions + centre), monitor, zone, display time,
     size, distance to the edge, progress bar, start with Windows, demo mode
   - **Left-click** or **Ctrl+Alt+N:** show or hide the panel right away
   - **Hovering over the icon:** the panel is shown for as long as the mouse stays there

The menus (tray and panel) are in German.

## The panel

| Area | Function |
|---|---|
| Click on the card | Brings Roon to the front, or starts it (`%LOCALAPPDATA%\Roon\Application\Roon.exe`) |
| Title, artist, album | Long lines end with "…"; hovering over a line scrolls the rest |
| Time row | Position and track length next to the progress bar |
| ⏮ ⏯ ⏭ | Previous, play/pause, next (dimmed when Roon does not allow it) |
| Volume | Drag or click the slider, the speaker icon mutes, the mouse wheel over the panel changes the volume. Devices without a fixed value show −/+. Grouped zones are adjusted proportionally. |
| Stars below the cover | Track rating, see [Star rating](#star-rating) |
| Left edge | **Pin** (top): upright = always visible, tilted = hide automatically. **Monitor** (bottom): choose the screen |
| Right edge | **Queue** (top): the last 20 played tracks that are still in the zone's queue, with their stars (rate them afterwards), then the upcoming tracks – albums further down are unfolded track by track; a click jumps straight to a track. **Output** (bottom): choose the zone whose information the panel shows |

The buttons on the left and right only appear when the mouse reaches that edge: the card then grows
on that side (near the screen edge it moves inwards a little). A hairline at the card edge marks the
spot. Queue, zone and monitor lists unfold from behind the panel in the same style; clicking the button
again or anywhere else closes them. While the mouse is over the panel, it stays visible.

## Star rating

Roon has no per-track star ratings (only heart and ban), and its official extension
API cannot read or write tags. The panel therefore uses **Roon's internal protocol**, the one the Roon
desktop app itself uses (TCP port 9332 on the Core):

- Ratings are stored as Roon tags **"Rating: 0.5"**, **"Rating: 1"**, **"Rating: 1.5"** … **"Rating: 5"**.
  In Roon you can browse and focus on these tags.
- A click on the left half of a star sets a half star, on the right half a full one. Any other
  "Rating:" tag is removed from the track; a click on the current rating removes it. Missing tags
  are created the first time they are needed.
- The queue list also shows the **last 20 played tracks** that are still in the zone's queue (newest
  first; tracks played for less than 5 seconds and duplicates are left out) with their stars, so
  tracks can be rated afterwards. All tracks of the playing entry and of the next entries (albums
  unfolded track by track, like "Show movements" in Roon) have stars too. Before changing such a
  track, the panel checks its title and length against the library.
- A click on a track in the list jumps straight to it in the queue. Before that, the panel checks
  that the same track is still at that position; if the jump fails, a short notice appears and
  playback is not changed.
- **The panel never adds anything to your library.** Tracks that are not in the library show the
  streaming service (e.g. TIDAL or Qobuz) instead of stars, or "nicht in Bibliothek" (not in library)
  if Roon does not report one, and nothing is changed.
- Before changing anything, the panel checks that the track playing in the Core is the one it shows
  (title, and length if known). Otherwise it does nothing.
- Each action opens a short connection to the Core and closes it again right away. Every step is
  written to the log.

**Please note:** this protocol is not a public API. Roon may change it with any update, and Roon Labs
has pointed out that misuse can waste memory or CPU on the Core. If the stars disappear after a Roon
update, the protocol has probably changed; the rest of the panel keeps working because it uses the
official extension API. The protocol work is based on
[roon-api-reverse-engineering](https://github.com/arthursoares/roon-api-reverse-engineering) by
Arthur Soares and [roon-library-controls](https://github.com/Vulkandr/roon-library-controls) by
Vulkandr (both MIT), see [Credits](#credits).

## Android widget

> **Status:** new, builds on GitHub; not yet tested on a phone.

`RoonPanel.apk` (Android 12 or newer, 64-bit ARM) adds a 4×2 home screen widget with the same
functions as the Windows panel except the Windows-specific ones (pin, monitor): cover, title, artist,
album, progress, previous/play/pause/next, volume −/+ (tap the value to mute), queue with the last 20
played tracks (rate them afterwards; tap an upcoming track to play from there), zone selection and
the **star rating** with half stars (left half of a star) – with the same rule: tracks outside the
library are never changed or added.

1. Install the APK (allow "install unknown apps" for your browser or file manager once).
2. Open "Roon Panel", allow notifications and switch off battery optimisation (recommended).
3. In Roon, go to **Settings → Extensions** and enable **"Now Playing Widget (Android)"**.
4. Add the widget to the home screen (long-press → Widgets, or the button in the app).

The app keeps a connection to the Core in the background, shown as a media notification. It also puts
the controls on the lock screen, and the phone's volume keys change the Roon volume while Roon is
playing. It only works in the home network (the Core is found via multicast), or via a VPN.
Problems: "Log teilen" in the app shares the log.

## Web app (iPad, Android, browser)

> **Status:** new; tested with demo data, not yet against a real Core.

`RoonPanelWeb.exe` is a small service for the Windows machine (Windows Server works too) that runs the
Roon Core. It keeps the connection to Roon and serves a web app that runs in any browser on the home
network. On an iPad, **Share → “Add to Home Screen”** (Android: **“Add to Home screen”**) turns it into
a full-screen app. Same features as the panel except the Windows-specific ones: cover, title, progress,
transport, volume (tap the value to mute), half-star ratings (the streaming service for tracks outside the library), queue
like the panel 1.2.0 (played tracks of the zone, direct jump, albums unfolded) and zone selection. Landscape and portrait; optionally keeps the screen on.

1. Put `RoonPanelWeb.exe` on the Core machine and double-click it (Windows asks for administrator
   rights). Alternatively run `RoonPanelWeb.exe install` in an administrator command prompt
   (optionally `--port 9410`). This copies the program to
   `%ProgramFiles%\RoonPanelWeb`, sets up the service “Roon Panel Web” (LocalService account, automatic
   start) and opens the port in the firewall for the local subnet only.
2. In Roon, go to **Settings → Extensions** and click **Enable** next to **“Now Playing Web”**.
3. On the iPad, open `http://<computer name>:9410/` and add it to the Home Screen.

The service finds the Core by itself through Roon's discovery; no address is entered anywhere.
Settings (`config.json`: `port`, `bind`), pairing and `log.txt` live in `%ProgramData%\RoonPanelWeb`.
To update, just double-click the new EXE. It replaces the old version; settings and the Roon
authorization are kept. To remove: `RoonPanelWeb.exe uninstall`. To try it
without the service: `RoonPanelWeb.exe run`; without Roon, with demo data: `RoonPanelWeb.exe run --demo`.

The Windows panel can use the service as its source (setting `source`, see below). Roon then needs only the
one authorization “Now Playing Web”; the panel finds the service by itself via UDP discovery (port 9410).

Limits of the web app: no Home Screen widget, no lock-screen controls, and it needs the service running.
The page has no login; anyone on the home network can open it. Do not expose it to the internet.

## Settings and files

Settings, Roon pairing and `log.txt` are stored in `%APPDATA%\RoonNowPlayingOverlay`
(tray menu → "Einstellungsordner öffnen"). If a `config.json` sits next to the EXE, that folder is used
instead (portable mode).

| Key in `config.json` | Meaning | Default |
|---|---|---|
| `mode` | `toast` (show on new track) or `persistent` (always) | `toast` |
| `corner` | `top-left`, `top-center`, `top-right`, `bottom-left`, `bottom-center`, `bottom-right`, `center` | `bottom-right` |
| `margin` | Distance from the screen edge in px (to the compact card) | `24` |
| `monitor` | Device name, e.g. `\\.\DISPLAY2`; `null` = primary monitor | `null` |
| `toast_seconds` | How long the panel stays after a track change | `7` |
| `zone` | Zone name; `null` = automatically the zone that is playing | `null` |
| `show_progress` | Time row with progress bar | `true` |
| `hide_when_paused` | In persistent mode: hide while paused | `false` |
| `size_percent` | Size on top of Windows scaling | `100` |
| `hotkey` | e.g. `Ctrl+Alt+N`, `Ctrl+Shift+F9` | `Ctrl+Alt+N` |
| `source` | `direct` (own connection to Roon) or `service` (via the web app service) | `direct` |
| `service_address` | Only if the service is not found automatically: `computer` or `computer:port` | – |

**Connection** (tray menu → "Verbindung"): "Direkt mit Roon" uses the panel's own Roon extension.
"Über den Web-App-Dienst" connects to the web app service instead, so Roon only needs the service's
extension ("Now Playing Web") enabled. The panel finds the service in the local network by itself
(UDP broadcast on port 9410); switching restarts the panel.

## Project layout

| Path | Content |
|---|---|
| `src/app.rs` | Windows part: layered windows, animations, tray menu, hotkey, mouse, lists |
| `src/roon.rs` | Background thread (tokio), shared with Android: Core discovery (SOOD), pairing, zones, queue, cover art, controls |
| `src/internal.rs` | Minimal client for Roon's internal protocol: rating read/write via tags |
| `src/render.rs` | Draws card and lists (tiny-skia + ab_glyph), platform independent |
| `src/config.rs`, `src/model.rs`, `src/demo.rs` | Settings, data model, demo mode |
| `vendor/roon-api` | Copy of `roon-api` 0.5.3 with `get_queue` and `play_from_here` added |
| `assets/` | Icon, manifest (DPI), version info |
| `docs/` | Images for this README |
| `examples/` | Render test (PNG), README images (`screenshots`), tests of the internal protocol against a fake Core |
| `tools/fake-core/` | Small Python fake Cores for those tests |
| `android/app` | Android app (Kotlin, Android framework only): service, widget, lists |
| `android/rust` | JNI bridge: builds `libroonpanel.so` from the same Rust core |
| `web/` | Web app: service (`src/`, axum, Windows service) and page (`static/`, embedded) |

Code comments are in German.

## Building

### On GitHub (release)

The workflow `.github/workflows/build.yml` builds the EXE on GitHub:

- Every push to `main` and every pull request runs the tests and builds the EXE and the APK. They can be
  downloaded from the run's page under *Artifacts*.
- To publish a version: set `version` in `Cargo.toml` (the EXE's version info is taken from there),
  push, then on GitHub go to *Releases → Draft a new release*, create the tag `v` + that version
  (e.g. `v1.0.0`) and click *Publish release*. The workflow then attaches `RoonNowPlaying.exe`,
  the ZIP, `RoonPanel.apk` and `SHA256SUMS.txt` to the release. If tag and `Cargo.toml` do not match, it stops.
- Alternatively, without a browser (e.g. in the GitHub mobile app): *Actions → Build → Run workflow*,
  branch `main`, switch on **"Release veröffentlichen"** and run it. The workflow builds the EXE and
  creates the release `v` + version from `Cargo.toml` with release notes generated from the commits.
  If that release already exists, it stops; raise the version first. With the switch off, it only
  builds.

### Android

```
rustup target add aarch64-linux-android
cargo install cargo-ndk
cd android/rust && cargo ndk -t arm64-v8a -P 31 -o ../app/src/main/jniLibs build --release
cd .. && gradle assembleRelease     # Gradle 8.14, JDK 17, Android SDK 36
```

Without the signing secrets the APK is signed with a debug key.

### On Windows

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

Icon, manifest and version info are only linked for the GNU target (`build.rs` calls
`x86_64-w64-mingw32-windres`). Without them the program still works; DPI awareness is also set at
runtime.

### Cross-compiling on Linux (how the EXE is built)

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

Without access to `static.rust-lang.org`, the Ubuntu packages `rustc-1.97 cargo-1.97 rust-1.97-src`
together with `-Z build-std` work. Debian removed the Windows dependency from the packaged
`library/std/Cargo.toml`; add it back:

```toml
[target.'cfg(windows)'.dependencies.windows-link]
path = "../windows_link"
```

```
RUSTC=/usr/bin/rustc-1.97 RUSTC_BOOTSTRAP=1 cargo-1.97 build --release \
  -Z build-std=std,panic_abort --target x86_64-pc-windows-gnu
```

Result: `target/x86_64-pc-windows-gnu/release/roon-nowplaying.exe`

### Tests (Linux)

```
cargo test --lib                                   # encoding, broker id, object graph, tag names
cargo run --release --example render_test          # renders sample cards to /tmp/card*.png
python3 tools/fake-core/fakecore_rating.py lib &   # fake Core on 127.0.0.1:9332
cargo run --release --example rating_test          # read/set/remove a rating against it
```

`fakecore_read.py` and `fakecore_write.py` belong to the examples `internal_test` and
`internal_write_test`. The fake Cores only check that the panel's messages are encoded correctly;
whether a real Core accepts them can only be tested against a real Core.

## Credits

- [roon-api-reverse-engineering](https://github.com/arthursoares/roon-api-reverse-engineering),
  Copyright (c) 2026 Arthur Soares, MIT License – reverse engineering and documentation of Roon's
  internal protocol, method catalogue, struct schemas.
- [roon-library-controls](https://github.com/Vulkandr/roon-library-controls),
  Copyright (c) 2026 Vulkandr, MIT License – Core-id handshake, track lookup via zones, handling of
  library and non-library tracks.
- [roon-rs / roon-api](https://github.com/shin1ohno/roon-rs), Copyright (c) 2026 shin1ohno,
  MIT OR Apache-2.0 – Rust client for Roon's official extension API (vendored in `vendor/roon-api`).

The full license texts and a list of all other Rust crates used are in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE) © 2026 GERnoVember. Third-party code keeps its own license, see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Roon is a trademark of Roon Labs LLC. This project is not affiliated with or endorsed by Roon Labs.
