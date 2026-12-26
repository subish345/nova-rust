plugins {
    id("com.android.application") version "9.5.2"
}

System.getenv("NOVA_ANDROID_BUILD")?.let { layout.buildDirectory.set(file(it)) }
val assetsRoot = file(providers.gradleProperty("novaUi").getOrElse("../ui/dist"))
val nativeRoot = layout.buildDirectory.dir("native")
val novaAbis = (System.getenv("NOVA_ABIS") ?: "arm64-v8a armeabi-v7a x86_64").split(" ")

android {
    namespace = "io.nova.music"
    compileSdk { version = release(37) { minorApiLevel = 0 } }
    ndkVersion = "28.2.13676358"
    defaultConfig {
        applicationId = "io.nova.music"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        minSdk = 26
        targetSdk = 37
        versionCode = 7
        versionName = "0.4.2"
        ndk { abiFilters += novaAbis }
    }
    buildFeatures { buildConfig = true }
    buildTypes {
        debug {
            applicationIdSuffix = ".dev"
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
        create("benchmark") {
            initWith(getByName("release"))
            applicationIdSuffix = ".benchmark"
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    sourceSets.getByName("main") {
        assets.directories.add(assetsRoot.absolutePath)
        jniLibs.directories.add(nativeRoot.get().asFile.absolutePath)
    }
    androidResources.noCompress += listOf("mp3", "m4a", "flac", "wav", "ogg")
}

dependencies {
    implementation("com.google.android.gms:play-services-auth:21.3.0")
    implementation("androidx.core:core:1.19.1")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    implementation("androidx.media3:media3-exoplayer:1.11.0")
    implementation("androidx.media3:media3-datasource-okhttp:1.11.0")
    implementation("androidx.media3:media3-session:1.11.0")
    implementation("androidx.media3:media3-exoplayer-hls:1.11.0")
    implementation("androidx.media3:media3-exoplayer-dash:1.11.0")
    implementation("androidx.webkit:webkit:1.14.0")
}

tasks.named("preBuild") {
    doFirst {
        check(assetsRoot.resolve("index.html").isFile) { "Build the UI first (see README.md)" }
        for (abi in novaAbis) {
            check(nativeRoot.get().file("$abi/libnova_jni.so").asFile.isFile) {
                "Build the Rust JNI bridge with ./build-native.sh first"
            }
        }
    }
}
