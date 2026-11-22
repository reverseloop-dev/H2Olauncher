import java.io.File
import java.io.FileInputStream
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val localSigningFile = rootProject.file("keystore/keystore.properties")
val localSigning = Properties().apply {
    if (localSigningFile.exists()) {
        FileInputStream(localSigningFile).use { load(it) }
    }
}

val storeFilePath = System.getenv("H2O_KEYSTORE")
    ?: localSigning.getProperty("storeFile")
    ?: rootProject.file("keystore/h2o-release.jks").absolutePath
val signingStorePassword = System.getenv("H2O_STORE_PASSWORD")
    ?: localSigning.getProperty("storePassword")
val signingKeyAlias = System.getenv("H2O_KEY_ALIAS")
    ?: localSigning.getProperty("keyAlias")
    ?: "h2o"
val signingKeyPassword = System.getenv("H2O_KEY_PASSWORD")
    ?: localSigning.getProperty("keyPassword")
    ?: signingStorePassword
val signingReady = File(storeFilePath).exists() && !signingStorePassword.isNullOrEmpty()

android {
    namespace = "com.h2o.launcher"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.h2o.launcher"
        minSdk = 26
        targetSdk = 35
        versionCode = 41
        versionName = "0.2.0-alpha41"
    }

    signingConfigs {
        if (signingReady) {
            create("release") {
                storeFile = File(storeFilePath)
                storePassword = signingStorePassword
                keyAlias = signingKeyAlias
                keyPassword = signingKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            if (signingReady) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        jniLibs.useLegacyPackaging = true
        resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
    }
}

dependencies {
    implementation("com.alphacephei:vosk-android:0.3.47")
}

if (!signingReady) {
    tasks.matching { it.name.contains("Release") }.configureEach {
        doFirst {
            throw GradleException(
                "Firma release mancante: imposta H2O_STORE_PASSWORD e H2O_KEYSTORE " +
                    "(keystore atteso in $storeFilePath)."
            )
        }
    }
}
