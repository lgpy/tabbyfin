plugins {
    id("com.android.application")
    // Kotlin comes from AGP 9's built-in Kotlin support (no external plugin;
    // see the root build.gradle.kts comment).
}

android {
    namespace = "io.github.lgpy.tabbyfin.slice"
    compileSdk = 36
    // Matches production packaging/android. Gradle only packages the prebuilt
    // .so from jniLibs; the NDK builds it (cargo ndk, see README.md).
    ndkVersion = "29.0.14206865"

    defaultConfig {
        applicationId = "io.github.lgpy.tabbyfin.slice"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            // The CHECKED-IN UniFFI bindings (crates/android-bridge/bindings/kotlin).
            // GENERATED CODE — pinned by the Rust-side freshness test
            // (crates/android-bridge/tests/bindings_freshness.rs byte-compares
            // regenerated output); do not edit, regenerate via the crate's
            // uniffi-bindgen bin. Referenced in place (not copied) so the
            // freshness gate stays the single source of truth. AGP 9's
            // built-in Kotlin only picks the directory up when it is added to
            // BOTH the java and the kotlin source set. (srcDir is deprecated
            // in AGP 9.5 in favor of a `directories` set; kept here because it
            // is the proven-working API on this pinned AGP — a warning, not an
            // error.)
            java.srcDir("../../crates/android-bridge/bindings/kotlin")
            kotlin.srcDir("../../crates/android-bridge/bindings/kotlin")
        }
    }
}

dependencies {
    // The proven offline-cached set (see README.md for cache paths):
    // JNA forced to the Android AAR artifact — the plain coordinate resolves
    // the JVM jar, which lacks Android native dispatch and fails at runtime
    // with UnsatisfiedLinkError (UniFFI bindings use JNA direct mapping).
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // Suspend-call runtime for the generated bindings.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // androidx.annotation.RequiresApi used by the bindings' Cleaner split.
    implementation("androidx.annotation:annotation:1.9.1")
}
