// @version 1.0.1
// Changelog:
// - 1.0.1 (2026-12-14): Bump compileSdk from 34 to 36 to satisfy :tauri-android AAR metadata requirement.
// - 1.0.0 (2026-12-14): Initial Android Gradle library config for SAM native WebView cookie capture plugin.

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.github.strataaccountmanager.mobilebrowser"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }

    kotlinOptions {
        jvmTarget = "1.8"
    }
}

dependencies {
    implementation(project(":tauri-android"))
    implementation("androidx.core:core-ktx:1.12.0")
    implementation("androidx.appcompat:appcompat:1.6.1")
}
