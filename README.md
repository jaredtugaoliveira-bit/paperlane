# Paperlane — a calm PDF reader for desktop and Android

Paperlane is a local-first PDF reader built in Rust with `eframe` / `egui` and the pure-Rust
`hayro` PDF rasteriser. It is the build of the "pdf viewer for android" request: the same
viewer runs as a desktop program and as an Android app with a phone-shaped layout.

**Source and releases:** <https://github.com/jaredtugaoliveira-bit/paperlane> ·
**Download the latest version:** <https://github.com/jaredtugaoliveira-bit/paperlane/releases/latest>

Paperlane is currently **v0.3.1**. Opening and reading a PDF works without a browser, account,
upload or internet connection. Paperlane only contacts GitHub when it checks for, downloads or
announces an update. v0.2.1 fixed the phone layout so its top and bottom bars stay clear of the
status bar, camera punch-hole and gesture bar; v0.2.2 fixed the phone's update check when the
phone's own name lookup fails; v0.2.3 gives the phone's update check a deadline so a network
that hangs ends with a message instead of an endless spinner; v0.2.4 adds a "Test connection in
browser" button so the phone can check whether it can reach GitHub at all; v0.2.5 makes the
phone's own update check travel through Java's `HttpURLConnection` — the same networking stack
the browser uses; and v0.2.6 declares the internet permission the phone's per-app network rules
need before they let Paperlane open any connection at all (see "Update checks on the phone"
below).

## What it does

- Opens PDFs from a native file picker or by dropping a file anywhere on the window (desktop);
  on Android it uses the system PDF document picker and also appears in "Open with" for PDFs.
- Renders real PDF pages (text, embedded fonts, vector shapes, images, built-in standard fonts)
  on the CPU with `hayro`.
- Continuous scrolling with a page-thumbnail sidebar, or single-page reading with edge arrows.
- Fit-page, fit-width, stepped zoom (25%–300%), Ctrl+scroll zoom, pinch zoom on touch screens,
  and clockwise page rotation.
- Typed page numbers, first/previous/next/last controls and keyboard shortcuts.
- **Text search**: a find bar (`Ctrl+F` or the magnifying-glass button) searches the real text
  of every page as you type, with a match counter ("3 of 12"), a match-case toggle ("Aa"),
  previous/next buttons, `Enter` / `Shift+Enter` stepping, and `Esc` to close. Matches are
  highlighted on the page (the selected one in terracotta, the rest in amber) and the view
  scrolls straight to the match, even on rotated pages. A Results tab in the sidebar lists every
  match with its page number and a snippet of surrounding text; click any result to jump to it.
- **Bookmarks**: the ribbon button (`Ctrl+D`) or the Bookmarks tab saves the page being read.
  The Bookmarks tab lists saved pages in order, lets you add or remove the current page with one
  tap, rename a bookmark inline (pencil icon, `Enter` to save, `Esc` to cancel) and jump to one
  with a click. Bookmarks are saved per document and survive restarts; bookmarked pages also
  get a small ribbon badge on their thumbnails in the Pages tab.
- Printing on Windows: an in-app dialog for page range ("All pages", "Current page" or a custom
  "From/To" range) and copies, then the native Windows printer chooser and GDI spooling of the
  rendered pages. No extra PDF software is needed.
- Password-protected PDFs open through an in-app unlock dialog; damaged or non-PDF files get a
  readable error dialog instead of failing silently.
- A bundled five-page sample guide, *The Quiet Craft of Reading*, opens on first launch so the
  viewer is useful before you pick a file.
- **Built-in updates**: Paperlane quietly asks GitHub Releases whether a newer version exists
  shortly after opening, and shows an update button when one does. The Updates dialog (the
  circular-arrow button on the desktop toolbar, or the same button in the phone layout's top
  bar) checks on demand, shows what's new, downloads the new Windows executable, verifies its
  SHA-256 checksum, and — on Windows — swaps itself in and reopens automatically. On Android
  it opens the release download page so the phone can approve the new installer.
- Everything is rendered on the device; reading a PDF never uses the network. Only the optional
  update check and download talk to GitHub.

## Desktop

```powershell
cargo run --release
cargo build --release          # executable: target/release/paperlane.exe
cargo test                     # includes a real print-to-PDF spooling check on Windows (skipped when CI is set)
# Optional: keep the two-page PDF spooled by that printing check for inspection
$env:PAPERLANE_PRINT_CHECK_OUT = "shots/print-check.pdf"; cargo test print_to_pdf_driver
```

Arguments:

```text
paperlane [PDF] [--screenshot <file.png>] [--open <PDF>] [--show-print-dialog]
          [--show-updates] [--check-updates <file.txt>]
          [--show-pages] [--phone] [--search <text>] [--search-case]
          [--show-bookmarks] [--bookmark-pages <list>]
```

- `--screenshot <file.png>` opens the window without taking focus (and behind other windows on
  Windows), draws about 120 frames, saves the window picture to the PNG and exits. It starts
  from a clean temporary settings file, so the window size and picture are always the same.
  This is what Craft Anything uses for visual checks; `shots/now.png` is an example.
- `--open <PDF>` or a bare PDF path opens that file on launch. Without it, the bundled sample
  guide opens.
- `--phone` previews the phone layout in a 412×900 window; `--show-pages` opens the pages
  panel/sheet on launch. `shots/phone.png` and `shots/phone-sheet.png` show both.
- `--search <text>` opens the find bar with that query already searched and the first match
  selected; `--search-case` turns on match-case for it. `shots/search.png` shows the find bar
  and page highlights, `shots/search-quote.png` a jump to page 2, `shots/search-case.png` the
  match-case toggle and `shots/search-none.png` the empty state. `--show-bookmarks` opens the
  Bookmarks tab; `--bookmark-pages "1=Cover,3=Five ways to read deeply,5=Closing notes"` adds
  bookmarks on launch (1-based pages, optional label). `shots/bookmarks.png`,
  `shots/pages-bookmarks.png` and `shots/phone-bookmarks.png` show them.
- `--show-print-dialog` opens the Print dialog on launch; `shots/print-dialog.png` shows it.
- `--show-updates` opens the Updates dialog on launch and checks GitHub straight away.
  `--check-updates <file.txt>` does the same check without opening a window, writes a plain-text
  answer to the file (and prints it), and exits with status 0 when the check worked or 1 when it
  failed. `shots/updates-available.png`, `updates-downloading.png`, `updates-ready.png`,
  `updates-uptodate.png`, `updates-error.png` and `updates-phone.png` show the dialog states.

## Download Paperlane on Windows

1. Open <https://github.com/jaredtugaoliveira-bit/paperlane/releases/latest>.
2. Under **Assets**, download `paperlane-windows-x64.exe`. (The matching `.sha256` file holds its
   fingerprint if you want to check it.)
3. Put it in a folder you can write to — for example `%LOCALAPPDATA%\Programs\Paperlane\Paperlane.exe` —
   and double-click it. There is no installer wizard and no admin prompt is needed there.
   Keep it in a writable folder: the built-in updater replaces this file in place, so a copy in
   `C:\Program Files` may need Paperlane to be run as administrator to update itself.
4. The same executable can be pinned to the taskbar or given a desktop shortcut.

## Built-in updates

- About a second after Paperlane opens, it quietly asks
  `https://api.github.com/repos/jaredtugaoliveira-bit/paperlane/releases/latest` whether a newer
  version has been published. A failed quiet check is ignored; reading is never interrupted.
- When a newer version exists, the update button (top-right of the desktop toolbar, or between
  the title and search button on a phone-width window) turns terracotta and a toast says
  `Update available`. Opening it shows the version, release notes, and the current version.
- **On Windows**, `Download update` fetches `paperlane-windows-x64.exe` plus its `.sha256`
  checksum. The file is kept only if its SHA-256 matches; otherwise it is deleted and a plain
  error is shown. `Restart & install` starts a hidden PowerShell helper that waits for the old
  Paperlane process to exit, copies the verified executable over it, deletes the download and
  starts the new version. Bookmarks, recent files and window settings live in Paperlane's
  separate settings file and are kept.
- **On Android**, the dialog shows the new version and a single `Open download page` button.
  Android does not allow one app to silently replace itself; the button opens the GitHub release
  in the phone's browser so the new APK can be downloaded and installed with Android's normal
  confirmation. The phone app checks GitHub when it opens and when the update button is tapped.
- If GitHub can't be reached, checking manually shows a plain message with `Try again` and
  `Open release page`. Reading PDFs continues to work offline.
- Repository owners publish an update by bumping `version` in `app/Cargo.toml`, committing, and
  pushing a matching tag (for example `git tag v0.2.1 && git push origin v0.2.1`). The
  `Release` workflow in `.github/workflows/release.yml` checks that the tag matches `Cargo.toml`,
  runs the tests, builds `paperlane-windows-x64.exe`, writes its `.sha256`, attaches the Android
  APK, and creates the GitHub Release that the app reads. `PAPERLANE_GITHUB_REPO` at build time
  can point a fork at a different `owner/name`; a public repository is required for the
  password-free update check.

Windows narrower than 1100 points switch to the phone-style single-column layout
automatically: a slim top bar (document name, search button, pages sheet button, Open), the
optional find bar, the page canvas, and a bottom bar with page stepping, a typed page box, zoom
and fit/rotate controls. The sidebar becomes a slide-over sheet over a dimmed backdrop, with
the same Pages, Bookmarks and Results tabs. `shots/phone-search.png` and
`shots/phone-results.png` show search in the phone layout.

## Android app

An installable arm64 APK is included at `Paperlane-android.apk` (Android 8.0+). On a phone the
viewer uses the compact layout from the start. The same instructions are in
`Install-on-your-phone.txt`, next to the installer.

### Install it on your phone

**You only need one file: `app/Paperlane-android.apk` (about 25 MB), or the same file attached
to each GitHub Release at <https://github.com/jaredtugaoliveira-bit/paperlane/releases>.** Nothing
else in this folder goes on the phone, and the phone does not need to be connected to the
computer except to copy the file across. It needs an Android phone with Android 8.0 or newer and
a 64-bit ARM processor (almost every Android phone since about 2016). It cannot be installed on
an iPhone.

1. Copy `Paperlane-android.apk` to the phone: over a USB cable into the phone's Downloads folder,
   or by sending it to yourself (Google Drive, email, a messaging app), or by downloading it
   directly on the phone.
2. On the phone open the Files app (Samsung: "My Files") → Downloads and tap
   `Paperlane-android.apk`.
3. If asked, allow installs from that app (for example Files or Chrome): tap Settings, turn on
   "Allow from this source", go back and tap the file again.
4. If Play Protect warns that the app is unsafe or was not scanned, tap "More details" →
   "Install anyway". The warning appears because Paperlane is signed with its own developer key
   rather than distributed through the Play Store.
5. Tap Install, then Open. Paperlane appears in the app list and opens with the sample guide;
   the Open button inside the app opens Android's PDF picker.

The installer was rebuilt for v0.2.6 and verified on the computer: 25,820,864 bytes (SHA-256
`81cfae55…1ea4b`), 441 intact archive entries, package `com.paperlane.reader` 0.2.6
(versionCode 8), minSdk 26, targetSdk 35, arm64-v8a, the INTERNET and ACCESS_NETWORK_STATE
permissions (no dangerous ones), and a valid v2 developer signature. v0.2.1 keeps the app's top and bottom bars clear of the phone's status bar,
camera punch-hole and gesture bar ("Screen safe areas" below); v0.2.2 fixes the phone's update
check when the phone's own name lookup fails; v0.2.3 gives the check a deadline so a hanging
network ends with a message; v0.2.4 adds a "Test connection in browser" button to the Updates
dialog so a phone that keeps hanging can check whether it can reach GitHub at all ("Update checks
on the phone" below). It has not been installed on a physical phone or emulator here. If the
phone refuses it, note the exact message and the phone model.

- **Open** opens Android's document picker filtered to PDFs; the chosen file's name and bytes
  come back to the viewer through a small JNI bridge (`src/android_bridge.rs` +
  `MainActivity.java`). PDFs shared from other apps via "Open with" are accepted too.
- Page stepping, typed page jump, zoom buttons, pinch zoom, fit width/page and rotate are in
  the bottom bar; the top bar's search button opens the find bar (field, match counter, match
  case, previous/next, clear, close). The sheet has Pages, Bookmarks and Results tabs, so
  searching, bookmarking and renaming work the same way as on the desktop.
- The top bar has an update button beside the search button. It opens the same Updates dialog as
  the desktop app; when a newer GitHub Release exists, `Open download page` opens the release in
  the phone's browser (through `MainActivity.openReleasePage`) so the new APK can be installed
  with Android's confirmation. Android does not allow silent self-replacement.

### Screen safe areas (v0.2.1)

Phones with a punch-hole camera, a notch, or gesture navigation draw their own chrome over the
whole window. Earlier builds hid the system bars completely and drew the app's top bar at the
very top of the screen, so on phones such as the TCL NXTPAPER 60 Ultra the status bar and camera
hole covered the app's controls.

Now the window stays edge to edge but the system bars remain visible and transparent, and
`MainActivity` measures how far they reach (status bar + cutout + navigation/gesture area, in
pixels) and sends those numbers to Rust through `nativeOnSafeAreaInsets`. The Rust side converts
them to egui points with the display density and the compact layout places a clear spacer above
its top bar and below its bottom bar, so every control sits inside the visible screen. Where no
report arrives (a desktop `--phone` preview), the layout falls back to a small 24-point top
margin instead of guessing nothing.

### Scan a document with the camera (v0.2.7)

The phone app can now photograph a document and turn the shot into a PDF you can read:

- Tap the new camera button on the phone's top bar (or "Scan document" on the Results tab).
- Take the picture; Paperlane wraps it in a one-page PDF and opens it in the reader.
- The scan stays on the device — nothing is uploaded, and the result behaves like any other
  PDF: bookmarks, search, zoom and the phone's safe-area layout all work on it.

How it works: `MainActivity` opens the phone's camera with the system intent and hands the
photo back through `nativeOnScanPhoto`; Rust (`src/scanfix.rs`) finds the paper's four
corners, warps the view as if the photo had been taken from directly above — like a flatbed
scanner correcting a skewed page — and re-encodes the clean rectangle; then `src/scanpdf.rs`
writes it into a small PDF. When no paper is found the original photo is kept, so a scan
never fails.

### Update checks on the phone (v0.2.2 – v0.2.7)

The phone reported "Couldn't reach GitHub … dns failed resolve dns name api.github.com:443 failed
to lookup address information" even though the phone had internet: its system name lookup could
not resolve `api.github.com`, while the browser (which uses its own resolution path) could. The
update check now recognises that failure, asks Android's own resolver through the JNI bridge
(`InetAddress.getAllByName`, in `src/android_bridge.rs`) and retries the request against the
address it returns, keeping the original name in the `Host` header so the secure connection still
verifies. Any other failure retries once after a short pause, and the error message now leads with
what to do ("check the Wi-Fi or mobile data connection") instead of only the raw wording.

The phone then reported the check "spinning forever" with no message, and its data-usage screen
showed the app had used no data — the request was hanging rather than failing. v0.2.3 ends that
hang: every attempt has a connect and overall limit (and the whole check has a 30-second
deadline), so a network that accepts the request and then says nothing turns into a plain message
("GitHub took too long to answer…") instead of a spinner that never stops. The resolver-fallback
attempt also uses its own stricter limits for the same reason.

The phone still reported the check hanging with "zero data" used, so v0.2.4 adds the test the
person asked for: a **"Test connection in browser"** button in the Updates dialog, shown while
the check runs and on the failure screen. It opens GitHub's release page in the phone's browser —
the same path the "Open download page" button uses. If that page opens, the phone can reach GitHub
and only Paperlane's own request is hanging; if it does not, the phone itself is the problem and
the release page is the way to update.

The browser test opened, so the phone can reach GitHub and only the app's own request was hanging.
v0.2.5 therefore makes the update check travel a different road on Android: instead of ureq's own
socket, the request goes through Java's `HttpURLConnection` (`src/android_bridge.rs`, `http_get`)
— the same networking stack the browser uses, with the phone's own DNS, proxy and connection
rules applied. If Java has nothing to say (no activity attached, a non-200 answer, or a failure),
the check falls back to ureq exactly as before, so desktop behaviour is unchanged.

It still hung, and a developer friend's hint ("maybe Android blocks every connection from an app
it cannot check") pointed at the real cause: the manifest declared **no permissions at all**, so
the phone's per-app network rules never saw Paperlane as a networked app and silently dropped
every connection it tried to open — which is why the phone reported zero data used. v0.2.6
declares `android.permission.INTERNET` and `android.permission.ACCESS_NETWORK_STATE`, the first
permissions Paperlane has ever asked for; the packaged manifest now lists three uses-permissions
and the v2 signature still verifies. And v0.2.7 adds the camera scan described above, which
v0.2.8 improves: the shot is now auto-detected and straightened before it becomes a page.
v0.2.9 makes the detection work on a uniform background too (a pale sheet on a pale table),
and keeps the phone layout clear of the rounded screen corners and the gesture area.

v0.3.0 replaces the system camera with a live scanner: a new CameraX screen shows the
camera's preview with the detected paper's edge drawn over it as an orange outline, fed
by a Rust detector that runs on every frame. Once the detection stays confident for a
moment, the photo is taken automatically — full resolution, so nothing pixelates — and
handed to the reader. The system camera remains as the fallback, and the app now asks
for the camera permission itself — a denied permission falls back to the system camera,
so the screen is never black.

v0.3.1 adds a read mode: while reading on the phone, tap the page to hide the top and
bottom bars and give the page the whole screen; tap again to bring them back. They always
clear the round screen corners and the Android controls.

Why the APK grew from ~26 MB to ~48 MB: `useLegacyPackaging = false` in `android/app/build.gradle`
stores the Rust library (`libpaperlane_core.so`, ~22.5 MB) uncompressed inside the APK so Android
can map it straight into memory, instead of compressing it. The phone's installed size is similar
either way; only the download file is bigger. (Reverting to compressed libraries would shrink the
download back to ~26 MB at the cost of slower first launches.)
- Printing is currently wired only for Windows; the Android layout has no Print button.
- The APK was built and checked statically (signature, manifest, packaged native library,
  update and release-page code present); it has not been launched on a physical phone or emulator
  in this environment.

Rebuild the APK (the Gradle project lives in `android/`):

```powershell
rustup target add aarch64-linux-android
cargo install cargo-ndk
$env:ANDROID_HOME = "C:\path\to\android-sdk"        # platform 35, build-tools 35.0.0
$env:ANDROID_NDK_HOME = "C:\path\to\android-ndk-r27c"
powershell -ExecutionPolicy Bypass -File tools/build_android.ps1
```

The script runs `cargo ndk … build --lib --release` into `android/app/src/main/jniLibs/`, then
`gradlew.bat --no-daemon assembleDebug`, and copies the APK to `app/Paperlane-android.apk`.
Gradle runs without a background daemon.

## Keyboard shortcuts (desktop)

| Action | Shortcut |
| --- | --- |
| Open a PDF | `Ctrl+O` |
| Print | `Ctrl+P` |
| Toggle page sidebar | `Ctrl+B` |
| Next / previous page | `→`, `↓`, `PageDown`, `Space` / `←`, `↑`, `PageUp`, `Shift+Space` |
| First / last page | `Home` / `End` |
| Zoom in / out | `Ctrl++` / `Ctrl+-` |
| Fit whole page | `Ctrl+0` |
| Actual size (100%) | click the zoom percentage |
| Zoom with the wheel | `Ctrl` + scroll over the page |
| Rotate clockwise | `R` |
| Type a page number | click the page field, type, press `Enter` |
| Find in the document | `Ctrl+F` (focuses the search field) |
| Next / previous match | `Enter` / `Shift+Enter` while the search field is focused |
| Close search | `Esc` |
| Bookmark / unbookmark the current page | `Ctrl+D` |
| Save a bookmark rename / cancel it | `Enter` / `Esc` while the label field is open |

## Project layout

- `src/main.rs` — argument parsing, window/icon setup, screenshot-friendly viewport options.
- `src/app.rs` — app state, desktop layout, compact phone layout, dialogs, toasts, shortcuts.
- `src/pdf.rs` — document loading, texture caching, page / thumbnail rasterisation and rotation.
- `src/search.rs` — text extraction through a small `hayro` device (glyph text + page-space
  boxes), match finding, highlight rectangles, result snippets and rotation mapping.
- `src/printing.rs` — print dialog request, Windows chooser + GDI spooling (with its test).
- `src/updater.rs` — GitHub Releases check, release-note parsing, SHA-256 download verification,
  Windows self-replace helper, the update state machine and its tests.
- `src/android_bridge.rs` — Android file-picker / "open with" / release-page bridge (compiled for Android only).
- `src/lib.rs` — library root and Android `android_main` entry point.
- `.github/workflows/ci.yml` — runs tests and a release build on every push to `main`.
- `.github/workflows/release.yml` — tag-triggered release build and GitHub Release publication.
- `.gitignore`, `LICENSE` (MIT) — repository housekeeping.
- `src/theme.rs` — colours, Inter/Inter Display fonts, hand-painted vector icons and widgets.
- `assets/sample.pdf` — bundled sample guide (generated, committed so Rust builds don't need Python).
- `assets/fonts/` — Inter 4.1 static fonts (SIL Open Font License, see `Inter-LICENSE.txt`).
- `android/` — Gradle project, manifest, `MainActivity.java`, launcher icons and `jniLibs/`.
- `Paperlane-android.apk` — the one file to copy to an Android phone: built, debug-signed arm64
  APK ready to install.
- `Install-on-your-phone.txt` — plain-English install steps that sit beside the APK.
- `tools/generate_sample_pdf.py` — regenerates `assets/sample.pdf` (`pip install reportlab`).
- `tools/generate_android_icons.py` — regenerates the launcher icons (`pip install pillow`).
- `tools/build_android.ps1` — one-step Android rebuild and APK copy.

## Known limits

- Pure Rust rendering covers the vast majority of PDFs, but very complex transparency groups or
  exotic fonts can look slightly different from Adobe Reader. Scanned pages are shown as images.
- Search reads the text layer a PDF carries (embedded fonts with Unicode maps, standard fonts,
  Type 3 and invisible OCR text). A purely scanned PDF with no text layer has no words to find
  until OCR is added; OCR, text selection/copying, annotations and PDF-embedded outlines (the
  reader's own bookmarks are stored separately on the device) are not included.
- The search index is built in memory the first time a search runs; very large documents may
  pause briefly on the first keystroke.
- Bookmarks are keyed by the file path (or name and size for documents without a path, such as
  the bundled sample or a file picked on a phone) and kept in the app's settings file. Moving
  or renaming a file starts it with an empty bookmark list.
- Printing is Windows-only and prints each page scaled to fit the printer's paper.
- Automatic self-install of updates is Windows x64 only. Android, Linux and macOS builds check
  GitHub and then open the release page for a manual download; an automatic updater cannot
  replace a running executable on those systems in this version.
- Updates download the whole executable (no delta patches), need access to `api.github.com` and
  `github.com`, and trust GitHub's TLS plus the release's SHA-256 checksum. The repository is
  public; if it is ever made private, the password-free update check will stop working until a
  different distribution method is added.
- The updater was verified at several levels: unit tests (release parsing, real local HTTP
  download with a matching and a tampered checksum, and a real PowerShell helper that waits,
  replaces and relaunches a stand-in file); `--check-updates` against this repository's live
  v0.2.0 release; and a full windowed run of the published Windows executable pointed at a
  stand-in local release feed (27 MB download, checksum verified, `Restart & install` clicked,
  the running executable replaced with the served bytes, the downloaded copy deleted, and the
  new copy reopened). An update from v0.2.0 to a genuinely newer published GitHub Release (for
  example v0.2.1) has not been observed yet, so the first real one is worth watching once.
- The Android APK is arm64-only and has not been run on a device in this environment; its
  update button opens the release page in the phone's browser, which is likewise untested on a
  physical phone. The safe-area fix (v0.2.1) is verified statically: the packaged `MainActivity`
  contains `styleSystemUI`, `reportSafeArea` and the `nativeOnSafeAreaInsets(float, float, float,
  float)` JNI method, and the compact layout draws clear spacers for whatever Android reports.
  The v0.2.2 DNS fallback is verified the same way: the packaged `libpaperlane_core.so` carries
  the `getAllByName` JNI call and the new plain-English error wording, and a unit test covers the
  wording; whether the phone's resolver fallback actually reaches GitHub is for the device to say.

## Install counts and activation (planned, not built yet)

**How many devices have this app?** GitHub alone cannot count installs: the Releases API shows
download counts per asset, but a download is not an install and a re-download counts again, and
the phone has no store to report from. The reliable way is for the app itself to report: each
start it could send an anonymous "hello" (a random per-install id, the app version, the platform)
to a tiny counter endpoint, and the counter page shows distinct installs and starts. A free
serverless function (for example Cloudflare Workers or a GitHub Action + a small KV store) is
enough; no server to administer. GitHub also gives a free "Traffic" graph of page views and
clones for the repository itself, which is a rough proxy but needs nothing built.

**Activation for new installs.** Activation needs the app to know whether it has been activated
and to prove a new install is not activated. Two pieces are needed: (1) a place to remember the
state on the device — Android's own preferences file already does this for bookmarks, so an
"activated: true" flag fits right in; and (2) something to check against — either a simple
key/code the app verifies locally (offline, no server) or a call to a small server that records
which install ids are activated (works across reinstalls and devices). The first version could
ship with a local code check and add the server later without changing the on-device flag.
