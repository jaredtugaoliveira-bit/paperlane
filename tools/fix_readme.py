import io
p = "README.md"
s = io.open(p, encoding="utf-8").read()
old = """- The Android APK is arm64-only and has not been run on a device in this environment; its
  update button opens the release page in the phone's browser, which is likewise untested on a
  physical phone. The safe-area fix (v0.2.1) is verified statically: the packaged `MainActivity`
  contains `styleSystemUI`, `reportSafeArea` and the `nativeOnSafeAreaInsets(float, float, float,
  float)` JNI method, and the compact layout draws clear spacers for whatever Android reports.
"""
new = """- The Android APK is arm64-only and has not been run on a device in this environment; its
  update button opens the release page in the phone's browser, which is likewise untested on a
  physical phone. The safe-area fix (v0.2.1) is verified statically: the packaged `MainActivity`
  contains `styleSystemUI`, `reportSafeArea` and the `nativeOnSafeAreaInsets(float, float, float,
  float)` JNI method, and the compact layout draws clear spacers for whatever Android reports.
  The v0.2.2 DNS fallback is verified the same way: the packaged `libpaperlane_core.so` carries
  the `getAllByName` JNI call and the new plain-English error wording, and a unit test covers the
  wording; whether the phone's resolver fallback actually reaches GitHub is for the device to say.
"""
if old not in s:
    raise SystemExit("pattern not found")
s = s.replace(old, new, 1)
io.open(p, "w", encoding="utf-8", newline="").write(s)
print("ok")