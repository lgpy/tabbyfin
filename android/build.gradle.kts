// AGP 9's built-in Kotlin compiles the app; the Compose compiler comes with the Kotlin it's told
// to use here, so the two are the same version.
buildscript {
    dependencies {
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:2.5.0")
    }
}

plugins {
    id("com.android.application") version "9.5.0" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.5.0" apply false
}
