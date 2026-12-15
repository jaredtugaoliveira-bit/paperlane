import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = "### Update checks on the phone (v0.2.2 – v0.2.6)"
new = """### Scan a document with the camera (v0.2.7)

The phone app can now photograph a document and turn the shot into a PDF you can read:

- Tap the new camera button on the phone's top bar (or "Scan document" on the Results tab).
- Take the picture; Paperlane wraps it in a one-page PDF and opens it in the reader.
- The scan stays on the device — nothing is uploaded, and the result behaves like any other
  PDF: bookmarks, search, zoom and the phone's safe-area layout all work on it.

How it works: `MainActivity` opens the phone's camera with the system intent and hands the
photo back through `nativeOnScanPhoto`; Rust (`src/scanpdf.rs`) writes a small PDF that
embeds the JPEG as the page's image, with no extra dependencies.

### Update checks on the phone (v0.2.2 – v0.2.7)"""
if old not in s:
    raise SystemExit("heading not found")
s = s.replace(old, new, 1)

old2 = "Paperlane is currently **v0.2.6**."
new2 = "Paperlane is currently **v0.2.7**."
if old2 not in s:
    raise SystemExit("version line not found")
s = s.replace(old2, new2, 1)

old3 = """declares `android.permission.INTERNET` and `android.permission.ACCESS_NETWORK_STATE`, the first
permissions Paperlane has ever asked for; the packaged manifest now lists three uses-permissions
and the v2 signature still verifies.
"""
new3 = """declares `android.permission.INTERNET` and `android.permission.ACCESS_NETWORK_STATE`, the first
permissions Paperlane has ever asked for; the packaged manifest now lists three uses-permissions
and the v2 signature still verifies. And v0.2.7 adds the camera scan described above.
"""
if old3 not in s:
    raise SystemExit("pattern 3 not found")
s = s.replace(old3, new3, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")