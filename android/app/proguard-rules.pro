# ZXing and its embedded scanner are reached through reflection and
# manifest-declared activities, so keep them whole.
-keep class com.google.zxing.** { *; }
-keep class com.journeyapps.barcodescanner.** { *; }
-dontwarn com.google.zxing.**
