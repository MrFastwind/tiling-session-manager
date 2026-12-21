PREFIX ?= $(HOME)/.local
BIN_DIR ?= $(PREFIX)/bin
DMS_PLUGIN_DIR ?= $(HOME)/.config/DankMaterialShell/plugins/tilingSessionManager
DMS_PLUGIN_ID ?= tilingSessionManager

.PHONY: build test lint install install-plugin refresh uninstall clean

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
	install -m644 dms-plugin/plugin.json dms-plugin/qmldir dms-plugin/TsmClient.qml dms-plugin/SessionWidget.qml dms-plugin/SessionSettings.qml $(DMS_PLUGIN_DIR)/
	$(MAKE) refresh

install-plugin:
	install -d $(DMS_PLUGIN_DIR)
	install -m644 dms-plugin/plugin.json dms-plugin/qmldir dms-plugin/TsmClient.qml dms-plugin/SessionWidget.qml dms-plugin/SessionSettings.qml $(DMS_PLUGIN_DIR)/
	$(MAKE) refresh

refresh:
	@if dms ipc call plugin-scan list 2>/dev/null | grep -q '^$(DMS_PLUGIN_ID)[[:space:]]'; then \
		dms ipc call plugin-scan rescan $(DMS_PLUGIN_ID); \
	else \
		echo "DMS not running or plugin not registered; skipping refresh"; \
	fi

uninstall:
	rm -f $(BIN_DIR)/tsm
	rm -rf $(DMS_PLUGIN_DIR)

clean:
	cargo clean
