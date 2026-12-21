#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

find_tool() {
    local name="$1" path
    if path="$(command -v "$name" 2>/dev/null)"; then
        echo "$path"
        return 0
    fi
    for candidate in "/usr/lib/qt6/bin/$name" "/usr/lib/x86_64-linux-gnu/qt6/bin/$name"; do
        if [ -x "$candidate" ]; then
            echo "$candidate"
            return 0
        fi
    done
    return 1
}

QMLLINT="$(find_tool qmllint)" || {
    echo "error: qmllint not found (install qt6-declarative-dev-tools)" >&2
    exit 1
}
QMLFORMAT="$(find_tool qmlformat || true)"

files=(
    "$ROOT/dms-plugin/TsmClient.qml"
    "$ROOT/dms-plugin/SessionWidget.qml"
    "$ROOT/dms-plugin/SessionSettings.qml"
)

echo "Using $QMLLINT"
"$QMLLINT" -I "$ROOT/tests/qml/stubs" "${files[@]}"

if [ -n "$QMLFORMAT" ]; then
    echo "Using $QMLFORMAT"
    for file in "${files[@]}"; do
        if ! "$QMLFORMAT" "$file" >/dev/null 2>&1; then
            echo "error: qmlformat failed to parse $file" >&2
            exit 1
        fi
    done
fi

echo "Plugin QML lint OK"
