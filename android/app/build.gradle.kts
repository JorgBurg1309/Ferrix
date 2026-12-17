plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// ferrix-core comes from the Rust workspace one folder up: cargo-ndk builds it for the phone
// (arm64-v8a) and the emulator (x86_64), UniFFI generates its Kotlin API.
val repo: File = rootDir.parentFile
val rustOut = layout.buildDirectory.dir("rust")
val ndkVersionUsed = "30.0.16248370"
// Release signing lives outside the repo (never commit it): ~/.ferrix/keystore.properties with
// storeFile, storePassword, keyAlias, keyPassword. Without it, release builds are unsigned.
val releaseKeyFile = File(System.getProperty("user.home"), ".ferrix/keystore.properties")
val releaseKey: Map<String, String>? = if (!releaseKeyFile.exists()) null else
    releaseKeyFile.readLines().filter { "=" in it }.associate { it.substringBefore("=").trim() to it.substringAfter("=").trim() }

android {
    namespace = "app.ferrix"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    ndkVersion = ndkVersionUsed

    defaultConfig {
        applicationId = "app.ferrix"
        minSdk = 26
        targetSdk = 37
        versionCode = 1
        versionName = "1.0.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        // The phones and emulators ferrix-core is built for.
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    if (releaseKey != null) signingConfigs.create("release") {
        storeFile = file(releaseKey.getValue("storeFile"))
        storePassword = releaseKey.getValue("storePassword")
        keyAlias = releaseKey.getValue("keyAlias")
        keyPassword = releaseKey.getValue("keyPassword")
    }
    buildTypes {
        release {
            if (releaseKey != null) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    buildFeatures { compose = true }
    sourceSets["main"].jniLibs.directories.add(rustOut.get().dir("jniLibs").asFile.path)
    sourceSets["main"].kotlin.directories.add(rustOut.get().dir("kotlin").asFile.path)
}

val cargoNdk by tasks.registering(Exec::class) {
    description = "Builds ferrix-android for arm64-v8a and x86_64."
    workingDir = repo
    environment("ANDROID_NDK_HOME", androidComponents.sdkComponents.sdkDirectory.get().dir("ndk/$ndkVersionUsed").asFile.path)
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "x86_64", "-P", "26",
        "-o", rustOut.get().dir("jniLibs").asFile.path,
        "build", "-p", "ferrix-android", "--release",
    )
    inputs.dir(repo.resolve("crates"))
    inputs.dir(repo.resolve("assets/filters"))
    outputs.dir(rustOut.map { it.dir("jniLibs") })
}

val hostLib by tasks.registering(Exec::class) {
    description = "Builds ferrix-android for this computer, for the bindings generator."
    workingDir = repo
    commandLine("cargo", "build", "-q", "-p", "ferrix-android")
}

val uniffiBindings by tasks.registering(Exec::class) {
    description = "Generates the Kotlin API of ferrix-android (from a host build, which keeps its UniFFI metadata)."
    workingDir = repo
    val hostLibFile = repo.resolve("target/debug/" + System.mapLibraryName("ferrix_android")).path
    commandLine(
        "cargo", "run", "-q", "-p", "ferrix-android", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", hostLibFile, "--language", "kotlin", "--no-format",
        "--out-dir", rustOut.get().dir("kotlin").asFile.path,
    )
    dependsOn(hostLib)
    inputs.dir(repo.resolve("crates"))
    outputs.dir(rustOut.map { it.dir("kotlin") })
}

tasks.named("preBuild") { dependsOn(cargoNdk, uniffiBindings) }

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2026.12.00")
    implementation(composeBom)
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("androidx.core:core-splashscreen:1.2.0")
    implementation("androidx.webkit:webkit:1.18.0")
    implementation("androidx.swiperefreshlayout:swiperefreshlayout:1.1.0")
    // UniFFI's Kotlin bindings call the Rust library through JNA.
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    testImplementation("junit:junit:4.13.2")
    androidTestImplementation(composeBom)
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
