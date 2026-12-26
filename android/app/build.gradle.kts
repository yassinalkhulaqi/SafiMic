plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.safimic.app"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.safimic.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 2
        versionName = "0.2.0"
    }

    signingConfigs {
        // CI passes a real keystore through secrets; without one the release
        // APK is signed with the debug key so it is always installable. It is
        // then clearly labeled as debug-signed in the README and the release.
        val keystore = System.getenv("SAFIMIC_KEYSTORE")?.takeIf { it.isNotBlank() }
        if (keystore != null) {
            create("release") {
                storeFile = file(keystore)
                storePassword = System.getenv("SAFIMIC_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("SAFIMIC_KEY_ALIAS")
                keyPassword = System.getenv("SAFIMIC_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = signingConfigs.findByName("release")
                ?: signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    lint {
        abortOnError = true
        warningsAsErrors = false
        // The release build without signing keys is debug-signed; see README.
        checkReleaseBuilds = true
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // zxing-android-embedded's CaptureManager calls ContextCompat/ActivityCompat;
    // without androidx.core the scanner crashes on permission check (missing class).
    implementation("androidx.core:core:1.15.0")
    testImplementation("junit:junit:4.13.2")
}
