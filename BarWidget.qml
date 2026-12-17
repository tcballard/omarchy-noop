import QtQuick
import QtQuick.Layouts
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root
  moduleName: "tcballard.noop"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  // Bound properties (safe to override with `omarchy agent look plugin --set`)
  property string connectionStatus: "disconnected" // connected | connecting | scanning | disconnected | error
  property string statusMessage: ""
  property string deviceName: ""
  property string deviceAddress: ""
  property string firmwareVersion: ""
  property int heartRate: -1
  property int hrMin: -1
  property int hrMax: -1
  property real hrvMs: -1
  property int lastRrMs: -1
  property real batteryPct: -1
  property int batteryMv: -1
  property bool batteryCharging: false
  property int wristState: -1 // -1 unknown, 0 off, 1 on

  // WHOOP-style hero metrics
  property real strainScore: -1      // 0.0 .. 21.0
  property int recoveryPct: -1       // 0 .. 100
  property int sleepPct: -1          // 0 .. 100
  property real stressScore: -1      // 0.0 .. 3.0
  property string stressLevel: ""    // low | medium | high
  property int totalSamples: 0
  property string doubleTapAction: "popup" // popup | dnd | mic | media | nightlight | lock | off
  property int doubleTapCount: 0
  property bool tapFlash: false
  property bool lowPowerMode: false
  property var hrHistory: []

  property bool popupOpen: false
  property bool autoConnect: true
  property bool buzzing: false

  onPopupOpenChanged: {
    popupStateProc.command = [root.scriptPath, "popup", popupOpen ? "open" : "close"]
    popupStateProc.running = true
  }

  Component.onCompleted: if (autoConnect) startStream()

  readonly property bool isConnected: connectionStatus === "connected"
  readonly property bool isActiveStream: connectionStatus === "connected" || connectionStatus === "syncing" || connectionStatus === "connecting" || connectionStatus === "scanning"
  readonly property bool lowBattery: batteryPct >= 0 && batteryPct <= 15 && !batteryCharging
  readonly property string scriptPath: Qt.resolvedUrl("noop-whoop").toString().replace(/^(file|qs):\/\//, "")

  // WHOOP semantic palette
  readonly property color strainColor: "#0093E7"
  readonly property color sleepColor: "#7BA1BB"
  readonly property color recoveryColor: recoveryPct < 0
    ? "#4C5866"
    : (recoveryPct >= 67 ? "#16EC06" : (recoveryPct >= 34 ? "#FFDE00" : "#FF0026"))
  readonly property color stressColor: stressLevel === "high"
    ? "#FF5252"
    : (stressLevel === "medium" ? "#FFB74D" : "#4DD0E1")
  readonly property color cardSurface: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.055
  )
  readonly property color cardBorder: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.10
  )

  function close() { popupOpen = false }

  function sanitizePlainText(value) {
    return String(value === undefined || value === null ? "" : value)
      .replace(/[\r\n\t]+/g, " ")
      .replace(/</g, "\u2039")
      .replace(/>/g, "\u203A")
      .trim()
      .slice(0, 120)
  }

  function statusLabel() {
    if (connectionStatus === "connected") return strings.t("status.connected")
    if (connectionStatus === "syncing") return strings.t("status.syncing")
    if (connectionStatus === "connecting") return strings.t("status.connecting")
    if (connectionStatus === "scanning") return strings.t("status.scanning")
    if (connectionStatus === "error") return strings.t("status.error")
    return strings.t("status.disconnected")
  }

  function stressBadgeText() {
    if (stressLevel === "high") return strings.t("stress.high")
    if (stressLevel === "medium") return strings.t("stress.medium")
    if (stressLevel === "low") return strings.t("stress.low")
    return strings.t("stress.waiting")
  }

  function barLabel() {
    var icon = isConnected ? "\u{F02D1}" : (isActiveStream ? "\u{F05F6}" : "\u{F02D5}")
    if (heartRate > 0 && isConnected && (!lowPowerMode || popupOpen)) {
      return icon + " " + Commons.I18n.formatNumber(heartRate)
    }
    if (batteryPct >= 0) {
      return (lowPowerMode && isConnected ? "\u{F032A} " : icon + " ") + Commons.I18n.formatNumber(Math.round(batteryPct)) + "%"
    }
    return icon
  }

  function barTooltip() {
    if (isConnected && heartRate > 0) {
      var hrStr = Commons.I18n.formatNumber(heartRate)
      var recStr = recoveryPct >= 0 ? Commons.I18n.formatNumber(recoveryPct) : "—"
      var stStr = strainScore >= 0 ? Commons.I18n.formatNumber(strainScore, 1) : "—"
      var battStr = batteryPct >= 0 ? Commons.I18n.formatNumber(Math.round(batteryPct)) : "—"
      return sanitizePlainText(strings.t("tooltip.connected").arg(hrStr).arg(recStr).arg(stStr).arg(battStr))
    }
    if (statusMessage !== "") {
      return sanitizePlainText(statusMessage)
    }
    return sanitizePlainText(strings.t("tooltip.disconnected"))
  }

  function startStream() {
    stopStream()
    doubleTapCount = 0
    streamProc.command = [root.scriptPath, "stream"]
    connectionStatus = "scanning"
    statusMessage = ""
    streamProc.running = true
  }

  function stopStream() {
    if (streamProc.running) {
      streamProc.running = false
    }
    connectionStatus = "disconnected"
    statusMessage = ""
  }

  function toggleStream() {
    if (streamProc.running || isActiveStream) stopStream()
    else startStream()
  }

  function triggerBuzz() {
    if (buzzProc.running) return
    buzzing = true
    buzzProc.running = true
  }

  function cycleDoubleTapAction() {
    var order = ["popup", "dnd", "mic", "media", "nightlight", "lock", "off"]
    var idx = order.indexOf(doubleTapAction)
    var next = order[(idx + 1) % order.length]
    doubleTapAction = next
    gestureProc.command = [root.scriptPath, "gesture", next]
    gestureProc.running = true
  }

  function doubleTapLabel() {
    if (doubleTapAction === "popup") return strings.t("gesture.popup")
    if (doubleTapAction === "mic") return strings.t("gesture.mic")
    if (doubleTapAction === "media") return strings.t("gesture.media")
    if (doubleTapAction === "nightlight") return strings.t("gesture.nightlight")
    if (doubleTapAction === "lock") return strings.t("gesture.lock")
    if (doubleTapAction === "off") return strings.t("gesture.off")
    return strings.t("gesture.dnd")
  }

  function toggleLowPower() {
    var next = !lowPowerMode
    lowPowerMode = next
    lowPowerProc.command = [root.scriptPath, "lowpower", next ? "on" : "off"]
    lowPowerProc.running = true
  }

  function handleTap() {
    doubleTapCount += 1
    tapFlash = true
    tapFlashTimer.restart()
    if (doubleTapAction === "popup") {
      root.popupOpen = !root.popupOpen
    } else if (doubleTapAction === "media") {
      var mediaSvc = root.bar && root.bar.shell ? root.bar.shell.firstPartyServiceFor("omarchy.media") : null
      if (mediaSvc && mediaSvc.runAction) mediaSvc.runAction("playPause", false)
    }
  }

  function applySnapshot(line) {
    var text = String(line || "").trim()
    if (text === "{\"tap\":true}") {
      handleTap()
      return
    }
    if (!text.startsWith("{")) return
    var data
    try {
      data = JSON.parse(text)
    } catch (e) {
      return
    }
    if (!data || typeof data !== "object") return

    if (typeof data.status === "string") {
      var s = data.status
      if (s === "connected" || s === "syncing" || s === "connecting" || s === "scanning" || s === "disconnected" || s === "error") {
        connectionStatus = s
      }
    }
    if (typeof data.message === "string") statusMessage = sanitizePlainText(data.message)
    if (typeof data.device_name === "string") deviceName = sanitizePlainText(data.device_name)
    if (typeof data.address === "string") deviceAddress = sanitizePlainText(data.address)
    if (typeof data.firmware === "string") firmwareVersion = sanitizePlainText(data.firmware)

    if (typeof data.hr === "number" && isFinite(data.hr) && data.hr >= 25 && data.hr <= 240) {
      heartRate = Math.round(data.hr)
    }
    if (typeof data.hr_min === "number" && isFinite(data.hr_min) && data.hr_min > 0) {
      hrMin = Math.round(data.hr_min)
    }
    if (typeof data.hr_max === "number" && isFinite(data.hr_max) && data.hr_max > 0) {
      hrMax = Math.round(data.hr_max)
    }
    if (typeof data.hrv_ms === "number" && isFinite(data.hrv_ms) && data.hrv_ms >= 0 && data.hrv_ms <= 400) {
      hrvMs = data.hrv_ms
    }
    if (typeof data.last_rr_ms === "number" && isFinite(data.last_rr_ms) && data.last_rr_ms > 0) {
      lastRrMs = Math.round(data.last_rr_ms)
    }
    if (typeof data.battery_pct === "number" && isFinite(data.battery_pct) && data.battery_pct >= 0 && data.battery_pct <= 105) {
      batteryPct = data.battery_pct
    }
    if (typeof data.battery_mv === "number" && isFinite(data.battery_mv) && data.battery_mv > 0) {
      batteryMv = Math.round(data.battery_mv)
    }
    if (typeof data.charging === "boolean") batteryCharging = data.charging
    if (data.on_wrist === true) wristState = 1
    else if (data.on_wrist === false) wristState = 0

    if (typeof data.strain === "number" && isFinite(data.strain) && data.strain >= 0 && data.strain <= 21) {
      strainScore = data.strain
    } else if (data.strain === null) {
      strainScore = -1
    }
    if (typeof data.recovery_pct === "number" && isFinite(data.recovery_pct) && data.recovery_pct >= 0 && data.recovery_pct <= 100) {
      recoveryPct = Math.round(data.recovery_pct)
    } else if (data.recovery_pct === null) {
      recoveryPct = -1
    }
    if (typeof data.sleep_pct === "number" && isFinite(data.sleep_pct) && data.sleep_pct >= 0 && data.sleep_pct <= 100) {
      sleepPct = Math.round(data.sleep_pct)
    } else if (data.sleep_pct === null) {
      sleepPct = -1
    }
    if (typeof data.total_samples === "number" && isFinite(data.total_samples) && data.total_samples >= 0) {
      totalSamples = Math.round(data.total_samples)
    }
    if (typeof data.double_tap_action === "string") {
      var da = data.double_tap_action
      if (da === "popup" || da === "dnd" || da === "mic" || da === "media" || da === "nightlight" || da === "lock" || da === "off") {
        doubleTapAction = da
      }
    }
    if (typeof data.double_tap_count === "number" && isFinite(data.double_tap_count)) {
      doubleTapCount = Math.round(data.double_tap_count)
    }
    if (typeof data.low_power === "boolean") {
      lowPowerMode = data.low_power
    }
    if (typeof data.stress_score === "number" && isFinite(data.stress_score) && data.stress_score >= 0 && data.stress_score <= 3) {
      stressScore = data.stress_score
    }
    if (typeof data.stress_level === "string") {
      var sl = data.stress_level
      if (sl === "low" || sl === "medium" || sl === "high" || sl === "") stressLevel = sl
    }
    if (Array.isArray(data.hr_history)) {
      var cleaned = []
      var start = Math.max(0, data.hr_history.length - 90)
      for (var i = start; i < data.hr_history.length; i++) {
        var v = Number(data.hr_history[i])
        if (isFinite(v) && v >= 25 && v <= 240) cleaned.push(Math.round(v))
      }
      hrHistory = cleaned
    }
  }

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  Process {
    id: streamProc
    command: [root.scriptPath, "stream"]
    stdout: SplitParser {
      onRead: function(line) { root.applySnapshot(line) }
    }
    onExited: function() {
      if (root.connectionStatus !== "error") {
        root.connectionStatus = "disconnected"
      }
    }
  }

  Process {
    id: buzzProc
    command: [root.scriptPath, "buzz"]
    onExited: function() { root.buzzing = false }
  }

  Process {
    id: gestureProc
    command: [root.scriptPath, "gesture", "dnd"]
  }

  Process {
    id: lowPowerProc
    command: [root.scriptPath, "lowpower", "off"]
  }

  Process {
    id: popupStateProc
    command: [root.scriptPath, "popup", "close"]
  }

  Timer {
    id: tapFlashTimer
    interval: 600
    repeat: false
    onTriggered: root.tapFlash = false
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: root.barLabel()
    active: root.lowBattery
    tooltipText: root.barTooltip()
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.RightButton) root.toggleStream()
      else root.popupOpen = !root.popupOpen
    }
  }

  PopupCard {
    id: popup
    anchorItem: root
    bar: root.bar
    owner: root
    open: root.popupOpen
    contentWidth: popup.fittedContentWidth(Style.space(348))
    contentHeight: popup.fittedContentHeight(column.implicitHeight)

    Column {
      id: column
      width: parent.width
      spacing: Style.space(12)

      // 1. Top WHOOP-style header bar: status dot | NOOP wordmark | battery pill
      RowLayout {
        width: parent.width
        spacing: Style.space(8)

        Row {
          spacing: Style.space(6)
          Layout.alignment: Qt.AlignVCenter

          Rectangle {
            width: Style.space(7)
            height: Style.space(7)
            radius: width / 2
            anchors.verticalCenter: parent.verticalCenter
            color: root.isConnected ? "#16EC06" : (root.isActiveStream ? "#FFDE00" : "#6B7280")
          }

          PlainText {
            text: root.statusLabel()
            font.pixelSize: Math.max(9, Style.font.caption - 1)
            font.bold: true
            font.letterSpacing: 0.7
            opacity: 0.75
          }
        }

        Item { Layout.fillWidth: true }

        PlainText {
          text: strings.t("brand")
          font.pixelSize: Style.font.subtitle
          font.bold: true
          font.letterSpacing: 3.0
          Layout.alignment: Qt.AlignVCenter
        }

        Item { Layout.fillWidth: true }

        // Clickable Battery Pill -> toggles Low-Power Mode
        Rectangle {
          Layout.alignment: Qt.AlignVCenter
          implicitWidth: battRow.implicitWidth + Style.space(12)
          implicitHeight: battRow.implicitHeight + Style.space(6)
          radius: height / 2
          color: root.lowPowerMode
            ? Qt.rgba(0.086, 0.925, 0.024, 0.14)
            : (battArea.containsMouse ? root.cardSurface : "transparent")
          border.width: 1
          border.color: root.lowPowerMode ? "#16EC06" : (battArea.containsMouse ? root.cardBorder : "transparent")

          Row {
            id: battRow
            anchors.centerIn: parent
            spacing: Style.space(4)

            PlainText {
              text: root.lowPowerMode ? "\u{F032A}" : (root.batteryCharging ? "\u{F0084}" : "\u{F0079}")
              font.pixelSize: Style.font.caption
              color: root.lowBattery ? "#FF5252" : (root.lowPowerMode ? "#16EC06" : Commons.Color.popups.text)
              opacity: root.batteryPct >= 0 || root.lowPowerMode ? 0.95 : 0.45
            }

            PlainText {
              text: root.batteryPct >= 0
                ? strings.t("unit.pct").arg(Commons.I18n.formatNumber(Math.round(root.batteryPct)))
                : "—"
              font.pixelSize: Style.font.caption
              font.bold: true
              color: root.lowBattery ? "#FF5252" : (root.lowPowerMode ? "#16EC06" : Commons.Color.popups.text)
              opacity: root.batteryPct >= 0 ? 0.95 : 0.45
            }
          }

          MouseArea {
            id: battArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: root.toggleLowPower()
            onEntered: if (root.bar) root.bar.showTooltip(parent, root.lowPowerMode ? strings.t("lowpower.on") : strings.t("lowpower.off"))
            onExited: if (root.bar) root.bar.hideTooltip(parent)
          }
        }
      }

      // 2. Hero 3-Ring Trio (STRAIN · RECOVERY · SLEEP / LIVE HR)
      RowLayout {
        width: parent.width
        spacing: Style.space(6)

        RingGauge {
          Layout.fillWidth: true
          ringSize: Style.space(82)
          strokeWidth: Style.space(6)
          ringColor: root.strainColor
          progress: root.strainScore >= 0 ? Math.min(1.0, root.strainScore / 21.0) : 0.0
          valueText: root.strainScore >= 0 ? Commons.I18n.formatNumber(root.strainScore, 1) : "—"
          labelText: strings.t("ring.strain")
        }

        RingGauge {
          Layout.fillWidth: true
          ringSize: Style.space(88)
          strokeWidth: Style.space(6.5)
          ringColor: root.recoveryColor
          progress: root.recoveryPct >= 0 ? Math.min(1.0, root.recoveryPct / 100.0) : 0.0
          valueText: root.recoveryPct >= 0
            ? strings.t("unit.pct").arg(Commons.I18n.formatNumber(root.recoveryPct))
            : "—"
          labelText: strings.t("ring.recovery")
        }

        RingGauge {
          Layout.fillWidth: true
          ringSize: Style.space(82)
          strokeWidth: Style.space(6)
          ringColor: root.sleepColor
          progress: root.sleepPct >= 0
            ? Math.min(1.0, root.sleepPct / 100.0)
            : (root.heartRate > 0 ? Math.max(0.05, Math.min(1.0, (root.heartRate - 40) / 140.0)) : 0.0)
          valueText: root.sleepPct >= 0
            ? strings.t("unit.pct").arg(Commons.I18n.formatNumber(root.sleepPct))
            : (root.heartRate > 0 ? Commons.I18n.formatNumber(root.heartRate) : "—")
          labelText: root.sleepPct >= 0 ? strings.t("ring.sleep") : strings.t("ring.hr")
        }
      }

      // 3. Two-column Monitor Cards (HEALTH MONITOR & STRESS MONITOR)
      RowLayout {
        width: parent.width
        spacing: Style.space(8)

        // Health Monitor Card
        Rectangle {
          Layout.fillWidth: true
          implicitHeight: healthCol.implicitHeight + Style.space(16)
          radius: Style.space(10)
          color: root.cardSurface
          border.width: 1
          border.color: root.cardBorder

          Column {
            id: healthCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Style.space(8)
            spacing: Style.space(4)

            PlainText {
              text: strings.t("card.health")
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              font.bold: true
              font.letterSpacing: 0.6
              opacity: 0.65
            }

            PlainText {
              text: root.heartRate > 0
                ? strings.t("health.hr").arg(Commons.I18n.formatNumber(root.heartRate))
                : strings.t("health.waiting")
              font.pixelSize: Style.font.body
              font.bold: true
            }

            RowLayout {
              width: parent.width
              spacing: Style.space(6)

              PlainText {
                text: root.hrvMs >= 0
                  ? strings.t("health.hrv").arg(Commons.I18n.formatNumber(root.hrvMs, 0))
                  : "HRV —"
                font.pixelSize: Style.font.caption
                opacity: 0.8
              }

              Item { Layout.fillWidth: true }

              PlainText {
                text: root.wristState === 1 ? strings.t("health.onWrist")
                  : (root.wristState === 0 ? strings.t("health.offWrist") : "")
                font.pixelSize: Math.max(9, Style.font.caption - 1)
                color: root.wristState === 1 ? "#16EC06" : Commons.Color.popups.text
                opacity: 0.85
              }
            }
          }
        }

        // Stress Monitor Card
        Rectangle {
          Layout.fillWidth: true
          implicitHeight: stressCol.implicitHeight + Style.space(16)
          radius: Style.space(10)
          color: root.cardSurface
          border.width: 1
          border.color: root.cardBorder

          Column {
            id: stressCol
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Style.space(8)
            spacing: Style.space(5)

            PlainText {
              text: strings.t("card.stress")
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              font.bold: true
              font.letterSpacing: 0.6
              opacity: 0.65
            }

            RowLayout {
              width: parent.width
              spacing: Style.space(6)

              PlainText {
                text: root.stressScore >= 0 ? Commons.I18n.formatNumber(root.stressScore, 1) : "—"
                font.pixelSize: Style.font.body
                font.bold: true
              }

              PlainText {
                text: root.stressBadgeText()
                font.pixelSize: Math.max(9, Style.font.caption - 1)
                font.bold: true
                font.letterSpacing: 0.6
                color: root.stressScore >= 0 ? root.stressColor : Commons.Color.popups.text
                opacity: root.stressScore >= 0 ? 1.0 : 0.5
              }

              Item { Layout.fillWidth: true }
            }

            // Stress bar (0.0 .. 3.0)
            Rectangle {
              width: parent.width
              height: Style.space(5)
              radius: height / 2
              color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.12)

              Rectangle {
                width: root.stressScore >= 0 ? parent.width * Math.max(0.05, Math.min(1.0, root.stressScore / 3.0)) : 0
                height: parent.height
                radius: height / 2
                color: root.stressColor
                Behavior on width {
                  NumberAnimation { duration: Style.duration(220); easing.type: Easing.OutCubic }
                }
              }
            }
          }
        }
      }

      // 4. Live Heart Rate Graph Card
      Rectangle {
        width: parent.width
        implicitHeight: chartCol.implicitHeight + Style.space(16)
        radius: Style.space(10)
        color: root.cardSurface
        border.width: 1
        border.color: root.cardBorder

        Column {
          id: chartCol
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.top: parent.top
          anchors.margins: Style.space(8)
          spacing: Style.space(6)

          RowLayout {
            width: parent.width
            spacing: Style.space(6)

            PlainText {
              text: strings.t("card.chart")
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              font.bold: true
              font.letterSpacing: 0.6
              opacity: 0.65
            }

            Item { Layout.fillWidth: true }

            PlainText {
              visible: root.hrMin > 0 && root.hrMax > 0
              text: strings.t("unit.range")
                .arg(Commons.I18n.formatNumber(root.hrMin))
                .arg(Commons.I18n.formatNumber(root.hrMax))
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              opacity: 0.7
            }
          }

          HrChart {
            width: parent.width
            samples: root.hrHistory
            lineColor: root.strainColor
            emptyText: root.statusMessage !== "" && !root.isConnected
              ? root.statusMessage
              : strings.t("chart.empty")
          }

          // Compact metadata strip (R-R · Stored samples · Firmware · mV)
          RowLayout {
            width: parent.width
            visible: root.lastRrMs > 0 || root.totalSamples > 0 || root.firmwareVersion !== "" || root.batteryMv > 0
            spacing: Style.space(8)

            PlainText {
              visible: root.lastRrMs > 0
              text: strings.t("meta.rr").arg(Commons.I18n.formatNumber(root.lastRrMs))
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              opacity: 0.6
            }

            PlainText {
              visible: root.totalSamples > 0
              text: strings.t("meta.samples").arg(Commons.I18n.formatNumber(root.totalSamples))
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              opacity: 0.6
            }

            Item { Layout.fillWidth: true }

            PlainText {
              visible: root.firmwareVersion !== ""
              text: strings.t("meta.fw").arg(root.firmwareVersion)
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              opacity: 0.6
            }

            PlainText {
              visible: root.batteryMv > 0
              text: strings.t("unit.mv").arg(Commons.I18n.formatNumber(root.batteryMv))
              font.pixelSize: Math.max(9, Style.font.caption - 1)
              opacity: 0.6
            }
          }
        }
      }

      // 5. WHOOP Double-Tap Gesture Card (click to cycle action)
      Rectangle {
        width: parent.width
        implicitHeight: tapRow.implicitHeight + Style.space(14)
        radius: Style.space(10)
        color: root.cardSurface
        border.width: 1
        border.color: root.tapFlash ? "#16EC06" : root.cardBorder

        Behavior on border.color {
          ColorAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic }
        }

        RowLayout {
          id: tapRow
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          anchors.leftMargin: Style.space(10)
          anchors.rightMargin: Style.space(10)
          spacing: Style.space(8)

          PlainText {
            text: strings.t("gesture.title")
            font.pixelSize: Math.max(9, Style.font.caption - 1)
            font.bold: true
            font.letterSpacing: 0.6
            opacity: 0.65
          }

          Item { Layout.fillWidth: true }

          PlainText {
            text: root.doubleTapLabel()
            font.pixelSize: Style.font.caption
            font.bold: true
            color: root.doubleTapAction === "off" ? Commons.Color.popups.text : Commons.Color.accent
            opacity: root.doubleTapAction === "off" ? 0.5 : 1.0
          }
        }

        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: root.cycleDoubleTapAction()
        }
      }

      // 6. Action Bar: Connect | Buzz Strap
      RowLayout {
        width: parent.width
        spacing: Style.space(6)

        Button {
          Layout.fillWidth: true
          bordered: true
          active: root.isActiveStream
          text: root.isActiveStream ? strings.t("action.disconnect") : strings.t("action.connect")
          onClicked: root.toggleStream()
        }

        Button {
          Layout.fillWidth: true
          bordered: true
          text: root.buzzing ? strings.t("action.buzzing") : strings.t("action.buzz")
          onClicked: root.triggerBuzz()
        }
      }
    }
  }
}
