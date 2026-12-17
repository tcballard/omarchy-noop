import QtQuick
import qs.Commons
import qs.Commons as Commons

Column {
  id: root
  spacing: Style.space(6)

  property real progress: 0.0 // 0.0 .. 1.0
  property string valueText: "—"
  property string labelText: ""
  property color ringColor: "#0093E7"
  property real ringSize: Style.space(82)
  property real strokeWidth: Style.space(6)

  property real animatedProgress: Math.max(0.0, Math.min(1.0, progress))
  Behavior on animatedProgress {
    NumberAnimation {
      duration: Style.duration(260)
      easing.type: Easing.OutCubic
    }
  }

  onAnimatedProgressChanged: ringCanvas.requestPaint()
  onRingColorChanged: ringCanvas.requestPaint()
  onRingSizeChanged: ringCanvas.requestPaint()

  Item {
    width: root.ringSize
    height: root.ringSize
    anchors.horizontalCenter: parent.horizontalCenter

    Canvas {
      id: ringCanvas
      anchors.fill: parent
      antialiasing: true
      renderStrategy: Canvas.Threaded

      onPaint: {
        var ctx = getContext("2d")
        ctx.reset()
        var cx = width / 2
        var cy = height / 2
        var r = Math.max(4, Math.min(cx, cy) - root.strokeWidth / 2 - 1)
        var startAngle = -Math.PI / 2

        // Background track
        ctx.beginPath()
        ctx.arc(cx, cy, r, 0, Math.PI * 2, false)
        ctx.lineWidth = root.strokeWidth
        ctx.strokeStyle = Qt.rgba(
          Commons.Color.popups.text.r,
          Commons.Color.popups.text.g,
          Commons.Color.popups.text.b,
          0.12
        )
        ctx.stroke()

        // Active arc
        if (root.animatedProgress > 0.005) {
          ctx.beginPath()
          ctx.arc(cx, cy, r, startAngle, startAngle + Math.PI * 2 * root.animatedProgress, false)
          ctx.lineWidth = root.strokeWidth
          ctx.lineCap = "round"
          ctx.strokeStyle = root.ringColor
          ctx.stroke()
        }
      }
    }

    PlainText {
      anchors.centerIn: parent
      text: root.valueText
      font.pixelSize: Style.font.subtitle
      font.bold: true
    }
  }

  PlainText {
    anchors.horizontalCenter: parent.horizontalCenter
    text: root.labelText
    font.pixelSize: Math.max(9, Style.font.caption - 1)
    font.bold: true
    font.letterSpacing: 0.8
    color: root.ringColor
    opacity: 0.9
  }
}
