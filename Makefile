PREFIX ?= $(HOME)/.local
BIN_DIR ?= $(PREFIX)/bin
DMS_PLUGIN_DIR ?= $(HOME)/.config/DankMaterialShell/plugins/tilingSessionManager

.PHONY: build test lint install uninstall clean

build:
	cargo build --release

test:
	cargo test

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

install: build
	install -Dm755 target/release/tsm $(BIN_DIR)/tsm
	install -d $(DMS_PLUGIN_DIR)
	install -m644 dms-plugin/plugin.json dms-plugin/SessionWidget.qml dms-plugin/SessionSettings.qml $(DMS_PLUGIN_DIR)/

uninstall:
	rm -f $(BIN_DIR)/tsm
	rm -rf $(DMS_PLUGIN_DIR)

clean:
	cargo clean
