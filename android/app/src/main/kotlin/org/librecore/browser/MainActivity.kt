// SPDX-License-Identifier: GPL-3.0-only
package org.librecore.browser

import android.app.Activity
import android.os.Bundle

/**
 * Early Kotlin application shell scaffold for LibreCore (ARM64 Android).
 *
 * This file defines the narrow native contract matching `crates/librecore-android`.
 * Building and packaging the APK requires the Android SDK/NDK and a separately reviewed
 * JNI shim (`extern "C"` exports) that forwards calls to `librecore_android::NativeBridge`.
 */
class MainActivity : Activity() {
    private var sessionHandle: Long = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Native library loading is deferred until the JNI cdylib is built with cargo-ndk:
        // System.loadLibrary("librecore_android_jni")
        // sessionHandle = nativeCreateSession()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (sessionHandle != 0L) {
            nativeDestroySession(sessionHandle)
            sessionHandle = 0L
        }
    }

    private external fun nativeCreateSession(): Long
    private external fun nativeDestroySession(handle: Long): Boolean
    private external fun nativeLoadHtml(handle: Long, url: String, html: String): String
    private external fun nativeGoBack(handle: Long): String?
    private external fun nativeGoForward(handle: Long): String?
    private external fun nativeBookmarkCurrent(handle: Long): Boolean
    private external fun nativeRenderRgba(
        handle: Long,
        width: Int,
        height: Int,
        scrollY: Double,
    ): ByteArray?
}
