# Builds Paperlane's Android package (arm64-v8a) and copies the installable APK into app/.
#
# Needs once:
#   rustup target add aarch64-linux-android
#   cargo install cargo-ndk
#   Android SDK with platform 35 + build-tools 35.0.0, Android NDK r27+, JDK 17+
# Then, from app/ with ANDROID_HOME and ANDROID_NDK_HOME set:
#   powershell -ExecutionPolicy Bypass -File tools/build_android.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $env:ANDROID_HOME) { throw "Set ANDROID_HOME to your Android SDK folder." }
if (-not $env:ANDROID_NDK_HOME) { throw "Set ANDROID_NDK_HOME to your Android NDK folder." }

Push-Location $root
try {
    # 1. Compile the Rust viewer as a shared library for 64-bit ARM phones.
    cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --lib --release
    if ($LASTEXITCODE -ne 0) { throw "Rust build for Android failed." }

    # 2. Wrap it in an installable APK with Gradle (runs to completion, no daemon left behind).
    Push-Location android
    try {
        & .\gradlew.bat --no-daemon --console=plain assembleDebug
        if ($LASTEXITCODE -ne 0) { throw "Gradle build failed." }
    } finally {
        Pop-Location
    }

    Copy-Item android/app/build/outputs/apk/debug/app-debug.apk Paperlane-android.apk -Force
    Write-Host "Android APK ready: app/Paperlane-android.apk"
} finally {
    Pop-Location
}
