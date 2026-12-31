import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Release builds are signed only when keystore.properties (not in git) is there:
// storeFile, storePassword, keyAlias, keyPassword.
val keystore = rootProject.file("keystore.properties").takeIf { it.exists() }
    ?.let { f -> Properties().apply { f.inputStream().use { load(it) } } }

android {
    namespace = "com.downloadbuddy.android"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.downloadbuddy.android"
        minSdk = 26
        targetSdk = 35
        versionCode = 7
        versionName = "0.5.2"
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = rootProject.file(keystore.getProperty("storeFile"))
            storePassword = keystore.getProperty("storePassword")
            keyAlias = keystore.getProperty("keyAlias")
            keyPassword = keystore.getProperty("keyPassword")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // youtubedl-android runs its Python and FFmpeg from the unpacked library folder.
    packaging { jniLibs { useLegacyPackaging = true } }
}

// The engine is Rust and is built outside Gradle. Say so plainly when it hasn't been, instead of
// failing later with hundreds of "unresolved reference" errors.
val checkEngine = tasks.register("checkEngine") {
    val needed = listOf(
        "src/main/jniLibs/arm64-v8a/libbuddy_ffi.so",
        "src/main/java/com/downloadbuddy/android/ffi/buddy_ffi.kt",
        "src/main/res/raw/ytdlp",
    ).map { layout.projectDirectory.file(it).asFile }
    doLast {
        val missing = needed.filterNot { it.exists() }
        if (missing.isNotEmpty()) {
            throw GradleException(
                "The download engine isn't built yet. In the project folder run\n" +
                    "  powershell -ExecutionPolicy Bypass -File scripts\\build-android-engine.ps1   (Windows)\n" +
                    "  bash apps/android/rust.sh                                                  (macOS, Linux)\n" +
                    "then build again. See docs/ANDROID.md. Missing: " + missing.joinToString { it.name },
            )
        }
    }
}
tasks.named("preBuild") { dependsOn(checkEngine) }

dependencies {
    val compose = platform("androidx.compose:compose-bom:2024.10.01")
    implementation(compose)
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.documentfile:documentfile:1.0.1")
    implementation("androidx.annotation:annotation:1.9.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")

    // The engine's generated bindings, and its certificate check.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    implementation("org.rustls:rustls-platform-verifier:0.2.0")

    // yt-dlp (with Python and QuickJS) and FFmpeg.
    implementation("io.github.junkfood02.youtubedl-android:library:0.18.1")
    implementation("io.github.junkfood02.youtubedl-android:ffmpeg:0.18.1")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
