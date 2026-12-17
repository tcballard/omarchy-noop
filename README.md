# NOOP for Omarchy (`tcballard.noop`)

A native **Rust + QML** Omarchy shell bar widget & dashboard that connects directly to a **WHOOP 4.0** strap over Bluetooth Low Energy (BlueZ) — **no subscription, no cloud, no WHOOP account required**.

<!-- Drop screenshots into images/ and uncomment:
![NOOP Omarchy Popup](images/popup.png)
![NOOP Bar Widget](images/bar.png)
-->

## Features

- **Direct WHOOP 4.0 BLE (Rust / `bluer`):** Talks directly to your strap's GATT service (`61080001-...`) with CRC8/CRC32 binary framing, automatic bonding, and a 3-second disconnect/reconnect watchdog.
- **WHOOP-Style Dark Dashboard:** Three animated circular rings (**Strain**, **Recovery**, **Sleep / Live HR**), **Health Monitor** & **Stress Monitor** cards, and a live scrolling **Heart Rate** waveform chart.
- **Local SQLite History (`whoop.db`):** Drains buffered historical records off the strap on connect with persist-before-ACK durability, syncs the strap RTC, and computes daily HR-zone Strain, overnight Sleep, and overnight Recovery locally.
- **Hardware `DOUBLE_TAP` Gesture:** Double-tap the top of your WHOOP 4.0 strap to **Open / Close NOOP**, **Toggle Do Not Disturb**, **Mute Mic**, **Play / Pause Media**, **Toggle Night Light**, or **Lock Screen** — configurable right inside the popup.
- **Low-Power Mode (Click Battery Pill):** Keeps `DOUBLE_TAP` and battery events active 24/7 while only enabling 1 Hz live HR streaming when the popup is open.
- **Find My Strap:** Built-in **Buzz Strap** haptic command (`CMD 79`).
- **Tiny Footprint:** Single native Rust binary (~0.1% CPU, ~9 MB RAM), designed to fit both desktop monitors and compact screens (e.g., Omarchy on iPhone 6 via OrchardLinux).

## Installation

### 1. Add the plugin to Omarchy

```bash
omarchy plugin add https://github.com/tcballard/omarchy-noop --enable
```

### 2. Build the Rust BLE backend

Requires `cargo`, `gcc`, `pkg-config`, and `dbus` (`libdbus`):

```bash
~/.config/omarchy/plugins/tcballard.noop/build.sh
omarchy bar put tcballard.noop --section right
omarchy-restart-shell
```

## Pairing Your WHOOP 4.0

1. Force-close the official WHOOP app and **Forget / Unpair** the strap in your phone's Bluetooth settings.
2. Put your WHOOP 4.0 into pairing mode (side LED pulsing blue).
3. The plugin auto-connects on startup — or click the **♡** icon in your bar and press **Connect**.

## Data Storage

All biometric history and state stay strictly local on your machine:
- `~/.local/state/noop-omarchy/whoop.db` — SQLite biometric history
- `~/.local/state/noop-omarchy/state.json` — Latest metrics snapshot

## Attribution & Disclaimer

WHOOP 4.0 BLE framing, GATT UUIDs, and command/event definitions follow the reverse-engineering documentation in [ryanbr/noop](https://github.com/ryanbr/noop).

This is an independent, unofficial interoperability project and is not affiliated with or endorsed by WHOOP, Inc.
