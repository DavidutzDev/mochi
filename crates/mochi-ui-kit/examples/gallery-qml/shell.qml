// The QML side of the kit's gallery (../gallery.rs): the same controls in
// the same places, drawn by the original components in
// crates/mochi-core/qml/island. gallery.sh links that folder in as
// `island` and adds three copies with one line changed: BarG and SpanG
// take any item as their island, and SymbolDrawn draws without the font.
import QtQuick
import Quickshell
import Quickshell.Wayland
import qs.island

ShellRoot {
    PanelWindow {
        id: window

        screen: Quickshell.screens.find(s => s.name === "HEADLESS-1") ?? Quickshell.screens[0]
        anchors.top: true
        anchors.left: true
        margins.top: 20
        margins.left: 20
        implicitWidth: 1560
        implicitHeight: 860
        exclusionMode: ExclusionMode.Ignore
        WlrLayershell.namespace: "mochi-gallery"
        color: "#101012"

        property real started: Date.now()
        property real now: 0
        Timer {
            interval: 33
            running: true
            repeat: true
            onTriggered: window.now = Date.now() - window.started
        }
        // A flash every two seconds.
        Timer {
            interval: 2000
            running: true
            repeat: true
            onTriggered: flashing.flash()
        }

        Symbol {
            id: probe
            name: ""
            visible: false
        }
        readonly property var names: Object.keys(probe.icons)

        component Label: Text {
            font.pixelSize: 11
            font.weight: Font.Medium
            font.family: Theme.fontFamily
            color: Theme.muted
        }

        component Card: Rectangle {
            id: card
            default property alias content: inner.data
            property real cardWidth: 0
            width: cardWidth > 0 ? cardWidth : inner.implicitWidth + 32
            height: inner.implicitHeight + 32
            radius: 20
            color: Theme.surface

            Column {
                id: inner
                x: 16
                y: 16
                spacing: 12
                width: card.cardWidth > 0 ? card.cardWidth - 32 : implicitWidth
            }
        }

        component IslandBox: Item {
            property real radius: 20
            property bool shown: true
        }

        Row {
            x: 16
            y: 16
            spacing: 12

            Column {
                spacing: 12

                Card {
                    cardWidth: 600
                    Label { text: "Symbols: font, filled, drawn" }
                    Flow {
                        width: parent.width
                        spacing: 6
                        Repeater {
                            model: window.names
                            Symbol { required property string modelData; name: modelData; size: 22; filled: false }
                        }
                    }
                    Flow {
                        width: parent.width
                        spacing: 6
                        Repeater {
                            model: window.names
                            Symbol { required property string modelData; name: modelData; size: 22; filled: true }
                        }
                    }
                    Flow {
                        width: parent.width
                        spacing: 6
                        Repeater {
                            model: window.names
                            SymbolDrawn { required property string modelData; name: modelData; size: 22 }
                        }
                    }
                    Label { text: "Material names and theme icons" }
                    Row {
                        spacing: 6
                        Repeater {
                            model: ["timer", "wb_sunny", "rocket_launch", "firefox", "utilities-terminal", "org.gnome.Nautilus"]
                            Symbol { required property string modelData; name: modelData; size: 32 }
                        }
                    }
                }

                Card {
                    cardWidth: 600
                    Label { text: "Expressive shapes" }
                    Row {
                        spacing: 12
                        Repeater {
                            model: ["circle", "pentagon", "cookie", "clover", "burst", "hexagon", "octagon", "squircle", "pill"]
                            ExpressiveShape {
                                required property string modelData
                                shape: modelData
                                size: 48
                                Text {
                                    anchors.centerIn: parent
                                    text: "17"
                                    font.pixelSize: 15
                                    font.weight: Font.DemiBold
                                    font.family: Theme.fontFamily
                                    color: "black"
                                }
                            }
                        }
                    }
                    Row {
                        spacing: 12
                        ExpressiveShape { shape: "cookie"; size: 52; angle: 20 }
                        ExpressiveShape { shape: "burst"; size: 52; lobes: 8 }
                        ExpressiveShape { shape: "pill"; width: 120; height: 52; color: Theme.raised }
                    }
                }

                Card {
                    cardWidth: 600
                    Label { text: "Island shapes: floating, notch, corner, bottom" }
                    Row {
                        x: 10
                        spacing: 20
                        Repeater {
                            model: [[0, 0, false], [1, 0, false], [1, 1, false], [1, 0, true]]
                            IslandShape {
                                required property var modelData
                                width: 110
                                height: 34
                                radius: 17
                                attached: modelData[0]
                                sideAttached: modelData[1]
                                flipY: modelData[2]
                                earRadius: 10
                                color: "black"
                                border: Qt.alpha(Theme.foreground, 0.3)
                            }
                        }
                    }
                }
            }

            Column {
                spacing: 12

                Card {
                    cardWidth: 420
                    Label { text: "WavyProgress: playing, paused, still" }
                    WavyProgress { width: parent.width; value: 0.3; playing: true }
                    WavyProgress { width: parent.width; value: 0.6 }
                    WavyProgress { width: parent.width; value: 0.45; playing: true; interactive: false; thickness: 6; fill: Theme.accent }
                    Label { text: "WavyRing" }
                    Row {
                        spacing: 12
                        WavyRing { value: 0 }
                        WavyRing { value: 0.35 }
                        WavyRing {
                            value: 0.75
                            size: 64
                            Text { anchors.centerIn: parent; text: "75%"; color: Theme.foreground; font.pixelSize: 13; font.weight: Font.DemiBold; font.family: Theme.fontFamily }
                        }
                        WavyRing { value: 1 }
                        WavyRing { value: 0.6; wavy: false; color: Theme.foreground }
                    }
                }

                // EdgeLight anchors to its parent: not in a Column.
                Rectangle {
                    width: 420
                    height: edgeColumn.implicitHeight + 32
                    radius: 20
                    color: Theme.surface
                    EdgeLight { working: true }
                    Column {
                        id: edgeColumn
                        x: 16
                        y: 16
                        width: parent.width - 32
                        spacing: 12
                        Label { text: "EdgeLight: working, and a flash below" }
                        Rectangle {
                            width: parent.width
                            height: 40
                            radius: 20
                            color: Theme.raised
                            Item {
                                anchors.fill: parent
                                EdgeLight { id: flashing }
                            }
                        }
                    }
                }

                Card {
                    cardWidth: 420
                    Label { text: "Rich text" }
                    Text {
                        width: parent.width
                        wrapMode: Text.Wrap
                        textFormat: Text.StyledText
                        text: "<b>Ada</b> sent <i>the notes</i> &amp; a <a href=\"https://example.org\">link</a>.<br>Second line, <s>struck</s> and <u>underlined</u>."
                        color: Theme.muted
                        linkColor: Theme.accent
                        font.pixelSize: 13
                        font.family: Theme.fontFamily
                    }
                    Label { text: "Gradients: hues, and a fade" }
                    Rectangle {
                        width: parent.width
                        height: 16
                        radius: 8
                        gradient: Gradient {
                            orientation: Gradient.Horizontal
                            GradientStop { position: 0.0; color: "#ff0000" }
                            GradientStop { position: 0.167; color: "#ffff00" }
                            GradientStop { position: 0.333; color: "#00ff00" }
                            GradientStop { position: 0.5; color: "#00ffff" }
                            GradientStop { position: 0.667; color: "#0000ff" }
                            GradientStop { position: 0.833; color: "#ff00ff" }
                            GradientStop { position: 1.0; color: "#ff0000" }
                        }
                    }
                    Rectangle {
                        width: parent.width
                        height: 16
                        gradient: Gradient {
                            orientation: Gradient.Horizontal
                            GradientStop { position: 0; color: Theme.accent }
                            GradientStop { position: 1; color: Qt.alpha(Theme.accent, 0) }
                        }
                    }
                }

                Card {
                    cardWidth: 420
                    Label { text: "Bar and Span" }
                    Rectangle {
                        width: 388
                        height: 80
                        color: "#303446"
                        IslandBox { id: barIsland; x: 140; y: 0; width: 120; height: 70 }
                        BarG { anchors.fill: parent; island: barIsland }
                    }
                    Rectangle {
                        width: 388
                        height: 90
                        color: "#303446"
                        IslandBox { id: spanIsland; x: 140; y: 6; width: 120; height: 70 }
                        SpanG { anchors.fill: parent; start: 40; end: 350; stripNear: 6; island: spanIsland }
                    }
                }
            }

            Column {
                spacing: 12

                Card {
                    cardWidth: 260
                    Label { text: "Scroll area with soft edges" }
                    Flickable {
                        id: list
                        width: parent.width
                        height: 150
                        contentHeight: rows.implicitHeight
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        contentY: 110
                        Column {
                            id: rows
                            width: parent.width
                            spacing: 4
                            Repeater {
                                model: 20
                                Rectangle {
                                    required property int index
                                    width: rows.width
                                    height: 28
                                    radius: 8
                                    color: Theme.raised
                                    Text {
                                        x: 10
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: `Row ${parent.index + 1}`
                                        color: Theme.foreground
                                        font.pixelSize: 13
                                        font.family: Theme.fontFamily
                                    }
                                }
                            }
                        }
                        WheelScroll { view: list }
                        ScrollFade { view: list; color: Theme.surface }
                    }
                }

                Card {
                    Label { text: "RollingText, StackedTime, ClockTime" }
                    Row {
                        spacing: 12
                        RollingText { text: "42%"; pixelSize: 20 }
                        RollingText { text: "09:41"; pixelSize: 20 }
                    }
                    Row {
                        spacing: 12
                        Rectangle {
                            width: 64
                            height: 96
                            color: Theme.raised
                            StackedTime { anchors.fill: parent; hours: "09"; minutes: "41"; date: "Wed 7 Oct" }
                        }
                        Rectangle {
                            width: 140
                            height: 200
                            color: Theme.raised
                            StackedTime { anchors.fill: parent; hours: "09"; minutes: "41"; color: Theme.accent }
                        }
                        ClockTime {
                            id: tokyo
                            zone: "Asia/Tokyo"
                            payload: ({"zones": {"Asia/Tokyo": 32400}})
                        }
                        Column {
                            spacing: 4
                            Text { text: "Wednesday, 7 October"; color: Theme.foreground; font.pixelSize: 13; font.family: Theme.fontFamily }
                            Text { text: "9:41:07 AM"; color: Theme.foreground; font.pixelSize: 13; font.family: Theme.fontFamily }
                            Text { text: `${tokyo.city} is known: ${tokyo.known}`; color: Theme.foreground; font.pixelSize: 13; font.family: Theme.fontFamily }
                        }
                    }
                }
            }
        }
    }
}
