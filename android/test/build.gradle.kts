// Uses the finished app from outside, like a person. It runs in a process of its own, because R8 leaves too
// little of the libraries in the app for tests inside it.
plugins { alias(libs.plugins.android.test) }

android {
    namespace = "io.github.ladysharkyshark.curiosa.test"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    buildToolsVersion = "37.0.0"

    defaultConfig {
        minSdk = 37
        targetSdk = 37
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes { create("sample") { signingConfig = signingConfigs.getByName("debug") } }

    targetProjectPath = ":app"
    experimentalProperties["android.experimental.self-instrumenting"] = true
}

androidComponents { beforeVariants { it.enable = it.buildType == "sample" } }

dependencies {
    implementation(libs.androidx.test.ext.junit)
    implementation(libs.androidx.test.runner)
    implementation(libs.androidx.test.uiautomator)
}
