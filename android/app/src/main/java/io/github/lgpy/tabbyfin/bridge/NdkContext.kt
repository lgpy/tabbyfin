package io.github.lgpy.tabbyfin.bridge

import android.content.Context
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Supplies the Android application context to Rust exactly once — the ndk-context
 * init contract of crates/android-bridge/src/store/android.rs.
 *
 * The package name is NOT free: the `external fun initialize` resolves to the
 * JNI export `Java_io_github_lgpy_tabbyfin_bridge_NdkContext_00024Companion_initialize`
 * implemented in store/android.rs (`$` in the companion name escapes to `_00024`),
 * which captures filesDir and calls ndk_context::initialize_android_context exactly
 * once. `initOnce(applicationContext)` MUST run before any AndroidBridge is
 * constructed — without it every store op fails loudly with ContextNotInitialized.
 *
 * TabbyfinApp.onCreate calls initOnce; Application.onCreate runs before any
 * Activity, so the bridge (constructed lazily on first use) is always preceded
 * by the init.
 */
class NdkContext {
    companion object {
        private val done = AtomicBoolean(false)

        init {
            // Same soname as uniffi.toml cdylib_name and the bindings'
            // findLibraryName(); JNA's Native.register loads the same library,
            // a second load is a no-op.
            System.loadLibrary("tabbyfin_android_bridge")
        }

        external fun initialize(context: Context)

        fun initOnce(context: Context) {
            if (done.compareAndSet(false, true)) {
                initialize(context.applicationContext)
            }
        }
    }
}
