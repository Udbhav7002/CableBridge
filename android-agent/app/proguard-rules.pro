# Keep MessagePack classes used via reflection/runtime decoding
-keep class org.msgpack.** { *; }
-dontwarn org.msgpack.**

# Keep CableBridge service and protocol classes
-keep class com.fastfiles.service.UsbFileService { *; }
-keep class com.fastfiles.protocol.** { *; }
-keep class com.fastfiles.fs.** { *; }
-keep class com.fastfiles.io.** { *; }
-keep class com.fastfiles.media.** { *; }
