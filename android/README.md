# LibreCore Android shell (scaffold)

This directory holds the initial Phase 6 Kotlin Android application scaffold matching the safe
handle-based boundary in `crates/librecore-android`.

## Status

**Scaffold only — not compiled or packaged into an APK in this repository yet.**

To build an ARM64 APK in an environment with the Android SDK and NDK:

1. Add a separately reviewed JNI `cdylib` crate implementing the `external fun` entry points in
   `MainActivity.kt` by forwarding to `librecore_android::NativeBridge`.
2. Add Gradle wrapper / build scripts targeting `arm64-v8a`.
3. Cross-compile with `cargo ndk -t arm64-v8a build --release`.
4. Test rendering, navigation, origin isolation, and permissions on an ARM64 Android device.
