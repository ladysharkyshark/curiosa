import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// Phones use arm64-v8a. For an emulator on a PC, build with -Pabi=x86_64.
val targetAbi = providers.gradleProperty("abi").getOrElse("arm64-v8a")

android {
    namespace = "io.github.ladysharkyshark.curiosa"

    // compileSdk, buildToolsVersion and ndkVersion must match flake.nix.
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    buildToolsVersion = "37.0.0"
    ndkVersion = "30.0.16248370"

    defaultConfig {
        // Android's identity for the app: changing it makes a new app with empty data.
        applicationId = "io.github.ladysharkyshark.curiosa"
        minSdk = 37
        targetSdk = 37
        versionCode = 1
        versionName = "0.0.1"
        // JNA ships libraries for many ABIs. We only build Rust for this one.
        ndk { abiFilters += targetAbi }
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        // Left unsigned here.
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep.pro")
        }
        // To install by hand, beside a release: just as fast and small, but signed with a key that is not
        // secret. Everything else tests this one, because R8 can break what works without it.
        create("trial") {
            initWith(getByName("release"))
            applicationIdSuffix = ".trial"
            versionNameSuffix = "-trial"
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    testBuildType = "trial"

    buildFeatures { compose = true }

    // They are read in pieces, and compressing them again gains nothing.
    androidResources { noCompress += listOf("m4s", "ts", "m3u8") }

    // A list of the dependencies that only Google can read.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
}

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.media3.exoplayer)
    implementation(libs.androidx.media3.exoplayer.hls)
    implementation(libs.androidx.media3.ui.compose)
    implementation(libs.androidx.webkit)

    // Both are needed by the Kotlin code that UniFFI generates.
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.jna) { artifact { type = "aar" } }

    androidTestImplementation(libs.androidx.test.ext.junit)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.uiautomator)
}

/** Builds the core with `android.sh`, laid out as Android expects: `<abi>/lib*.so`. */
@UntrackedTask(because = "Cargo decides what is out of date")
abstract class BuildCore : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Input abstract val abi: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @TaskAction
    fun build() {
        val target = if (abi.get() == "x86_64") "x86_64-linux-android" else "aarch64-linux-android"
        execOps.exec {
            workingDir(workspace)
            environment("ANDROID_TARGET", target)
            // Always optimized, because plugins would take many times as long to compile.
            commandLine(
                "./android.sh", "build", "--locked", "--release", "--lib", "--package", "curiosa-android",
            )
        }
        files.sync {
            from(workspace.file("target/$target/release/libcuriosa_android.so")) { into(abi.get()) }
            into(outputDir)
        }
    }
}

/** Generates the Kotlin side from the metadata that UniFFI embeds in the library. */
abstract class GenerateBindings : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val libraries: DirectoryProperty
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val configuration: ConfigurableFileCollection
    @get:Input abstract val abi: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @TaskAction
    fun generate() {
        files.delete { delete(outputDir) }
        execOps.exec {
            workingDir(workspace)
            commandLine(
                "cargo", "run", "--locked", "--quiet", "--package", "uniffi-bindgen", "--",
                "generate", libraries.file("${abi.get()}/libcuriosa_android.so").get().asFile,
                "--language", "kotlin", "--no-format", "--out-dir", outputDir.get().asFile,
            )
        }
    }
}

/** Compiles the plugins, and puts each beside its saved pages: `plugins/<name>/`. */
@UntrackedTask(because = "Cargo decides what is out of date")
abstract class BuildPlugins : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @TaskAction
    fun build() {
        val target = "wasm32-unknown-unknown"
        execOps.exec {
            workingDir(workspace)
            commandLine(
                "cargo", "build", "--locked", "--lib", "--profile", "plugin", "--target", target,
                "-p", "plugin-lewdex", "-p", "plugin-pornhub", "-p", "plugin-xhamster", "-p", "test-plugin",
            )
        }
        val built = workspace.dir("target/$target/plugin").get()
        files.sync {
            for (name in listOf("lewdex", "pornhub", "xhamster")) {
                from(built.file("$name.wasm")) { into("plugins/$name") }
                from(workspace.dir("plugins/$name/tests")) { into("plugins/$name") }
            }
            from(built.file("test_plugin.wasm"))
            into(outputDir)
        }
    }
}

/** Makes the videos with FFmpeg, in `videos/`. */
@CacheableTask
abstract class MakeVideos : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val script: RegularFileProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations

    @TaskAction
    fun make() {
        execOps.exec { commandLine(script.get().asFile, outputDir.dir("videos").get().asFile) }
    }
}

androidComponents {
    // It can't run without optimizing, and nobody needs it.
    beforeVariants(selector().withBuildType("debug")) { it.enable = false }

    val root = rootProject.layout.projectDirectory
    val buildCore = tasks.register<BuildCore>("buildCore") {
        workspace = root.dir("..")
        abi = targetAbi
    }
    val bindings = tasks.register<GenerateBindings>("generateBindings") {
        workspace = root.dir("..")
        libraries = buildCore.flatMap { it.outputDir }
        abi = targetAbi
        configuration.from(root.file("../Cargo.lock"), root.file("../crates/curiosa-android/uniffi.toml"))
    }
    val buildPlugins = tasks.register<BuildPlugins>("buildPlugins") { workspace = root.dir("..") }
    val makeVideos = tasks.register<MakeVideos>("makeVideos") { script = root.file("videos.sh") }

    onVariants { variant ->
        requireNotNull(variant.sources.jniLibs)
            .addGeneratedSourceDirectory(buildCore, BuildCore::outputDir)
        requireNotNull(variant.sources.kotlin)
            .addGeneratedSourceDirectory(bindings, GenerateBindings::outputDir)
        val assets = requireNotNull(variant.sources.assets)
        assets.addGeneratedSourceDirectory(buildPlugins, BuildPlugins::outputDir)
        assets.addGeneratedSourceDirectory(makeVideos, MakeVideos::outputDir)
    }
}
