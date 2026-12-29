// Top-level build file where you can add configuration options common to all sub-projects/modules.
buildscript {
    repositories {
        google()
    }
    dependencies {
        /*
         * Overrides the D8/R8 that AGP 8.10.1 bundles (8.10.9). Gradle's conflict
         * resolution picks the higher version, so this is the whole mechanism.
         *
         * 8.10.x miscompiles `NowPlayingScreen`, which is large enough — 36
         * parameters, ~5,500 dex instructions, registers past v287 — to hit a
         * register-allocation bug in debug-mode dexing. Resolving phis at one of
         * the join points emits `const/16 v29, #int 48` over the register already
         * holding the `MeshPalette` from `rememberArtworkColors`, and the
         * `MeshGradientBackground` call downstream then reads it back as a
         * reference:
         *
         *   [0x116d] copy-reference v16<-v29 type=PositiveByteConstant
         *
         * ART's verifier rejects the whole class for that, so the dev build died
         * with a VerifyError the moment the player composed. The JVM bytecode
         * kotlinc produces is valid — the fault is entirely in the dex lowering,
         * and it is fixed as of 8.11.32. 8.13.x is the newest 8.x line, and also
         * the first to read Kotlin 2.3 @Metadata: 8.10.9 caps out at 2.2.0 and
         * warns "malformed kotlin.Metadata" on every class this project compiles.
         *
         * Only debug dexing is affected — release-mode allocation keeps the
         * palette in place, which is why prod builds were fine and only dev
         * crashed. Removable once AGP itself bundles something past 8.11.32.
         */
        classpath("com.android.tools:r8:8.13.23")
    }
}
/*
 * Version code and version name for the Android app.
 *
 * No "v" in the name — the in-app updater reads it as a number; the "v" is the
 * release tag's alone.
 */
val androidReleaseRun = providers.gradleProperty("androidReleaseRun").orNull?.toInt()
extra["novaVersionCode"] = 42 + (androidReleaseRun ?: 0)
extra["novaVersionName"] = androidReleaseRun?.let { "1.10.$it" } ?: "1.10"

/*
 * Bump this by hand before cutting each sideloaded test build ("beta2",
 * "beta3", ...) and blank it out before cutting the real release. Marks the
 * versionName above as a pre-release: AppUpdateChecker.isNewer() treats any
 * "-suffix" as older than a clean release of the same number, so testers
 * still get the update prompt once the matching tag is actually published.
 *
 * Applied to release builds as well as debug ones, and that is the whole
 * point of it. A sideloaded beta is a *release* build — signed with the real
 * key, installed over the real package — so leaving the marker off it is
 * exactly the case that strands a tester: their build calls itself 1.6.1,
 * the published 1.6.1 then matches it, isNewer() says no, and no prompt ever
 * comes. Blanking this line is the one step that turns a beta into a release,
 * so it is the one place to get right.
 */
extra["novaBetaSuffix"] = ""

plugins {
    id("com.android.application") version "8.10.1" apply false
    id("com.android.library") version "8.10.1" apply false
    id("org.jetbrains.kotlin.android") version "2.3.20" apply false
    id("org.jetbrains.kotlin.multiplatform") version "2.3.20" apply false
    id("org.jetbrains.kotlin.jvm") version "2.3.20" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20" apply false
    id("org.jetbrains.kotlin.plugin.serialization") version "2.3.20" apply false
    id("org.jetbrains.compose") version "1.10.3" apply false
}

// Exercise JNI on the host too. A missing Rust library must fail the test run.
val kotlinReference = providers.gradleProperty("novaReference").map { it.toBooleanStrict() }.orElse(false)
val rustHostLibrary = file("rust/target/debug/" + System.mapLibraryName("nova_core"))
val rustHost by tasks.registering(Exec::class) {
    val pathEnv = providers.environmentVariable("PATH").orNull.orEmpty()
    val pathEntries = pathEnv.split(java.io.File.pathSeparator).filter { it.isNotEmpty() }
    val cargoBin = sequenceOf(
        providers.environmentVariable("CARGO").orNull,
        pathEntries.map { java.io.File(it, "cargo").path }
            .firstOrNull { java.io.File(it).canExecute() },
        providers.environmentVariable("CARGO_HOME").orNull?.let { "$it/bin/cargo" },
        java.io.File(System.getProperty("user.home"), ".cargo/bin/cargo").path,
    ).filterNotNull().firstOrNull { java.io.File(it).canExecute() } ?: "cargo"
    workingDir("rust")
    environment("CARGO_TARGET_DIR", file("rust/target").absolutePath)
    java.io.File(cargoBin).parent?.takeIf { dir -> dir !in pathEntries }?.let { dir ->
        environment("PATH", if (pathEnv.isEmpty()) dir else "$dir${java.io.File.pathSeparator}$pathEnv")
    }
    commandLine(cargoBin, "build", "--locked")
    inputs.files(fileTree("rust/src"), file("rust/Cargo.toml"), file("rust/Cargo.lock"))
    outputs.file(rustHostLibrary)
}
subprojects {
    tasks.withType<Test>().configureEach {
        if (kotlinReference.get()) {
            systemProperty("nova.rust.mode", "kotlin")
        } else {
            dependsOn(rustHost)
            inputs.file(rustHostLibrary)
            systemProperty("nova.rust.mode", "required")
            systemProperty("nova.rust.library", rustHostLibrary.absolutePath)
        }
    }
}
