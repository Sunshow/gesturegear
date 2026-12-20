BINARY := gesturegear
INSTALL_DIR := $(HOME)/.local/bin
TARGET_DIR := $(shell cargo metadata --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
ifeq ($(TARGET_DIR),)
TARGET_DIR := target
endif

.PHONY: build test install clean run

build:
	cargo build --release

test:
	cargo test

install: build
	mkdir -p $(INSTALL_DIR)
	install -m 755 "$(TARGET_DIR)/release/$(BINARY)" "$(INSTALL_DIR)/$(BINARY)"
	@echo "Installed to $(INSTALL_DIR)/$(BINARY)"

run: build
	"$(TARGET_DIR)/release/$(BINARY)"

clean:
	cargo clean
