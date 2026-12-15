import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = """The installer was rebuilt for v0.2.2 and verified on the computer: 25,790,464 bytes (SHA-256
`7f40beb8…97a87`), 441 intact archive entries, package `com.paperlane.reader` 0.2.2
(versionCode 4), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature. v0.2.1 keeps the app's top and bottom bars clear of the phone's status bar,
camera punch-hole and gesture bar ("Screen safe areas" below); v0.2.2 fixes the phone's update
check when the phone's own name lookup fails ("Update checks on the phone" below). It has not
been installed on a physical phone or emulator here. If the phone refuses it, note the exact
message and the phone model.
"""
new = """The installer was rebuilt for v0.2.3 and verified on the computer: 25,814,368 bytes (SHA-256
`639d8528…02315`), 441 intact archive entries, package `com.paperlane.reader` 0.2.3
(versionCode 5), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature. v0.2.1 keeps the app's top and bottom bars clear of the phone's status bar,
camera punch-hole and gesture bar ("Screen safe areas" below); v0.2.2 fixes the phone's update
check when the phone's own name lookup fails; v0.2.3 gives the check a deadline so a hanging
network ends with a message ("Update checks on the phone" below). It has not been installed on
a physical phone or emulator here. If the phone refuses it, note the exact message and the phone
model.
"""
if old not in s:
    raise SystemExit("pattern not found")
s = s.replace(old, new, 1)
io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")