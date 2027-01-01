import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// CI passes the workflow run number so every preview APK has a monotonic
// versionCode/versionName and screenshots can identify the exact build.
val buildNumber = System.getenv("SPECTACLES_BUILD_NUMBER")?.toIntOrNull()?.takeIf { it > 0 } ?: 1

android {
    // "native" is a Java keyword, so AGP rejects it as a namespace/R package.
    // The install identity (applicationId) keeps the requested app id.
    namespace = "com.umbra3l.spectacles.nativeapp"
    compileSdk = 37
    // Compose 1.13 (BOM 2026.12.00) requires the 37.1 minor SDK; targetSdk stays 37.
    compileSdkMinor = 1

    defaultConfig {
        applicationId = "com.umbra3l.spectacles.native"
        minSdk = 24
        targetSdk = 37
        versionCode = 1000 + buildNumber
        versionName = "0.1.0-native.$buildNumber"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    signingConfigs {
        // Public test key committed in the repo (shared with the Tauri build) so
        // preview builds keep a stable signature. Not for store releases.
        create("testRelease") {
            storeFile = rootProject.file("../../src-tauri/gen/android/spectacles-test.keystore")
            storePassword = "spectacles"
            keyAlias = "spectacles"
            keyPassword = "spectacles"
        }
    }

    buildTypes {
        getByName("release") {
            signingConfig = signingConfigs.getByName("testRelease")
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
    }

    packaging {
        // JNA dlopen()s libjnidispatch.so and the generated bindings register
        // libspectacles_core.so; both must be extracted to nativeLibraryDir.
        jniLibs.useLegacyPackaging = true
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_17
    }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.10.0")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    implementation("net.java.dev.jna:jna:5.19.1@aar")
}

// The reader bundle is generated (gitignored) before Gradle runs; fail loudly
// instead of packaging an APK whose WebView would have no reader assets.
tasks.named("preBuild") {
    val readerBundleIndex = project.layout.projectDirectory.file("src/main/assets/reader/index.html").asFile
    doFirst {
        check(readerBundleIndex.isFile) {
            "Missing native/android/app/src/main/assets/reader/index.html. " +
                "Run `pnpm exec vite build --config native/reader-web/vite.config.ts` from the repo root first."
        }
    }
}
