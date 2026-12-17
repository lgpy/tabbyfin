# R8 rules for the release APK. The Rust side finds the app's classes, their methods and
# their native methods by name (MainActivity's JNI exports, `load_class` and RegisterNatives
# for VideoSurface, Media3Bridge and DownloadService, whose static methods Rust calls by name),
# so none of them may be renamed or removed.
-keep class io.github.lgpy.tabbyfin.** { *; }

# MainActivity reads GameActivity's native handle by name (resumeNative, for picture-in-picture).
-keepclassmembers class com.google.androidgamesdk.GameActivity { long nativeHandle; }

# File and line numbers, so stack traces in logcat stay readable.
-keepattributes SourceFile,LineNumberTable
