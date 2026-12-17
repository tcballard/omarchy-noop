import QtQuick
import qs.Commons
import qs.Commons as Commons

Item {
  id: root
  implicitHeight: Style.space(86)

  property var samples: []
  property color lineColor: "#5DA9E9"
  property string emptyText: ""

  onSamplesChanged: chartCanvas.requestPaint()
  onLineColorChanged: chartCanvas.requestPaint()

  Canvas {
    id: chartCanvas
    anchors.fill: parent
    antialiasing: true
    visible: root.samples && root.samples.length >= 2

    onPaint: {
      var ctx = getContext("2d")
      ctx.reset()
      var data = root.samples
      if (!data || data.length < 2) return

      var padLeft = 26
      var padRight = 8
      var padTop = 8
      var padBottom = 8
      var plotW = Math.max(10, width - padLeft - padRight)
      var plotH = Math.max(10, height - padTop - padBottom)

      var minHr = 45
      var maxHr = 165
      for (var i = 0; i < data.length; i++) {
        if (data[i] < minHr) minHr = Math.max(30, data[i] - 5)
        if (data[i] > maxHr) maxHr = Math.min(220, data[i] + 10)
      }
      var span = Math.max(20, maxHr - minHr)

      var gridRefs = [60, 100, 140]
      ctx.font = "10px " + Style.font.family
      ctx.textBaseline = "middle"
      ctx.textAlign = "right"

      for (var g = 0; g < gridRefs.length; g++) {
        var refVal = gridRefs[g]
        if (refVal < minHr || refVal > maxHr) continue
        var gy = padTop + plotH * (1 - (refVal - minHr) / span)

        ctx.beginPath()
        ctx.moveTo(padLeft, gy)
        ctx.lineTo(width - padRight, gy)
        ctx.lineWidth = 1
        ctx.strokeStyle = Qt.rgba(
          Commons.Color.popups.text.r,
          Commons.Color.popups.text.g,
          Commons.Color.popups.text.b,
          0.08
        )
        ctx.stroke()

        ctx.fillStyle = Qt.rgba(
          Commons.Color.popups.text.r,
          Commons.Color.popups.text.g,
          Commons.Color.popups.text.b,
          0.42
        )
        ctx.fillText(String(refVal), padLeft - 5, gy)
      }

      // Compute points
      var pts = []
      var stepX = plotW / Math.max(1, data.length - 1)
      for (var k = 0; k < data.length; k++) {
        var x = padLeft + k * stepX
        var y = padTop + plotH * (1 - (data[k] - minHr) / span)
        pts.push({ x: x, y: y })
      }

      // Subtle fill under curve
      var grad = ctx.createLinearGradient(0, padTop, 0, padTop + plotH)
      grad.addColorStop(0, Qt.rgba(root.lineColor.r, root.lineColor.g, root.lineColor.b, 0.24))
      grad.addColorStop(1, Qt.rgba(root.lineColor.r, root.lineColor.g, root.lineColor.b, 0.0))

      ctx.beginPath()
      ctx.moveTo(pts[0].x, padTop + plotH)
      for (var m = 0; m < pts.length; m++) {
        ctx.lineTo(pts[m].x, pts[m].y)
      }
      ctx.lineTo(pts[pts.length - 1].x, padTop + plotH)
      ctx.closePath()
      ctx.fillStyle = grad
      ctx.fill()

      // Waveform line
      ctx.beginPath()
      ctx.moveTo(pts[0].x, pts[0].y)
      for (var p = 1; p < pts.length; p++) {
        ctx.lineTo(pts[p].x, pts[p].y)
      }
      ctx.lineWidth = 1.8
      ctx.lineJoin = "round"
      ctx.lineCap = "round"
      ctx.strokeStyle = root.lineColor
      ctx.stroke()

      // Live tail dot
      var last = pts[pts.length - 1]
      ctx.beginPath()
      ctx.arc(last.x, last.y, 3.2, 0, Math.PI * 2, false)
      ctx.fillStyle = root.lineColor
      ctx.fill()
    }
  }

  PlainText {
    anchors.centerIn: parent
    width: parent.width - Style.space(16)
    horizontalAlignment: Text.AlignHCenter
    wrapMode: Text.WordWrap
    visible: !root.samples || root.samples.length < 2
    text: root.emptyText
    font.pixelSize: Style.font.caption
    opacity: 0.55
  }
}
