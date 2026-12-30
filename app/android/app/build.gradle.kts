import java.util.Properties

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

val keystorePropsFile = rootProject.file("key.properties")
val keystoreProps = Properties()
val hasReleaseSigning = keystorePropsFile.isFile
if (hasReleaseSigning) {
    keystorePropsFile.inputStream().use { keystoreProps.load(it) }
}
val requireReleaseSigning =
    System.getenv("GRATER_REQUIRE_RELEASE_SIGNING").equals("true", ignoreCase = true)
val externalSigning =
    System.getenv("GRATER_EXTERNAL_SIGNING").equals("true", ignoreCase = true)

fun requireKeystoreProp(name: String): String =
    keystoreProps.getProperty(name)?.takeIf { it.isNotBlank() }
        ?: throw GradleException("Missing or blank '$name' in ${keystorePropsFile.path}")

android {
    namespace = "com.grater.grater"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = "28.2.13676358"

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "com.grater.grater"
        // You can update the following values to match your application needs.
        // For more information, see: https://flutter.dev/to/review-gradle-config.
        minSdk = flutter.minSdkVersion
        targetSdk = flutter.targetSdkVersion
        // Uses the version code from pubspec.yaml. When using split APKs, 1000 * ABI_VERSION
        // is added automatically by Flutter. (https://developer.android.com/studio/build/configure-apk-splits#configure-APK-versions)
        // You can force using the value of versionCode by specifying the `-P force-version-code-ignoring-abi=true`
        // flag during build.
        versionCode = flutter.versionCode
        versionName = flutter.versionName
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    signingConfigs {
        if (!externalSigning && hasReleaseSigning) {
            val storePath = requireKeystoreProp("storeFile")
            val resolvedStore = rootProject.file(storePath)
            if (!resolvedStore.isFile) {
                throw GradleException("Keystore file not found: ${resolvedStore.path}")
            }
            create("release") {
                storeFile = resolvedStore
                storePassword = requireKeystoreProp("storePassword")
                keyAlias = requireKeystoreProp("keyAlias")
                keyPassword = requireKeystoreProp("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            if (externalSigning) {
                // Emits app-release-unsigned.apk for tools/sign_apk_pqc.sh (APK v3.2 hybrid PQC).
                signingConfig = null
            } else if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            } else if (requireReleaseSigning) {
                signingConfig = null
            } else {
                // Local dev sideloading falls back to ~/.android/debug.keystore.
                signingConfig = signingConfigs.getByName("debug")
            }
        }
    }

    androidResources {
        // Keep assets.bin uncompressed so Rust reads WebP crops via zero-copy pread from the APK.
        noCompress += listOf("bin")
        localeFilters += listOf("en")
    }

    packaging {
        jniLibs {
            // Transitive plugin libs (jni, androidx.datastore) ignore ndk.abiFilters
            // in AGP 9.3; exclude non-arm64 ABIs so Android never picks an ABI
            // missing libflutter.so / libgate_ffi.so.
            excludes += listOf(
                "lib/armeabi-v7a/**",
                "lib/x86/**",
                "lib/x86_64/**",
            )
        }
        resources {
            excludes += listOf(
                "META-INF/androidx/**/LICENSE.txt",
            )
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}

if (requireReleaseSigning && !externalSigning && !hasReleaseSigning) {
    gradle.taskGraph.whenReady {
        val buildsRelease = allTasks.any { task ->
            task.project == project &&
                task.name.contains("Release") &&
                (
                    task.name.startsWith("assemble") ||
                        task.name.startsWith("bundle") ||
                        task.name.startsWith("package")
                )
        }
        if (buildsRelease) {
            throw GradleException(
                "GRATER_REQUIRE_RELEASE_SIGNING=true but ${keystorePropsFile.path} is missing",
            )
        }
    }
}
