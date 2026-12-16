import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = "Paperlane is currently **v0.3.0**."
new = "Paperlane is currently **v0.3.1**."
if old not in s:
    raise SystemExit("version line not found")
s = s.replace(old, new, 1)

old2 = """handed to the reader. The system camera remains as the fallback."""
new2 = """handed to the reader. The system camera remains as the fallback, and the app now asks
for the camera permission itself — a denied permission falls back to the system camera,
so the screen is never black.

v0.3.1 adds a read mode: while reading on the phone, tap the page to hide the top and
bottom bars and give the page the whole screen; tap again to bring them back. They always
clear the round screen corners and the Android controls."""
if old2 not in s:
    raise SystemExit("scan section not found")
s = s.replace(old2, new2, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")