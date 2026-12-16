import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Version kommt aus der Cargo.toml im Hauptverzeichnis (eine Stelle für EXE und APK)
val cargoVersion: String = rootDir.parentFile.resolve("Cargo.toml").readLines()
    .first { it.startsWith("version") }
    .substringAfter('"').substringBefore('"')
val versionParts = cargoVersion.split('.', '-', '+').map { it.toIntOrNull() ?: 0 } + listOf(0, 0, 0)

val keystorePath: String? = System.getenv("ANDROID_KEYSTORE")

android {
    namespace = "de.gernovember.roonpanel"
    compileSdk = 36

    defaultConfig {
        applicationId = "de.gernovember.roonpanel"
        minSdk = 31
        // 36: Android 17 verlangt erst ab Ziel-SDK 37 die Berechtigung „lokales Netzwerk“
        targetSdk = 36
        versionCode = versionParts[0] * 10000 + versionParts[1] * 100 + versionParts[2]
        versionName = cargoVersion
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    signingConfigs {
        create("release") {
            if (keystorePath != null) {
                storeFile = file(keystorePath)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = if (keystorePath != null) signingConfigs.getByName("release") else signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs { useLegacyPackaging = false }
    }
}

kotlin {
    compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
}
