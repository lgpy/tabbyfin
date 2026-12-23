// Root build script for the minimal offline Android slice hosting the
// tabbyfin-android-bridge UniFFI cdylib. Mirrors the proven spike setup
// (refs/vibe/reaped/uniffi-android-bridge-spike-a91747177cab): AGP 9.5.0 with
// its BUILT-IN Kotlin support — the external org.jetbrains.kotlin.android
// plugin is rejected by AGP 9's new DSL, so no Kotlin plugin is declared here.
plugins {
    id("com.android.application") version "9.5.0" apply false
}
