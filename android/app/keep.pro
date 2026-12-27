# JNA finds these by their names, from C, and so do the bindings that UniFFI generates with it.
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class io.github.ladysharkyshark.curiosa.core.** { *; }
# JNA can also be used on computers.
-dontwarn java.awt.**
