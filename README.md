# Roon Now Playing Overlay

**English** · [Deutsch](README.de.md)

See what [Roon](https://roon.app) is playing, control it, and **rate every track with stars**, half stars
included. There are two programs; use either one or both:

| | Windows panel | Web app |
|---|---|---|
| File | `RoonNowPlaying.exe` | `RoonPanelWeb.exe` |
| Runs on | your Windows 11 PC | the Windows machine with the Roon Core, as a service |
| You see it | as a small panel on the desktop | in the browser, e.g. full screen on an iPad |
| Guide | [Windows panel](#windows-panel) | [Web app](#web-app) |

Both show cover art, title, artist, album and progress, and offer playback controls, jumping within the
track, volume, queue, zone selection and the star rating.

<p align="center">
  <img src="docs/panel.png" alt="Compact panel with cover, title, progress, controls and star rating" width="430">
  <img src="docs/panel-expanded.png" alt="Panel with edge buttons shown and the queue opened above it" width="430">
</p>
<p align="center"><sub>Left: at rest. Right: mouse at the edges, queue opened. Rendered with the app's own renderer; titles and covers are made up.</sub></p>

> **Status:** Version 1.2.0, December 2026. The panel is used on Windows 11 Pro with Roon 2.75 and 2.76.
> The star rating uses Roon's *unofficial* internal protocol (see [Star rating](#star-rating)).

## Download

The current version is on the [Releases page](https://github.com/GERnoVember/Roon-Panel/releases/latest):

| File | Content |
|---|---|
| `RoonNowPlaying.exe` | Windows panel |
| `RoonNowPlaying-<version>-windows-x64.zip` | Windows panel with license, notices and this README |
| `RoonPanelWeb.exe` | Web app (service) |
| `SHA256SUMS.txt` | Checksums |

## Windows panel

- One single EXE (about 2.5 MB), no installation, no runtime
- Sits at a screen position of your choice; either stays visible or appears only when a new track starts
- Takes no focus, does not show up in the taskbar or Alt+Tab
- Sharp at any Windows scaling (per-monitor DPI)

### Getting started

1. Start `RoonNowPlaying.exe`.
   - SmartScreen warning (unsigned EXE): "More info" → "Run anyway".
   - Firewall prompt: allow access on **private networks**, otherwise the Core will not be found.
2. In Roon, go to **Settings → Extensions** and click **Enable** for "Now Playing Overlay"
   (once; the pairing is saved).
3. The app lives in the notification area of the taskbar (possibly behind the ^ arrow):
   - **Right-click:** menu with mode, position (6 positions + centre), monitor, zone, display time,
     size, distance to the edge, [connection](#connection), progress bar, start with Windows, demo mode
     and "Info" with the version number
   - **Left-click** or **Ctrl+Alt+N:** show or hide the panel right away
   - **Hovering over the icon:** the panel is shown for as long as the mouse stays there

The menus (tray and panel) are in German.

### Controls

| Area | Function |
|---|---|
| Click on the card | Brings Roon to the front, or starts it (`%LOCALAPPDATA%\Roon\Application\Roon.exe`) |
| Title, artist, album | Long lines end with "…"; hovering over a line scrolls the rest |
| Time row | Position and track length; a click on the progress bar jumps to that point in the track |
| ⏮ ⏯ ⏭ | Previous, play/pause, next (dimmed when Roon does not allow it) |
| Volume | Drag or click the slider, the speaker icon mutes, the mouse wheel over the panel changes the volume. Devices without a fixed value show −/+. Grouped zones are adjusted proportionally. |
| Stars below the cover | Track rating, see [Star rating](#star-rating) |
| Left edge | **Pin** (top): upright = always visible, tilted = hide automatically. **Monitor** (bottom): choose the screen |
| Right edge | **Queue** (top): the last 20 played tracks that are still in the zone's queue, with their stars (rate them afterwards), then the upcoming tracks – albums further down are unfolded track by track; a click jumps straight to a track. **Output** (bottom): choose the zone whose information the panel shows |

The buttons on the left and right only appear when the mouse reaches that edge: the card then grows
on that side (near the screen edge it moves inwards a little). A hairline at the card edge marks the
spot. Queue, zone and monitor lists unfold from behind the panel in the same style; clicking the button
again or anywhere else closes them. While the mouse is over the panel, it stays visible.

### Settings and files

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

### Connection

The tray menu → "Verbindung" sets where the panel gets its information. Switching restarts the panel.

- **"Direkt mit Roon"** (default): the panel connects to Roon itself, with its extension "Now Playing Overlay".
- **"Über den Web-App-Dienst"**: the panel goes through the [web app](#web-app) service. Roon then only
  needs the one extension "Now Playing Web". The panel finds the service in the local network by itself
  (UDP broadcast on port 9410).

## Web app

> **Status:** New in 1.2.0. Connecting to a real Core and updating over an existing installation work;
> not every function has been checked against a real Core yet.

`RoonPanelWeb.exe` is a small service for the Windows machine that runs the Roon Core (Windows Server
works too). It keeps the connection to Roon and serves a page that opens in any current browser on the
home network. Nothing has to be installed on the iPad.

The features are those of the panel, without pin and monitor selection. It works in landscape and
portrait. Tap or drag on the progress bar to jump within the track; tap the volume value to mute.

### Setting it up

1. Copy `RoonPanelWeb.exe` to the Core machine and double-click it. Windows asks for administrator
   rights. The program then
   - copies itself to `%ProgramFiles%\RoonPanelWeb`,
   - sets up the service "Roon Panel Web" (LocalService account, starts automatically),
   - opens its port in the firewall, for the local subnet only.
2. In Roon, go to **Settings → Extensions** and click **Enable** next to **"Now Playing Web"**.
3. On the iPad, open `http://<computer name>:9410/` in Safari and choose **Share → "Add to Home Screen"**.
   The page then starts full screen like an app.

The service finds the Core by itself; no address is entered anywhere.

### Updating, removing, trying out

- **Update:** double-click the new EXE. It replaces the old version; settings and the Roon authorization
  are kept.
- **Remove:** `RoonPanelWeb.exe uninstall` in an administrator command prompt.
- **Different port:** `RoonPanelWeb.exe install --port 9500` in an administrator command prompt.
- **Try it without the service:** `RoonPanelWeb.exe run`, or with demo data and without Roon:
  `RoonPanelWeb.exe run --demo`.

Settings (`config.json`: `port`, `bind`), pairing and `log.txt` live in `%ProgramData%\RoonPanelWeb`.

### Limits

- **The page has no login.** Anyone on the home network can open it. Do not expose it to the internet.
- It only works while the service is running.
- The page cannot keep the iPad's screen on, because browsers only allow that over HTTPS. For a permanent
  display, set **Settings → Display & Brightness → Auto-Lock** to "Never" on the iPad.
- No Home Screen widget and no lock-screen controls; web apps cannot do that on the iPad.

## Star rating

Roon has no per-track star ratings (only heart and ban), and its official extension
API cannot read or write tags. Panel and web app therefore use **Roon's internal protocol**, the one the Roon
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

## Project layout

| Path | Content |
|---|---|
| `src/app.rs` | Windows part: layered windows, animations, tray menu, hotkey, mouse, lists |
| `src/roon.rs` | Background thread (tokio), shared with the web app: Core discovery (SOOD), pairing, zones, queue, cover art, controls |
| `src/internal.rs` | Minimal client for Roon's internal protocol: rating read/write via tags |
| `src/relay.rs` | Connection between the panel and the web app service, discovery in the local network |
| `src/render.rs` | Draws card and lists (tiny-skia + ab_glyph), platform independent |
| `src/config.rs`, `src/model.rs`, `src/demo.rs` | Settings, data model, demo mode |
| `vendor/roon-api` | Copy of `roon-api` 0.5.3 with `get_queue` and `play_from_here` added |
| `assets/` | Icon, manifest (DPI), version info |
| `docs/` | Images for this README |
| `examples/` | Render test (PNG), README images (`screenshots`), tests of the internal protocol against a fake Core |
| `tools/fake-core/` | Small Python fake Cores for those tests |
| `web/` | Web app: service (`src/`, axum, Windows service) and page (`static/`, embedded) |

Code comments are in German.

## Building

### On GitHub (release)

The workflow `.github/workflows/build.yml` runs the tests and builds both EXEs. It does not run on every
push, only in these cases:

- **Publishing a version in the browser:** set `version` in `Cargo.toml` (the EXE's version info is taken
  from there) and push. Then go to *Releases → Draft a new release*, create the tag `v` + that version
  (e.g. `v1.2.0`) and click *Publish release*. The workflow attaches the files listed under
  [Download](#download). If tag and `Cargo.toml` do not match, it stops.
- **Publishing without a browser** (e.g. in the GitHub mobile app): *Actions → Build → Run workflow*,
  branch `main`, switch on **"Release veröffentlichen"**. The workflow creates the release itself, with
  notes generated from the commits. If that release already exists, it stops; raise the version first.
- **Building only:** the same, with the switch off. The EXEs are then on the run's page under *Artifacts*.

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

### Web app

The service is a separate crate in `web/`; the page in `web/static/` is embedded into the EXE.

```
cd web
cargo build --release --target x86_64-pc-windows-gnu
cargo run --release -- run --demo                  # try it with demo data: http://localhost:9410/
```

Result: `web/target/x86_64-pc-windows-gnu/release/roonpanel-web.exe`, called `RoonPanelWeb.exe` in the release.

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
