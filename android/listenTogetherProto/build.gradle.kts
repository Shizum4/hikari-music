import org.gradle.jvm.tasks.Jar

plugins {
    `java-library`
    alias(libs.plugins.protobuf)
}

val jdkVendor =
    if (System.getProperty("os.name").startsWith("Windows") && System.getProperty("os.arch") == "aarch64") {
        JvmVendorSpec.MICROSOFT
    } else {
        JvmVendorSpec.ADOPTIUM
    }

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(25)
        vendor = jdkVendor
    }
}

tasks.withType<JavaCompile>().configureEach {
    options.release.set(21)
}

dependencies {
    api(libs.protobuf.javalite)
}

sourceSets {
    named("main") {
        proto {
            srcDir(rootProject.file("proto"))
        }
    }
}

protobuf {
    protoc {
        val classifier = if (jdkVendor == JvmVendorSpec.MICROSOFT) ":windows-x86_64@exe" else ""
        artifact = "com.google.protobuf:protoc:${libs.versions.protobufJava.get()}$classifier"
    }
    generateProtoTasks {
        all().configureEach {
            builtins {
                named("java") { option("lite") }
            }
        }
    }
}

tasks.named<Jar>("jar") {
    exclude("**/*.proto")
}
