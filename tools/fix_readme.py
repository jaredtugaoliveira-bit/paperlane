import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = """### Update checks on the phone (v0.2.2 – v0.2.4)"""
new = """### Update checks on the phone (v0.2.2 – v0.2.5)"""
if old not in s:
    raise SystemExit("heading not found")
s = s.replace(old, new, 1)

old2 = """The installer was rebuilt for v0.2.4 and verified on the computer: 25,815,184 bytes (SHA-256
`2fe51cf6…f3180`), 441 intact archive entries, package `com.paperlane.reader` 0.2.4
(versionCode 6), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature."""
new2 = """The installer was rebuilt for v0.2.5 and verified on the computer: 48,320,928 bytes (SHA-256
`edfe25f6…021cab3`), 441 intact archive entries, package `com.paperlane.reader` 0.2.5
(versionCode 7), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature."""
if old2 not in s:
    raise SystemExit("installer paragraph not found")
s = s.replace(old2, new2, 1)
io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")