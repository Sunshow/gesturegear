BINARY := gesturegear
APP_NAME := GestureGear
VERSION ?= $(shell sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
CLEAN_VERSION := $(patsubst v%,%,$(VERSION))
UNAME_S := $(shell uname -s)
HOST_ARCH := $(shell uname -m)
INSTALL_DIR := $(HOME)/.local/bin
TARGET_DIR := $(shell cargo metadata --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
ifeq ($(TARGET_DIR),)
TARGET_DIR := target
endif
APP_BUNDLE := $(TARGET_DIR)/release/$(APP_NAME).app
CODESIGN_IDENTITY ?=
NOTARY_PROFILE ?=
CARGO_ARGS ?=

.PHONY: build test install app install-app dmg dmg-all dmg-universal run run-app clean

build:
	cargo $(CARGO_ARGS) build --release

test:
	cargo $(CARGO_ARGS) test
ifeq ($(UNAME_S),Darwin)
	clang -fobjc-arc -Wno-deprecated-declarations -framework AppKit -framework Carbon -framework ApplicationServices \
		-framework QuartzCore -framework CoreGraphics -framework Foundation -framework ServiceManagement \
		macos/test_direct_touch.m \
		-o "$(TARGET_DIR)/test_direct_touch"
	"$(TARGET_DIR)/test_direct_touch"
endif

install: build
	mkdir -p $(INSTALL_DIR)
	install -m 755 "$(TARGET_DIR)/release/$(BINARY)" "$(INSTALL_DIR)/$(BINARY)"
	@echo "Installed CLI binary to $(INSTALL_DIR)/$(BINARY)"

app: build
ifeq ($(UNAME_S),Darwin)
	@rm -rf "$(APP_BUNDLE)"
	@mkdir -p "$(APP_BUNDLE)/Contents/MacOS" "$(APP_BUNDLE)/Contents/Resources"
	@cp "$(TARGET_DIR)/release/$(BINARY)" "$(APP_BUNDLE)/Contents/MacOS/$(BINARY)"
	@cp macos/Info.plist "$(APP_BUNDLE)/Contents/Info.plist"
	@/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $(CLEAN_VERSION)" "$(APP_BUNDLE)/Contents/Info.plist"
	@/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $(CLEAN_VERSION)" "$(APP_BUNDLE)/Contents/Info.plist"
	@if [ -f docs/images/logo.png ]; then \
		ICONSET_DIR="$$(mktemp -d)/AppIcon.iconset"; \
		mkdir -p "$$ICONSET_DIR"; \
		sips -z 16 16     docs/images/logo.png --out "$$ICONSET_DIR/icon_16x16.png" >/dev/null 2>&1; \
		sips -z 32 32     docs/images/logo.png --out "$$ICONSET_DIR/icon_16x16@2x.png" >/dev/null 2>&1; \
		sips -z 32 32     docs/images/logo.png --out "$$ICONSET_DIR/icon_32x32.png" >/dev/null 2>&1; \
		sips -z 64 64     docs/images/logo.png --out "$$ICONSET_DIR/icon_32x32@2x.png" >/dev/null 2>&1; \
		sips -z 128 128   docs/images/logo.png --out "$$ICONSET_DIR/icon_128x128.png" >/dev/null 2>&1; \
		sips -z 256 256   docs/images/logo.png --out "$$ICONSET_DIR/icon_128x128@2x.png" >/dev/null 2>&1; \
		sips -z 256 256   docs/images/logo.png --out "$$ICONSET_DIR/icon_256x256.png" >/dev/null 2>&1; \
		sips -z 512 512   docs/images/logo.png --out "$$ICONSET_DIR/icon_256x256@2x.png" >/dev/null 2>&1; \
		sips -z 512 512   docs/images/logo.png --out "$$ICONSET_DIR/icon_512x512.png" >/dev/null 2>&1; \
		sips -z 1024 1024 docs/images/logo.png --out "$$ICONSET_DIR/icon_512x512@2x.png" >/dev/null 2>&1; \
		iconutil -c icns "$$ICONSET_DIR" -o "$(APP_BUNDLE)/Contents/Resources/AppIcon.icns" >/dev/null 2>&1 || true; \
		rm -rf "$$(dirname "$$ICONSET_DIR")"; \
	fi
	@CODESIGN_IDENTITY="$(CODESIGN_IDENTITY)" bash macos/sign_app.sh "$(APP_BUNDLE)"
	@echo "Built macOS app bundle at $(APP_BUNDLE)"
else
	@echo "make app is only supported on macOS (Darwin)"
	@exit 1
endif

install-app: app
	@rm -rf "/Applications/$(APP_NAME).app"
	@cp -R "$(APP_BUNDLE)" "/Applications/$(APP_NAME).app"
	@echo "Installed to /Applications/$(APP_NAME).app"

dmg:
	CODESIGN_IDENTITY="$(CODESIGN_IDENTITY)" NOTARY_PROFILE="$(NOTARY_PROFILE)" \
		bash macos/package_dmg.sh "$(HOST_ARCH)" "$(CLEAN_VERSION)"

dmg-all:
	CODESIGN_IDENTITY="$(CODESIGN_IDENTITY)" NOTARY_PROFILE="$(NOTARY_PROFILE)" \
		bash macos/package_dmg.sh arm64 "$(CLEAN_VERSION)"
	CODESIGN_IDENTITY="$(CODESIGN_IDENTITY)" NOTARY_PROFILE="$(NOTARY_PROFILE)" \
		bash macos/package_dmg.sh x64 "$(CLEAN_VERSION)"
	cd dist && shasum -a 256 GestureGear_$(CLEAN_VERSION)_darwin_*.dmg > checksums.txt
	@cat dist/checksums.txt

dmg-universal:
	CODESIGN_IDENTITY="$(CODESIGN_IDENTITY)" NOTARY_PROFILE="$(NOTARY_PROFILE)" \
		bash macos/package_dmg.sh universal "$(CLEAN_VERSION)"

run: build
	"$(TARGET_DIR)/release/$(BINARY)"

run-app: app
	open "$(APP_BUNDLE)"

clean:
	cargo clean
	rm -rf dist
