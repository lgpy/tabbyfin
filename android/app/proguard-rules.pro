# R8 rules for the release APK.

# The Rust side finds these by name: the player's surface and Media3's side of it, and what
# NdkContext hands over. The bindings' interfaces and structures are read by JNA through reflection.
-keep class io.github.lgpy.tabbyfin.VideoSurface { *; }
-keep class io.github.lgpy.tabbyfin.VideoSurface$* { *; }
-keep class io.github.lgpy.tabbyfin.Media3Bridge { *; }
-keep class io.github.lgpy.tabbyfin.Media3Bridge$* { *; }
-keep class io.github.lgpy.tabbyfin.bridge.** { *; }

# JNA is called from its own native library, and names AWT classes Android hasn't got.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-dontwarn java.awt.**

# File and line numbers, so stack traces in logcat stay readable.
-keepattributes SourceFile,LineNumberTable,RuntimeVisibleAnnotations
