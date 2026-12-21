import QtQuick

QtObject {
    function env(name) {
        return name === "HOME" ? "/tmp" : ""
    }
}
