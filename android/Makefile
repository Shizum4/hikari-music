.DEFAULT_GOAL := help

.PHONY: help
help:
	@echo "Available targets:"
	@echo "  deps                  Install Java and Android SDK"
	@echo "  android-debug         Assemble Android debug APK"
	@echo "  android-debug-clean   Clean and assemble Android debug APK"
	@echo "  android-release       Assemble Android release APK"
	@echo "  android-release-clean Clean and assemble Android release APK"
	@echo "  test                  Run all unit tests"
	@echo "  lint                  Run ktlint checks"
	@echo "  format                Format Kotlin with ktlint"
	@echo "  clean                 Clean build outputs"

.PHONY: deps
deps:
	./scripts/deps.sh

.PHONY: android-debug android-debug-clean android-release android-release-clean
android-debug:
	./gradlew :androidApp:assembleDebug

android-debug-clean:
	./gradlew clean :androidApp:assembleDebug

android-release:
	./gradlew :androidApp:assembleRelease

android-release-clean:
	./gradlew clean :androidApp:assembleRelease

.PHONY: test lint format
test:
	./gradlew test

lint:
	./gradlew ktlintCheck

format:
	./gradlew ktlintFormat

.PHONY: clean
clean:
	./gradlew clean
