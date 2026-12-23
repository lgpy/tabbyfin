import com.android.build.api.variant.FilterConfiguration

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The app's version is the workspace's (Cargo.toml), so a release tag only bumps it there.
val version: String = Regex("""(?m)^version = "(\d+\.\d+\.\d+)"""")
    .find(rootDir.resolve("../Cargo.toml").readText())
    ?.groupValues?.get(1)
    ?: error("no version in Cargo.toml")
// 0.2.0 is 200, 1.12.3 is 11203; times ten, so each ABI's APK has its own last digit.
val versionBase = version.split(".").map(String::toInt).let { (major, minor, patch) ->
    major * 10_000 + minor * 100 + patch
}
// Many televisions run 32-bit only, whatever their chip: armeabi-v7a is for them.
val abiDigits = mapOf("arm64-v8a" to 1, "x86_64" to 2, "armeabi-v7a" to 3)

android {
    namespace = "io.github.lgpy.tabbyfin"
    compileSdk = 37
    // The NDK the Rust library is built with (`cargo ndk`); Gradle only packages its output.
    ndkVersion = "29.0.14206865"

    defaultConfig {
        // The egui app's id too (packaging/android): this one installs over it and keeps its data.
        applicationId = "io.github.lgpy.tabbyfin"
        minSdk = 26
        targetSdk = 36
        // A debug APK holds every ABI built, and ends in 0.
        versionCode = versionBase * 10
        versionName = version
    }

    buildTypes {
        debug {
            // `ORG_GRADLE_PROJECT_idSuffix=.next` installs beside a release, whose key this build
            // hasn't got.
            applicationIdSuffix = providers.gradleProperty("idSuffix").orNull
        }
        release {
            // R8 shrinks Compose, Media3 and AndroidX to what's used; proguard-rules.pro keeps
            // what the Rust side calls by name. packaging/android/build.sh signs the APKs.
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    // A release APK per ABI: a phone needs only its own, and each is half the size of both.
    splits {
        abi {
            isEnable = gradle.startParameter.taskNames.any { it.contains("Release") }
            reset()
            // The ABIs that were built, so a one-ABI build doesn't make an empty APK for another.
            include(*abiDigits.keys.filter { file("src/main/jniLibs/$it").isDirectory }.toTypedArray())
            isUniversalApk = false
        }
    }

    packaging {
        // Keep the library's symbols, for stack traces in logcat (a release's are stripped in the
        // Rust build).
        jniLibs.keepDebugSymbols += "**/libtabbyfin_android_bridge.so"
    }

    buildFeatures {
        compose = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            // The generated UniFFI bindings, checked in beside the bridge
            // (tests/bindings_freshness.rs keeps them fresh): never edited here.
            java.srcDir("../../crates/android-bridge/bindings/kotlin")
            kotlin.srcDir("../../crates/android-bridge/bindings/kotlin")
            // Media3's side of the player, shared with packaging/android until that's removed.
            java.srcDir("../../packaging/android/src/shared/java")
        }
    }
}

androidComponents {
    onVariants(selector().withBuildType("release")) { variant ->
        variant.outputs.forEach { output ->
            val abi = output.filters.find { it.filterType == FilterConfiguration.FilterType.ABI }?.identifier
            abi?.let { output.versionCode.set(versionBase * 10 + abiDigits.getValue(it)) }
        }
    }
}

dependencies {
    // The Android artifact: the plain jar has no Android native dispatch.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("androidx.annotation:annotation:1.9.1")

    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.10.0")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.10.0")
    implementation("io.coil-kt.coil3:coil-compose:3.6.3")
    implementation("io.coil-kt.coil3:coil-network-okhttp:3.6.3")

    // Media3, the default player (Media3Bridge.java), with HLS for the server's transcodes, and
    // the system's media controls.
    implementation("androidx.media3:media3-exoplayer:1.8.0")
    implementation("androidx.media3:media3-exoplayer-hls:1.8.0")
    implementation("androidx.media3:media3-session:1.8.0")
    // Jellyfin's ffmpeg audio decoders for Media3 (DTS, TrueHD…); the version matches Media3's.
    implementation("org.jellyfin.media3:media3-ffmpeg-decoder:1.8.0+1")
}
