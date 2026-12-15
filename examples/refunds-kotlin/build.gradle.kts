// Reference Kotlin implementation of the refunds example, tested by tai's
// generated Gherkin scenarios (Cucumber-JVM) and property tests (kotest).
plugins {
    kotlin("jvm") version "2.5.0"
}

repositories {
    mavenCentral()
}

kotlin {
    jvmToolchain(21)
    sourceSets {
        // The business code stays in src/main/kotlin (tai's `paths.source`:
        // src). tests/ holds the adapter (TaiAdapter.kt) and tests/spec/ the
        // generated, locked tests.
        test { kotlin.srcDir("tests") }
    }
}

// Test dependencies of the generated tests (tests/spec/), pinned.
dependencies {
    testImplementation(platform("org.junit:junit-bom:6.1.3"))
    testImplementation(platform("io.cucumber:cucumber-bom:8.1.0"))
    testImplementation("io.cucumber:cucumber-java")
    testImplementation("io.cucumber:cucumber-junit-platform-engine")
    testImplementation("org.junit.platform:junit-platform-suite")
    testImplementation("org.junit.jupiter:junit-jupiter")
    testImplementation("io.kotest:kotest-property:6.2.7")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.test {
    useJUnitPlatform()
    testLogging {
        events("passed", "failed", "skipped")
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
}
