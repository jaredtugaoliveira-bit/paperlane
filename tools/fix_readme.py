import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
start = s.find("The installer was rebuilt for v0.2.3")
end = s.find("message and the phone\nmodel.", start)
assert start != -1 and end != -1, (start, end)
end = s.find(".", end) + 1
new = """The installer was rebuilt for v0.2.4 and verified on the computer: 25,815,184 bytes (SHA-256
`2fe51cf6…f3180`), 441 intact archive entries, package `com.paperlane.reader` 0.2.4
(versionCode 6), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature. v0.2.1 keeps the app's top and bottom bars clear of the phone's status bar,
camera punch-hole and gesture bar ("Screen safe areas" below); v0.2.2 fixes the phone's update
check when the phone's own name lookup fails; v0.2.3 gives the check a deadline so a hanging
network ends with a message; v0.2.4 adds a "Test connection in browser" button to the Updates
dialog so a phone that keeps hanging can check whether it can reach GitHub at all ("Update checks
on the phone" below). It has not been installed on a physical phone or emulator here. If the
phone refuses it, note the exact message and the phone model."""
s = s[:start] + new + s[end:]
io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")