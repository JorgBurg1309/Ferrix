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
        }

    if (releaseKey != null) signingConfigs.create("release") {
        storeFile = file(releaseKey.getValue("storeFile"))
        storePassword = releaseKey.getValue("storePassword")
        keyAlias = releaseKey.getValue("keyAlias")
        keyPassword = releaseKey.getValue("keyPassword")
    }
    buildTypes {
        release {
            // Release downloads are for phones and tablets: arm64-v8a covers practically every one from
            // the last eight years, and Servo is built once.
            ndk { abiFilters += "arm64-v8a" }
            if (releaseKey != null) signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }
    buildFeatures { compose = true }
    // Native libraries compressed in the APK: with Servo they are ~100 MB uncompressed.
    packaging { jniLibs { useLegacyPackaging = true } }
    sourceSets["main"].jniLibs.directories.add(rustOut.get().dir("jniLibs").asFile.path)
    sourceSets["main"].kotlin.directories.add(rustOut.get().dir("kotlin").asFile.path)
}

// Servo for "Servo engine" tabs (experimental): -Pferrix.servo=true. Needs LLVM for bindgen
// (docs/SERVO_SETUP.md; -Pferrix.llvm=<folder>, default ~/tools/llvm) and a much longer build.
val withServo = providers.gradleProperty("ferrix.servo").map { it.toBoolean() }.getOrElse(false)
val llvmBin = providers.gradleProperty("ferrix.llvm").getOrElse(System.getProperty("user.home") + "/tools/llvm") + "/bin"

// Debug builds also run on the x86_64 emulator; a release build (APK or AAB) is arm64-v8a only.
val releaseBuild = gradle.startParameter.taskNames.any { it.contains("Release", ignoreCase = true) }
val abis = if (releaseBuild) listOf("arm64-v8a") else listOf("arm64-v8a", "x86_64")

val cargoNdk by tasks.registering(Exec::class) {
    description = "Builds ferrix-android for the phone (arm64-v8a) and, in debug builds, the emulator (x86_64)."
    workingDir = repo
    environment("ANDROID_NDK_HOME", androidComponents.sdkComponents.sdkDirectory.get().dir("ndk/$ndkVersionUsed").asFile.path)
    if (withServo) {
        environment("LIBCLANG_PATH", llvmBin)
        environment("PATH", llvmBin + File.pathSeparator + providers.environmentVariable("PATH").getOrElse(""))
    }
    commandLine(
        listOf("cargo", "ndk") + abis.flatMap { listOf("-t", it) } + listOf(
            "-P", "26",
            "-o", rustOut.get().dir("jniLibs").asFile.path,
            "build", "-p", "ferrix-android", "--profile", "android",
        ) + (if (withServo) listOf("--features", "servo", "--link-libcxx-shared") else emptyList()),
    )
    inputs.property("servo", withServo)
    inputs.property("abis", abis)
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
    // Device sync: periodic background sync on Wi-Fi, and scanning the PC's pairing QR code.
    implementation("androidx.work:work-runtime-ktx:2.11.0")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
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
