plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "org.surroundead.android"
    compileSdk = 35

    defaultConfig {
        applicationId = "org.surroundead.android"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0-bootstrap"
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions {
        jvmTarget = "17"
    }
}
