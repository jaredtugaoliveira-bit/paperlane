import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = "Paperlane is currently **v0.2.9**."
new = "Paperlane is currently **v0.3.0**."
if old not in s:
    raise SystemExit("version line not found")
s = s.replace(old, new, 1)

old2 = """v0.2.9 makes the detection work on a uniform background too (a pale sheet on a pale table),
and keeps the phone layout clear of the rounded screen corners and the gesture area."""
new2 = """v0.2.9 makes the detection work on a uniform background too (a pale sheet on a pale table),
and keeps the phone layout clear of the rounded screen corners and the gesture area.

v0.3.0 replaces the system camera with a live scanner: a new CameraX screen shows the
camera's preview with the detected paper's edge drawn over it as an orange outline, fed
by a Rust detector that runs on every frame. Once the detection stays confident for a
moment, the photo is taken automatically — full resolution, so nothing pixelates — and
handed to the reader. The system camera remains as the fallback."""
if old2 not in s:
    raise SystemExit("scan section not found")
s = s.replace(old2, new2, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")