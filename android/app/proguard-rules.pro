# JNA (used by the UniFFI bindings) finds classes and fields by name.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class uniffi.ferrix_android.** { *; }
-dontwarn java.awt.**
