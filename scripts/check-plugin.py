#!/usr/bin/env python3
"""Validate the DMS plugin manifest, qmldir, stubs, and Makefile install list."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLUGIN_DIR = ROOT / "dms-plugin"
STUB_DIR = ROOT / "tests" / "qml" / "stubs"
MAKEFILE = ROOT / "Makefile"

ALLOWED_TYPES = {"widget", "daemon", "launcher", "desktop", "dash", "dashCard", "composite"}
ALLOWED_PERMISSIONS = {"settings_read", "settings_write", "process", "network"}
ID_RE = re.compile(r"^[a-zA-Z][a-zA-Z0-9]*$")
SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?(\+[a-zA-Z0-9.-]+)?$")
DMS_VERSION_RE = re.compile(r"^(>=?|<=?|=|>|<)\d+\.\d+\.\d+$")
QML_IMPORT_RE = re.compile(r"^\s*import\s+([A-Za-z_][\w.]*)")

errors: list[str] = []


def check(condition: bool, message: str) -> None:
    if not condition:
        errors.append(message)


def plugin_runtime_files() -> set[str]:
    files = {"plugin.json", "qmldir"}
    files.update(p.name for p in PLUGIN_DIR.glob("*.qml"))
    return files


def check_manifest() -> None:
    path = PLUGIN_DIR / "plugin.json"
    check(path.exists(), "dms-plugin/plugin.json exists")
    if not path.exists():
        return
    try:
        manifest = json.loads(path.read_text())
    except json.JSONDecodeError as exc:
        errors.append(f"plugin.json is valid JSON: {exc}")
        return

    required = ["id", "name", "description", "version", "author", "type", "capabilities", "component"]
    for key in required:
        check(bool(manifest.get(key)), f"plugin.json has non-empty '{key}'")

    plugin_id = manifest.get("id", "")
    check(bool(ID_RE.match(plugin_id)), f"plugin.json id '{plugin_id}' is camelCase")

    version = manifest.get("version", "")
    check(bool(SEMVER_RE.match(version)), f"plugin.json version '{version}' is semver")

    plugin_type = manifest.get("type", "")
    check(plugin_type in ALLOWED_TYPES, f"plugin.json type '{plugin_type}' is allowed")

    capabilities = manifest.get("capabilities", [])
    check(
        isinstance(capabilities, list)
        and bool(capabilities)
        and all(isinstance(c, str) and c for c in capabilities),
        "plugin.json capabilities is a non-empty list of strings",
    )

    permissions = manifest.get("permissions", [])
    check(
        isinstance(permissions, list) and set(permissions).issubset(ALLOWED_PERMISSIONS),
        f"plugin.json permissions are a subset of {sorted(ALLOWED_PERMISSIONS)}",
    )

    requires_dms = manifest.get("requires_dms")
    if requires_dms is not None:
        check(
            isinstance(requires_dms, str) and bool(DMS_VERSION_RE.match(requires_dms)),
            f"plugin.json requires_dms '{requires_dms}' has valid format",
        )

    for key in ("component", "settings"):
        value = manifest.get(key)
        if value is None:
            continue
        check(
            isinstance(value, str) and value.startswith("./") and value.endswith(".qml"),
            f"plugin.json {key} '{value}' is a ./.qml path",
        )
        if isinstance(value, str) and value.startswith("./"):
            check((PLUGIN_DIR / value[2:]).is_file(), f"plugin.json {key} file exists: {value}")

    dependencies = manifest.get("dependencies", [])
    check(
        isinstance(dependencies, list) and all(isinstance(d, str) for d in dependencies),
        "plugin.json dependencies is a list of strings",
    )
    check("tsm" in dependencies, "plugin.json dependencies includes tsm")


def check_qmldir() -> None:
    path = PLUGIN_DIR / "qmldir"
    check(path.exists(), "dms-plugin/qmldir exists")
    if not path.exists():
        return
    lines = [line.strip() for line in path.read_text().splitlines() if line.strip() and not line.startswith("#")]
    singleton_names: set[str] = set()
    for line in lines:
        parts = line.split()
        check(len(parts) >= 4, f"qmldir entry is valid: {line}")
        if len(parts) < 4:
            continue
        if parts[0] == "singleton":
            kind, name, _version, file = parts[0], parts[1], parts[2], parts[3]
            singleton_names.add(name)
        elif parts[0] != "singleton" and len(parts) >= 3:
            kind, name, file = parts[0], parts[1], parts[-1]
        else:
            continue
        target = PLUGIN_DIR / file
        check(target.is_file(), f"qmldir file exists: {file}")
        if kind == "singleton" and target.is_file():
            check(
                "pragma Singleton" in target.read_text(),
                f"qmldir singleton {name} file has 'pragma Singleton'",
            )
    check("TsmClient" in singleton_names, "qmldir registers TsmClient as singleton")


def qml_files() -> list[Path]:
    return sorted(PLUGIN_DIR.glob("*.qml"))


def check_imports_and_stubs() -> None:
    for path in qml_files():
        text = path.read_text()
        for line in text.splitlines():
            match = QML_IMPORT_RE.match(line)
            if not match:
                continue
            module = match.group(1)
            if module.startswith("qs.") or module == "Quickshell" or module.startswith("Quickshell."):
                stub = STUB_DIR / module.replace(".", "/")
                check(
                    (stub / "qmldir").is_file(),
                    f"{path.name}: stub module exists for import '{module}' at {stub.relative_to(ROOT)}",
                )

    widget = PLUGIN_DIR / "SessionWidget.qml"
    if widget.is_file():
        text = widget.read_text()
        for expected in ('import "."', "import qs.DCommon.Widgets", "import qs.Modules.Plugins"):
            check(expected in text, f"SessionWidget.qml imports {expected}")


def check_makefile_install() -> None:
    runtime = plugin_runtime_files()
    text = MAKEFILE.read_text() if MAKEFILE.exists() else ""
    install_lines = [line for line in text.splitlines() if "install -m644" in line and "dms-plugin/" in line]
    check(bool(install_lines), "Makefile has a dms-plugin install line")
    for line in install_lines:
        listed = set(re.findall(r"dms-plugin/([A-Za-z0-9_.-]+)", line))
        missing = runtime - listed
        extra = listed - runtime
        check(not missing, f"Makefile install line includes plugin files: missing {sorted(missing)}")
        check(not extra, f"Makefile install line references existing plugin files only: extra {sorted(extra)}")
    check("install-plugin:" in text, "Makefile has install-plugin target")


def main() -> int:
    check_manifest()
    check_qmldir()
    check_imports_and_stubs()
    check_makefile_install()

    if errors:
        print("Plugin check failed:", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(f"Plugin check OK: {len(qml_files())} QML files, {len(plugin_runtime_files())} runtime files")
    return 0


if __name__ == "__main__":
    sys.exit(main())
