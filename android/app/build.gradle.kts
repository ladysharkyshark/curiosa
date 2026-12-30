import com.android.build.api.variant.Variant
import com.mikepenz.aboutlibraries.plugin.StrictMode
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
    alias(libs.plugins.aboutlibraries)
    // It comes with the Kotlin plugin.
    id("org.jetbrains.kotlin.plugin.parcelize")
}

// Phones use arm64-v8a. For an emulator on a PC, build with -Pabi=x86_64.
val targetAbi = providers.gradleProperty("abi").getOrElse("arm64-v8a")

// The version of both apps, such as 1.2.3.
val appVersion =
    providers
        .fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml"))
        .asText
        .map { toml ->
            requireNotNull(Regex("""\[workspace\.package]\s+version = "(\d+\.\d+\.\d+)"""").find(toml)) {
                    "Cargo.toml has no version like 1.2.3 below [workspace.package]"
                }
                .groupValues[1]
        }
        .get()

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
        // Downloads outside of the app need it. The same as in android.sh and `oldestPlatform` in flake.nix.
        minSdk = 34
        targetSdk = 37
        versionName = appVersion
        // Android only updates to a higher number: 1.2.3 becomes 1002003.
        versionCode =
            appVersion.split(".").fold(0) { code, part -> code * 1000 + part.toInt() }.coerceAtLeast(1)
        // JNA ships libraries for many ABIs. We only build Rust for this one.
        ndk { abiFilters += targetAbi }
    }

    buildTypes {
        // Left unsigned here.
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep.pro")
        }
        // To install by hand, beside a release: just as fast and small, but signed with a key that is not
        // secret.
        create("trial") {
            initWith(getByName("release"))
            applicationIdSuffix = ".trial"
            versionNameSuffix = "-trial"
            signingConfig = signingConfigs.getByName("debug")
        }
        // The same with made-up sites, for the tests. It contacts nobody.
        create("sample") {
            initWith(getByName("trial"))
            applicationIdSuffix = ".sample"
            versionNameSuffix = "-sample"
        }
    }

    // `./android/build.sh :app:testSampleUnitTest` runs on this computer.
    testBuildType = "sample"

    buildFeatures { compose = true }

    // They are read in pieces, and compressing them again gains nothing.
    androidResources { noCompress += listOf("m4s", "ts", "m3u8") }

    // A list of the dependencies that only Google can read.
    dependenciesInfo {
        includeInApk = false
        includeInBundle = false
    }
}

// Its sheets, sliders and pulling to refresh.
kotlin { compilerOptions { optIn.add("androidx.compose.material3.ExperimentalMaterial3Api") } }

// Lists the licenses of the libraries below for the app. licenses.sh does the same for Rust, below.
aboutLibraries {
    // The same result everywhere, also without internet.
    offlineMode = true
    collect {
        includePlatform = false
        // The license texts, which the libraries themselves don't contain.
        configPath = file("../licenses")
    }
    // Stops the build if a new library has another license. If that's fine, add the library here, and
    // its license text to `licenses`.
    license {
        strictMode = StrictMode.FAIL
        allowedLicenses = listOf("Apache-2.0")
        allowedLicensesMap =
            mapOf(
                "MIT" to listOf("org.checkerframework:checker-qual"),
                // Can be used under this one or the Apache License. We use the Apache License.
                "LGPL-2.1-or-later" to listOf("net.java.dev.jna:jna"),
            )
    }
}

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.media3.exoplayer)
    implementation(libs.androidx.media3.exoplayer.hls)
    implementation(libs.androidx.media3.datasource.okhttp)
    implementation(libs.androidx.media3.ui.compose)
    implementation(libs.androidx.navigation3.ui)
    implementation(libs.androidx.webkit)
    implementation(libs.aboutlibraries.compose.material3)
    implementation(libs.coil.compose)

    // Both are needed by the Kotlin code that UniFFI generates.
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.jna) { artifact { type = "aar" } }

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    // The same library for this computer.
    testImplementation(libs.jna)
}

/** Builds the core with `android.sh`, laid out as Android expects: `<abi>/lib*.so`. */
@UntrackedTask(because = "Cargo decides what is out of date")
abstract class BuildCore : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Input abstract val abi: Property<String>
    @get:Input abstract val features: Property<String>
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
                "--features", features.get(),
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

/** Builds the core with the made-up sites for this computer, for tests that need no Android. */
@UntrackedTask(because = "Cargo decides what is out of date")
abstract class BuildHostCore : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations

    @TaskAction
    fun build() {
        execOps.exec {
            workingDir(workspace)
            commandLine(
                "cargo", "build", "--locked", "--lib", "--package", "curiosa-android",
                "--features", "made-up", "--target-dir", "target/host",
            )
        }
    }
}

/** Compiles the plugins into `plugins/`. */
@UntrackedTask(because = "Cargo decides what is out of date")
abstract class BuildPlugins : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    /** The names of the packages, and of what they become. */
    @get:Input abstract val plugins: MapProperty<String, String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations
    @get:Inject abstract val files: FileSystemOperations

    @TaskAction
    fun build() {
        val target = "wasm32-unknown-unknown"
        execOps.exec {
            workingDir(workspace)
            commandLine("cargo", "build", "--locked", "--lib", "--profile", "plugin", "--target", target)
            args(plugins.get().keys.flatMap { listOf("--package", it) })
        }
        files.sync {
            for (name in plugins.get().values) {
                from(workspace.file("target/$target/plugin/$name.wasm")) { into("plugins") }
            }
            into(outputDir)
        }
    }
}

/** Lists the licenses of the Rust crates and the rest that Gradle doesn't know about. */
@CacheableTask
abstract class ListLicenses : DefaultTask() {
    @get:Internal abstract val workspace: DirectoryProperty
    /** What the list depends on. */
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection
    @get:OutputDirectory abstract val outputDir: DirectoryProperty
    @get:Inject abstract val execOps: ExecOperations

    @TaskAction
    fun list() {
        execOps.exec {
            workingDir(workspace)
            commandLine("./licenses.sh", "android", outputDir.file("raw/rust_libraries.json").get().asFile)
        }
    }
}

/** Makes the videos of the made-up sites with FFmpeg, in `videos/`. */
@CacheableTask
abstract class MakeVideos : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val script: RegularFileProperty
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val pictures: DirectoryProperty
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
    val makeVideos = tasks.register<MakeVideos>("makeVideos") {
        script = root.file("videos.sh")
        pictures = root.dir("../crates/curiosa-made-up/pictures")
    }
    val listLicenses = tasks.register<ListLicenses>("listLicenses") {
        workspace = root.dir("..")
        sources.from(
            root.files("../licenses.sh", "../deny.toml", "../Cargo.toml", "../Cargo.lock"),
            root.dir("..").asFileTree.matching { include("crates/*/Cargo.toml", "plugins/*/Cargo.toml") },
            root.files("../crates/curiosa/fonts", "../crates/curiosa/icons/LICENSE", "../flatpak/LGPL-2.1.txt"),
        )
    }
    val buildHostCore = tasks.register<BuildHostCore>("buildHostCore") { workspace = root.dir("..") }
    tasks.withType<Test>().configureEach {
        dependsOn(buildHostCore)
        val library = root.file("../target/host/debug/libcuriosa_android.so").asFile
        systemProperty("uniffi.component.curiosa_android.libraryOverride", library.path)
        inputs.file(library)
    }

    // The release and the trial have the same core and plugins.
    fun tasksFor(kind: String, features: String, plugins: Map<String, String>): (Variant) -> Unit {
        val buildCore = tasks.register<BuildCore>("build${kind}Core") {
            workspace = root.dir("..")
            abi = targetAbi
            this.features = features
        }
        val bindings = tasks.register<GenerateBindings>("generate${kind}Bindings") {
            workspace = root.dir("..")
            libraries = buildCore.flatMap { it.outputDir }
            abi = targetAbi
            configuration.from(
                root.file("../Cargo.lock"),
                root.file("../crates/curiosa-android/uniffi.toml"),
            )
        }
        val buildPlugins = tasks.register<BuildPlugins>("build${kind}Plugins") {
            workspace = root.dir("..")
            this.plugins = plugins
        }
        return { variant ->
            requireNotNull(variant.sources.jniLibs)
                .addGeneratedSourceDirectory(buildCore, BuildCore::outputDir)
            requireNotNull(variant.sources.kotlin)
                .addGeneratedSourceDirectory(bindings, GenerateBindings::outputDir)
            requireNotNull(variant.sources.assets)
                .addGeneratedSourceDirectory(buildPlugins, BuildPlugins::outputDir)
        }
    }
    val real = listOf("lewdex", "pornhub", "redgifs", "xhamster", "xvideos").associateBy { "plugin-$it" }
    val addReal = tasksFor("Real", "", real)
    val addSample = tasksFor("Sample", "made-up", mapOf("test-plugin" to "test_plugin"))
    // Cargo builds both to the same place, from where they are copied.
    tasks.named("buildSampleCore") { mustRunAfter("buildRealCore") }

    onVariants { variant ->
        requireNotNull(variant.sources.res)
            .addGeneratedSourceDirectory(listLicenses, ListLicenses::outputDir)
        if (variant.buildType == "sample") {
            addSample(variant)
            requireNotNull(variant.sources.assets)
                .addGeneratedSourceDirectory(makeVideos, MakeVideos::outputDir)
        } else {
            addReal(variant)
        }
    }
}
