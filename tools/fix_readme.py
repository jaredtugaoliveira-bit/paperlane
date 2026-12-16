import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = "How it works: `MainActivity` opens the phone's camera with the system intent and hands the\nphoto back through `nativeOnScanPhoto`; Rust (`src/scanpdf.rs`) writes a small PDF that\nembeds the JPEG as the page's image, with no extra dependencies."
new = """How it works: `MainActivity` opens the phone's camera with the system intent and hands the
photo back through `nativeOnScanPhoto`; Rust (`src/scanfix.rs`) finds the paper's four
corners, warps the view as if the photo had been taken from directly above — like a flatbed
scanner correcting a skewed page — and re-encodes the clean rectangle; then `src/scanpdf.rs`
writes it into a small PDF. When no paper is found the original photo is kept, so a scan
never fails."""
if old not in s:
    raise SystemExit("scan section not found")
s = s.replace(old, new, 1)

old2 = "Paperlane is currently **v0.2.7**."
new2 = "Paperlane is currently **v0.2.8**."
if old2 not in s:
    raise SystemExit("version line not found")
s = s.replace(old2, new2, 1)

old3 = "and the v2 signature still verifies. And v0.2.7 adds the camera scan described above."
new3 = """and the v2 signature still verifies. And v0.2.7 adds the camera scan described above, which
v0.2.8 improves: the shot is now auto-detected and straightened before it becomes a page."""
if old3 not in s:
    raise SystemExit("pattern 3 not found")
s = s.replace(old3, new3, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")