<h1 align="center">NOOP</h1>

<p align="center">Your WHOOP 4.0 heart rate, live in the Omarchy bar.</p>

<p align="center"><a href="https://github.com/tcballard/omarchy-badges"><img alt="Built for Omarchy: Plugin" height="20" src="https://raw.githubusercontent.com/tcballard/omarchy-badges/75975e5b5bf75e7ede3764bcd2950046f7abfe2c/badges/v1/omarchy-plugin.svg"></a></p>

Double-tap your strap to open a live heart rate chart and check your strain, recovery and sleep. NOOP connects directly over Bluetooth Low Energy and keeps your history on your computer. You don’t need a WHOOP account, subscription or cloud connection.

**[Install on Omarchy Quattro](#installation)** · [Pair your strap](#pairing-your-whoop-40) · [Change the double-tap action](#features)

![NOOP on Omarchy showing 71 bpm in the bar, the live heart rate chart and the strain, recovery and sleep rings](preview.png)

## Installation

Enable Bluetooth through BlueZ. To build NOOP, you’ll need Git, Rust 1.89 or newer with Cargo, GCC, `pkg-config` and the D-Bus development files (`dbus` on Arch).

Confirm the install, then choose **No** when Omarchy asks to enable the plugin. The next two commands build the Bluetooth helper and enable the widget on the right of the bar.

```bash
omarchy plugin add https://github.com/tcballard/omarchy-noop.git &&
  ~/.config/omarchy/plugins/tcballard.noop/build.sh &&
  omarchy plugin enable tcballard.noop --section right
```

## Pairing your WHOOP 4.0

1. Close the WHOOP app on your phone. If the phone keeps reconnecting, forget the strap in its Bluetooth settings.
2. Put the strap in pairing mode. Look for the pulsing blue LED on the side.
3. NOOP scans automatically. If it’s offline, click the heart in the bar and select **Connect**.

**SYNCING** means NOOP is copying stored readings from the strap. Once you see **LIVE**, double-tap the top of the strap to open or close the dashboard.

## Features

| Control | What it does |
| --- | --- |
| Heart in the bar | Click to open the dashboard. Right-click to connect or disconnect. Vertical bars show just the icon. |
| **Double-tap strap** | Click the row to cycle through Open / Close NOOP, Do Not Disturb, Mute Mic, Play / Pause, Night Light, Lock Screen and Off. |
| Battery percentage | Toggle low-power mode. Live heart rate pauses when the dashboard closes. Battery updates and double-taps still work. |
| **Buzz Strap** | Vibrate the connected strap to help you find it. |

Play / Pause uses the Omarchy shell command `omarchy-shell media playPause`.

The dashboard shows heart rate, heart rate variability (HRV), wrist contact and battery level. NOOP calculates its own estimates of strain, recovery, sleep and stress from your readings. These may differ from the WHOOP app. Until there’s enough overnight data to estimate sleep, the third ring shows heart rate.

## Update and remove

For a Git install, update the plugin, rebuild the helper and restart the shell to load the new binary.

```bash
omarchy plugin update tcballard.noop &&
  ~/.config/omarchy/plugins/tcballard.noop/build.sh &&
  omarchy-restart-shell
```

Removing the widget and its helper leaves your history and preferences on disk.

```bash
omarchy plugin remove tcballard.noop
```

## Data storage

NOOP stores readings and preferences in `~/.local/state/noop-omarchy/`, or `$XDG_STATE_HOME/noop-omarchy/` if set.

After updating, rebuild the helper and restart the shell as shown above. On startup the helper sets the NOOP directory to `0700` and existing readings, SQLite sidecars and snapshots to `0600`. It keeps your history in place. New snapshots replace the previous file atomically. If the helper cannot secure the directory or files, it stops before opening the database.

These permissions restrict access by other local accounts. The data is unencrypted and remains accessible to programs running as your user.

| File | Contents |
| --- | --- |
| `whoop.db` | SQLite history of live and synced samples |
| `state.json` | Latest readings and connection state |
| `double_tap_action.txt` | Selected strap gesture |
| `low_power.enabled` | Present when low-power mode is on |
| `stream.lock` | Limits NOOP to one active live stream per state directory. The lock releases when the helper exits. |

The Rust build cache lives in `~/.cache/omarchy-noop-target/` by default. Keep the database and state file private when [reporting a problem](https://github.com/tcballard/omarchy-noop/issues).

## Development

Run `./tests/run` with Cargo, Bash, `flock` and `timeout`. The checks use temporary settings and require no strap.

## Attribution & disclaimer

The [QML widget](BarWidget.qml) starts a [Rust helper](backend/src/main.rs) that uses BlueZ through `bluer`. Its [WHOOP 4.0 protocol implementation](backend/src/protocol.rs) follows the Bluetooth framing, GATT identifiers and command documentation in [ryanbr/noop](https://github.com/ryanbr/noop).

NOOP for Omarchy is an independent project. WHOOP, Inc. does not endorse it and has no affiliation with it.

## Licence

[MIT](LICENSE)
