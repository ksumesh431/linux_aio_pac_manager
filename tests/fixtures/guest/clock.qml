import QtQuick 2.15
import QtQuick.Window 2.15
import QtQuick.Controls 2.15

Window {
    width: 420
    height: 220
    visible: true
    title: "AIO Qt Fixture"

    Column {
        anchors.centerIn: parent
        spacing: 16

        Label {
            text: "AIO Qt fixture window"
            font.pixelSize: 20
        }

        Button {
            text: "Open file…"
            onClicked: Qt.quit()
        }
    }
}
