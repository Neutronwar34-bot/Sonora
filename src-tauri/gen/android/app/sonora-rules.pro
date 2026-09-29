# Called from Rust through JNI (src-tauri/src/android_media.rs): R8 must not
# remove or rename them, as nothing on the Java side calls them.
-keep class app.sonora.player.PlaybackService { *; }
-keep class app.sonora.player.PlaybackService$Companion { *; }
-keep class app.sonora.player.PlaybackService$State { *; }
-keep class app.sonora.player.SonoraNative { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
# Called from the page (window.SonoraInsets, MainActivity.kt).
-keepclassmembers class app.sonora.player.MainActivity$InsetsBridge {
    @android.webkit.JavascriptInterface <methods>;
}
