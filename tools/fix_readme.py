import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()

old = """### Update checks on the phone (v0.2.2 – v0.2.5)"""
new = """### Update checks on the phone (v0.2.2 – v0.2.6)"""
if old not in s:
    raise SystemExit("heading not found")
s = s.replace(old, new, 1)

old2 = """The browser test opened, so the phone can reach GitHub and only the app's own request was hanging.
v0.2.5 therefore makes the update check travel a different road on Android: instead of ureq's own
socket, the request goes through Java's `HttpURLConnection` (`src/android_bridge.rs`, `http_get`)
— the same networking stack the browser uses, with the phone's own DNS, proxy and connection
rules applied. If Java has nothing to say (no activity attached, a non-200 answer, or a failure),
the check falls back to ureq exactly as before, so desktop behaviour is unchanged.
"""
new2 = """The browser test opened, so the phone can reach GitHub and only the app's own request was hanging.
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
and the v2 signature still verifies.
"""
if old2 not in s:
    raise SystemExit("pattern 2 not found")
s = s.replace(old2, new2, 1)

old3 = """The installer was rebuilt for v0.2.5 and verified on the computer: 48,320,928 bytes (SHA-256
`edfe25f6…021cab3`), 441 intact archive entries, package `com.paperlane.reader` 0.2.5
(versionCode 7), minSdk 26, targetSdk 35, arm64-v8a, no dangerous permissions, and a valid v2
developer signature."""
new3 = """The installer was rebuilt for v0.2.6 and verified on the computer: 25,820,864 bytes (SHA-256
`81cfae55…1ea4b`), 441 intact archive entries, package `com.paperlane.reader` 0.2.6
(versionCode 8), minSdk 26, targetSdk 35, arm64-v8a, the INTERNET and ACCESS_NETWORK_STATE
permissions (no dangerous ones), and a valid v2 developer signature."""
if old3 not in s:
    raise SystemExit("pattern 3 not found")
s = s.replace(old3, new3, 1)

io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")