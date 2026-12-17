mod private_state;
mod protocol;
mod store;

use std::collections::VecDeque;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bluer::gatt::remote::Characteristic;
use bluer::{Adapter, Address, Device};
use futures::stream::SelectAll;
use futures::{pin_mut, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::time::sleep;

use crate::protocol::*;
use crate::store::{SampleRow, WhoopStore, DEFAULT_RESTING_HR};

const DOUBLE_TAP_DEBOUNCE: Duration = Duration::from_millis(400);

fn state_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("noop-omarchy");
        }
    }
    let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) else {
        eprintln!("NOOP requires XDG_STATE_HOME or HOME");
        std::process::exit(1);
    };
    PathBuf::from(home).join(".local/state/noop-omarchy")
}

fn state_file() -> PathBuf {
    state_dir().join("state.json")
}

fn db_file() -> PathBuf {
    state_dir().join("whoop.db")
}

fn gesture_file() -> PathBuf {
    state_dir().join("double_tap_action.txt")
}

fn low_power_file() -> PathBuf {
    state_dir().join("low_power.enabled")
}

fn popup_open_file() -> PathBuf {
    state_dir().join("popup.open")
}

fn is_low_power() -> bool {
    low_power_file().exists()
}

fn is_popup_open() -> bool {
    popup_open_file().exists()
}

fn set_flag_file(path: PathBuf, on: bool) -> i32 {
    let result = if on {
        private_state::replace(&path, b"1\n")
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Ok(()) => 0,
        Err(err) if !on && err.kind() == std::io::ErrorKind::NotFound => 0,
        Err(_) => 1,
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn get_double_tap_action() -> String {
    if let Ok(s) = std::fs::read_to_string(gesture_file()) {
        let v = s.trim().to_ascii_lowercase();
        if matches!(
            v.as_str(),
            "popup" | "dnd" | "mic" | "media" | "nightlight" | "lock" | "off"
        ) {
            return v;
        }
    }
    "popup".into()
}

fn set_double_tap_action(action: &str) -> i32 {
    let v = action.trim().to_ascii_lowercase();
    if !matches!(
        v.as_str(),
        "popup" | "dnd" | "mic" | "media" | "nightlight" | "lock" | "off"
    ) {
        return 1;
    }
    i32::from(private_state::replace(&gesture_file(), format!("{v}\n").as_bytes()).is_err())
}

fn fire_double_tap_action_async(action: &str) {
    let (cmd, label): (Option<&str>, Option<&str>) = match action {
        "dnd" => (
            Some("omarchy-toggle-notification-silencing"),
            Some("Toggled Do Not Disturb"),
        ),
        "mic" => (
            Some("omarchy-audio-input-mute"),
            Some("Toggled Microphone Mute"),
        ),
        "nightlight" => (
            Some("omarchy-toggle-nightlight"),
            Some("Toggled Night Light"),
        ),
        "lock" => (Some("omarchy-system-lock"), Some("Locking Screen")),
        "media" => (None, Some("Toggled Media Play/Pause")),
        _ => (None, None),
    };
    if let Some(c) = cmd {
        let c = c.to_string();
        tokio::spawn(async move {
            let _ = Command::new(&c).status().await;
        });
    }
    if let Some(msg) = label {
        let msg = msg.to_string();
        tokio::spawn(async move {
            let _ = Command::new("omarchy-notification-send")
                .args(["NOOP · Double Tap", &msg])
                .status()
                .await;
        });
    }
}

// Keep the descriptor open for the lifetime of the stream. A stale PID
// must never cause a new instance to signal an unrelated process.
fn claim_stream(dir: &std::path::Path) -> std::io::Result<std::fs::File> {
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("stream.lock"))?;
    file.try_lock()?;
    Ok(file)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SavedState {
    #[serde(default)]
    address: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    hr: Option<i32>,
    #[serde(default)]
    hrv_ms: Option<f64>,
    #[serde(default)]
    battery_pct: Option<f64>,
    #[serde(default)]
    battery_mv: Option<i32>,
    #[serde(default)]
    charging: bool,
    #[serde(default)]
    on_wrist: Option<bool>,
    #[serde(default)]
    firmware: String,
    #[serde(default)]
    updated_at: i64,
}

fn load_saved_state() -> SavedState {
    std::fs::read_to_string(state_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[derive(Serialize)]
struct Snapshot<'a> {
    status: &'a str,
    message: &'a str,
    address: &'a str,
    device_name: &'a str,
    hr: Option<i32>,
    hr_min: Option<i32>,
    hr_max: Option<i32>,
    hrv_ms: Option<f64>,
    last_rr_ms: Option<i32>,
    battery_pct: Option<f64>,
    battery_mv: Option<i32>,
    charging: bool,
    on_wrist: Option<bool>,
    firmware: &'a str,
    strain: Option<f64>,
    recovery_pct: Option<i32>,
    sleep_pct: Option<i32>,
    sleep_hours: Option<f64>,
    stress_score: Option<f64>,
    stress_level: &'a str,
    hr_history: Vec<i32>,
    rr_samples: usize,
    total_samples: i64,
    synced_this_run: usize,
    double_tap_action: String,
    double_tap_count: u64,
    low_power: bool,
    updated_at: i64,
}

struct SessionMetrics {
    store: WhoopStore,
    status: String,
    message: String,
    address: String,
    device_name: String,
    hr: Option<i32>,
    hr_min: Option<i32>,
    hr_max: Option<i32>,
    hrv_ms: Option<f64>,
    last_rr_ms: Option<i32>,
    battery_pct: Option<f64>,
    battery_mv: Option<i32>,
    charging: bool,
    on_wrist: Option<bool>,
    firmware: String,
    strain: Option<f64>,
    recovery_pct: Option<i32>,
    sleep_pct: Option<i32>,
    sleep_hours: Option<f64>,
    resting_hr: f64,
    stress_score: Option<f64>,
    stress_level: String,
    total_samples: i64,
    synced_this_run: usize,
    double_tap_count: u64,
    updated_at: i64,

    rr_window: VecDeque<u16>,
    hr_history: VecDeque<i32>,
    live_batch: Vec<SampleRow>,
    last_flush: Instant,
    last_analytics: Instant,
    last_state_save: Instant,
    last_tap: Option<Instant>,
}

impl SessionMetrics {
    fn new(store: WhoopStore, init: SavedState) -> Self {
        let hist: VecDeque<i32> = store.recent_hr_series(90).into();
        let mut s = Self {
            store,
            status: "disconnected".into(),
            message: String::new(),
            address: init.address,
            device_name: init.device_name,
            hr: init.hr,
            hr_min: None,
            hr_max: None,
            hrv_ms: init.hrv_ms,
            last_rr_ms: None,
            battery_pct: init.battery_pct,
            battery_mv: init.battery_mv,
            charging: init.charging,
            on_wrist: init.on_wrist,
            firmware: init.firmware,
            strain: None,
            recovery_pct: None,
            sleep_pct: None,
            sleep_hours: None,
            resting_hr: DEFAULT_RESTING_HR,
            stress_score: None,
            stress_level: String::new(),
            total_samples: 0,
            synced_this_run: 0,
            double_tap_count: 0,
            updated_at: init.updated_at,
            rr_window: VecDeque::with_capacity(64),
            hr_history: hist,
            live_batch: Vec::with_capacity(16),
            last_flush: Instant::now(),
            last_analytics: Instant::now() - Duration::from_secs(60),
            last_state_save: Instant::now() - Duration::from_secs(60),
            last_tap: None,
        };
        s.refresh_analytics(true);
        s
    }

    fn flush_live_batch(&mut self, force: bool) {
        if self.live_batch.is_empty() {
            return;
        }
        if !force && self.live_batch.len() < 10 && self.last_flush.elapsed() < Duration::from_secs(5) {
            return;
        }
        let batch = std::mem::take(&mut self.live_batch);
        let _ = self.store.insert_samples(&batch);
        self.last_flush = Instant::now();
    }

    fn refresh_analytics(&mut self, force: bool) {
        if !force && self.last_analytics.elapsed() < Duration::from_secs(15) {
            return;
        }
        self.flush_live_batch(force);
        self.last_analytics = Instant::now();
        let a = self.store.compute_daily_analytics(now_unix());
        self.resting_hr = a.resting_hr;
        self.strain = a.strain;
        self.sleep_pct = a.sleep_pct;
        self.sleep_hours = a.sleep_hours;
        self.recovery_pct = a.recovery_pct;
        self.total_samples = a.total_samples;
        if let Some(v) = a.today_min {
            self.hr_min = Some(v);
        }
        if let Some(v) = a.today_max {
            self.hr_max = Some(v);
        }
    }

    fn update_live_stress(&mut self) {
        let Some(hr) = self.hr else { return };
        let hr_elev = ((hr as f64 - self.resting_hr) / 55.0).clamp(0.0, 1.0);
        let hrv_inv = if let Some(hrv) = self.hrv_ms {
            if hrv > 0.0 {
                (1.0 - (hrv.max(5.0).ln() - 2.4) / 2.2).clamp(0.0, 1.0)
            } else {
                0.45
            }
        } else {
            0.45
        };
        let stress = (((0.55 * hr_elev + 0.45 * hrv_inv) * 3.0).clamp(0.0, 3.0) * 10.0).round() / 10.0;
        self.stress_score = Some(stress);
        self.stress_level = if stress < 1.0 {
            "low".into()
        } else if stress < 2.0 {
            "medium".into()
        } else {
            "high".into()
        };
    }

    fn emit_tap_fast() {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"{\"tap\":true}\n");
        let _ = out.flush();
    }

    fn apply(&mut self, parsed: ParsedFrame) -> bool {
        let now = now_unix();
        let mut changed = false;
        match parsed {
            ParsedFrame::RealtimeHr { hr, rr } => {
                if (25..=240).contains(&hr) {
                    let h = hr as i32;
                    self.hr = Some(h);
                    self.hr_min = Some(self.hr_min.map_or(h, |m| m.min(h)));
                    self.hr_max = Some(self.hr_max.map_or(h, |m| m.max(h)));
                    if self.hr_history.len() >= 90 {
                        self.hr_history.pop_front();
                    }
                    self.hr_history.push_back(h);
                    self.on_wrist = Some(true);
                    let rr_json = serde_json::to_string(&rr).unwrap_or_else(|_| "[]".into());
                    self.live_batch.push(SampleRow {
                        unix: now,
                        hr: h,
                        rr_json,
                        skin_contact: 1,
                        source: "live",
                    });
                    changed = true;
                }
                for r in rr {
                    if self.rr_window.len() >= 60 {
                        self.rr_window.pop_front();
                    }
                    self.rr_window.push_back(r);
                    self.last_rr_ms = Some(r as i32);
                    changed = true;
                }
                let slice: Vec<u16> = self.rr_window.iter().copied().collect();
                if let Some(hrv) = rmssd_sequential(&slice) {
                    self.hrv_ms = Some(hrv);
                    changed = true;
                }
                if changed {
                    self.update_live_stress();
                    self.flush_live_batch(false);
                    self.refresh_analytics(false);
                }
            }
            ParsedFrame::Battery { pct, mv, charging } => {
                if let Some(p) = pct {
                    self.battery_pct = Some(p);
                    changed = true;
                }
                if let Some(v) = mv {
                    self.battery_mv = Some(v as i32);
                    changed = true;
                }
                if let Some(c) = charging {
                    self.charging = c;
                    changed = true;
                }
            }
            ParsedFrame::Version(v) => {
                self.firmware = v;
                changed = true;
            }
            ParsedFrame::Charging(c) => {
                self.charging = c;
                changed = true;
            }
            ParsedFrame::Wrist(w) => {
                self.on_wrist = Some(w);
                changed = true;
            }
            ParsedFrame::DoubleTap => {
                let ok = self
                    .last_tap
                    .map_or(true, |prev| prev.elapsed() >= DOUBLE_TAP_DEBOUNCE);
                if ok {
                    self.last_tap = Some(Instant::now());
                    self.double_tap_count += 1;
                    Self::emit_tap_fast();
                    let act = get_double_tap_action();
                    fire_double_tap_action_async(&act);
                    changed = true;
                }
            }
            _ => {}
        }
        if changed {
            self.updated_at = now;
        }
        changed
    }

    fn emit(&mut self, force_persist: bool) {
        let snap = Snapshot {
            status: &self.status,
            message: &self.message,
            address: &self.address,
            device_name: &self.device_name,
            hr: self.hr,
            hr_min: self.hr_min,
            hr_max: self.hr_max,
            hrv_ms: self.hrv_ms,
            last_rr_ms: self.last_rr_ms,
            battery_pct: self.battery_pct,
            battery_mv: self.battery_mv,
            charging: self.charging,
            on_wrist: self.on_wrist,
            firmware: &self.firmware,
            strain: self.strain,
            recovery_pct: self.recovery_pct,
            sleep_pct: self.sleep_pct,
            sleep_hours: self.sleep_hours,
            stress_score: self.stress_score,
            stress_level: &self.stress_level,
            hr_history: self.hr_history.iter().copied().collect(),
            rr_samples: self.rr_window.len(),
            total_samples: self.total_samples,
            synced_this_run: self.synced_this_run,
            double_tap_action: get_double_tap_action(),
            double_tap_count: self.double_tap_count,
            low_power: is_low_power(),
            updated_at: self.updated_at,
        };
        if let Ok(line) = serde_json::to_string(&snap) {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
            if force_persist || self.last_state_save.elapsed() >= Duration::from_secs(5) {
                match private_state::replace(&state_file(), line.as_bytes()) {
                    Ok(()) => self.last_state_save = Instant::now(),
                    Err(err) => eprintln!("cannot save NOOP snapshot: {err}"),
                }
            }
        }
    }
}

async fn find_whoop_device(adapter: &Adapter, target_addr: Option<Address>) -> Option<Device> {
    // Fast path: check already-known BlueZ devices first (instant, zero scan wait!)
    if let Some(addr) = target_addr {
        if let Ok(dev) = adapter.device(addr) {
            return Some(dev);
        }
    }
    if let Ok(addrs) = adapter.device_addresses().await {
        for addr in addrs {
            if let Ok(dev) = adapter.device(addr) {
                let name = dev.name().await.ok().flatten().unwrap_or_default();
                let uuids = dev.uuids().await.ok().flatten().unwrap_or_default();
                if name.to_ascii_uppercase().starts_with("WHOOP") || uuids.contains(&WHOOP4_SERVICE) {
                    return Some(dev);
                }
            }
        }
    }

    // Slow path: brief BLE discovery
    let Ok(events) = adapter.discover_devices().await else {
        return None;
    };
    pin_mut!(events);
    let deadline = tokio::time::sleep(Duration::from_secs(8));
    pin_mut!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => return None,
            ev = events.next() => {
                let Some(ev) = ev else { return None };
                if let bluer::AdapterEvent::DeviceAdded(addr) = ev {
                    if let Some(t) = target_addr {
                        if addr == t {
                            return adapter.device(addr).ok();
                        }
                    }
                    if let Ok(dev) = adapter.device(addr) {
                        let name = dev.name().await.ok().flatten().unwrap_or_default();
                        let uuids = dev.uuids().await.ok().flatten().unwrap_or_default();
                        if name.to_ascii_uppercase().starts_with("WHOOP") || uuids.contains(&WHOOP4_SERVICE) {
                            return Some(dev);
                        }
                    }
                }
            }
        }
    }
}

async fn find_chars(
    dev: &Device,
) -> Option<(Characteristic, Vec<(u8, Characteristic)>)> {
    let services = dev.services().await.ok()?;
    for svc in services {
        if svc.uuid().await.ok() == Some(WHOOP4_SERVICE) {
            let mut cmd_write = None;
            let mut notifies = Vec::new();
            if let Ok(chars) = svc.characteristics().await {
                for ch in chars {
                    match ch.uuid().await.ok() {
                        Some(u) if u == WHOOP4_CMD_WRITE => cmd_write = Some(ch),
                        Some(u) if u == WHOOP4_CMD_NOTIFY => notifies.push((0, ch)),
                        Some(u) if u == WHOOP4_EVENT_NOTIFY => notifies.push((1, ch)),
                        Some(u) if u == WHOOP4_DATA_NOTIFY => notifies.push((2, ch)),
                        _ => {}
                    }
                }
            }
            if let Some(w) = cmd_write {
                return Some((w, notifies));
            }
        }
    }
    None
}

async fn write_cmd(ch: &Characteristic, data: &[u8], with_response: bool) -> bluer::Result<()> {
    let req = bluer::gatt::remote::CharacteristicWriteRequest {
        op_type: if with_response {
            bluer::gatt::WriteOp::Request
        } else {
            bluer::gatt::WriteOp::Command
        },
        ..Default::default()
    };
    ch.write_ext(data, &req).await
}

async fn run_stream(addr_arg: Option<String>, do_sync: bool, sync_only: bool) -> i32 {
    let _stream_lock = if sync_only {
        None
    } else {
        match claim_stream(&state_dir()) {
            Ok(lock) => Some(lock),
            Err(err) => {
                eprintln!("cannot claim NOOP stream: {err}");
                return 1;
            }
        }
    };
    let Ok(store) = WhoopStore::open(&db_file()) else {
        eprintln!("failed to open SQLite store");
        return 1;
    };
    let saved = load_saved_state();
    let mut target_addr: Option<Address> = addr_arg
        .as_deref()
        .or(if saved.address.is_empty() {
            None
        } else {
            Some(saved.address.as_str())
        })
        .and_then(|s| s.parse().ok());

    let mut metrics = SessionMetrics::new(store, saved);

    let session = match bluer::Session::new().await {
        Ok(s) => s,
        Err(e) => {
            metrics.status = "error".into();
            metrics.message = format!("BlueZ D-Bus error: {e}");
            metrics.emit(true);
            return 1;
        }
    };
    let adapter = match session.default_adapter().await {
        Ok(a) => a,
        Err(e) => {
            metrics.status = "error".into();
            metrics.message = format!("No Bluetooth adapter: {e}");
            metrics.emit(true);
            return 1;
        }
    };
    let _ = adapter.set_powered(true).await;

    let mut shutdown = Box::pin(tokio::signal::ctrl_c());

    loop {
        metrics.status = "scanning".into();
        metrics.message = "Looking for WHOOP 4.0…".into();
        metrics.emit(false);

        let dev = tokio::select! {
            _ = &mut shutdown => break,
            d = find_whoop_device(&adapter, target_addr) => d,
        };

        let Some(dev) = dev else {
            metrics.status = "disconnected".into();
            metrics.message = "WHOOP not found (ensure strap is awake)".into();
            metrics.emit(false);
            if sync_only {
                return 2;
            }
            tokio::select! {
                _ = &mut shutdown => break,
                _ = sleep(Duration::from_secs(6)) => continue,
            }
        };

        let addr = dev.address();
        target_addr = Some(addr);
        metrics.address = addr.to_string();
        metrics.device_name = dev
            .name()
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "WHOOP 4.0".into());
        metrics.status = "connecting".into();
        metrics.message = format!("Connecting to {}…", metrics.device_name);
        metrics.emit(false);

        if !dev.is_connected().await.unwrap_or(false) {
            if let Err(e) = dev.connect().await {
                // BlueZ often needs a brief LE scan after a device walks out of range and returns
                if let Ok(events) = adapter.discover_devices().await {
                    pin_mut!(events);
                    let scan_wait = sleep(Duration::from_secs(4));
                    pin_mut!(scan_wait);
                    loop {
                        tokio::select! {
                            _ = &mut shutdown => return 0,
                            _ = &mut scan_wait => break,
                            ev = events.next() => {
                                if matches!(ev, Some(bluer::AdapterEvent::DeviceAdded(a)) if a == addr) {
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Err(e2) = dev.connect().await {
                    metrics.status = "disconnected".into();
                    metrics.message = format!("Waiting for strap ({e2})");
                    metrics.emit(false);
                    let _ = e;
                    if sync_only {
                        return 1;
                    }
                    tokio::select! {
                        _ = &mut shutdown => break,
                        _ = sleep(Duration::from_secs(3)) => continue,
                    }
                }
            }
        }
        if !dev.is_paired().await.unwrap_or(false) {
            let _ = dev.pair().await;
        }

        let Some((cmd_write, notify_chars)) = find_chars(&dev).await else {
            metrics.status = "disconnected".into();
            metrics.message = "WHOOP 4.0 GATT service not ready".into();
            metrics.emit(false);
            let _ = dev.disconnect().await;
            sleep(Duration::from_secs(3)).await;
            continue;
        };

        // Subscribe to all 3 notify characteristics on a single merged stream
        let mut streams = SelectAll::new();
        for (idx, ch) in notify_chars {
            if let Ok(st) = ch.notify().await {
                streams.push(st.map(move |data| (idx, data)).boxed());
            }
        }

        let mut reassemblers = [
            FrameReassembler::default(),
            FrameReassembler::default(),
            FrameReassembler::default(),
        ];
        let mut seq: u8 = 1;

        // Initial metadata reads (paced so WHOOP 4.0 never drops rapid commands)
        let _ = write_cmd(
            &cmd_write,
            &build_command_frame(CMD_GET_BATTERY_LEVEL, seq, &[0x00]),
            true,
        )
        .await;
        seq = seq.wrapping_add(1);
        sleep(Duration::from_millis(250)).await;
        for cmd in [
            CMD_REPORT_VERSION_INFO,
            CMD_GET_EXTENDED_BATTERY_INFO,
            CMD_GET_CLOCK,
        ] {
            let _ = write_cmd(&cmd_write, &build_command_frame(cmd, seq, &[0x00]), false).await;
            seq = seq.wrapping_add(1);
            sleep(Duration::from_millis(180)).await;
        }

        // Historical offload (drains overnight / buffered history with persist-before-ACK)
        let mut strap_clock: Option<u32> = None;
        if do_sync {
            metrics.status = "syncing".into();
            metrics.message = "Syncing strap history…".into();
            metrics.emit(false);

            let _ = write_cmd(
                &cmd_write,
                &build_command_frame(CMD_TOGGLE_REALTIME_HR, seq, &[0x00]),
                false,
            )
            .await;
            seq = seq.wrapping_add(1);
            sleep(Duration::from_millis(250)).await;

            let _ = write_cmd(
                &cmd_write,
                &build_command_frame(CMD_SEND_HISTORICAL_DATA, seq, &[0x00]),
                true,
            )
            .await;
            seq = seq.wrapping_add(1);

            let mut pending_hist: Vec<SampleRow> = Vec::new();
            let sync_start = Instant::now();
            let mut last_rx = Instant::now();

            loop {
                if sync_start.elapsed() > Duration::from_secs(600) {
                    break;
                }
                let idle_wait = sleep(Duration::from_millis(5500));
                pin_mut!(idle_wait);
                tokio::select! {
                    _ = &mut shutdown => {
                        let _ = metrics.store.insert_samples(&pending_hist);
                        return 0;
                    }
                    _ = &mut idle_wait => {
                        if last_rx.elapsed() >= Duration::from_millis(5000) {
                            break;
                        }
                    }
                    item = streams.next() => {
                        let Some((idx, chunk)) = item else { break };
                        for frame in reassemblers[idx as usize].feed(&chunk) {
                            let Some(parsed) = parse_frame(&frame) else { continue };
                            match parsed {
                                ParsedFrame::Historical { timestamp, hr, rr, skin_contact } => {
                                    last_rx = Instant::now();
                                    if (UNIX_LO..=UNIX_HI).contains(&timestamp) && (25..=240).contains(&hr) {
                                        pending_hist.push(SampleRow {
                                            unix: timestamp as i64,
                                            hr: hr as i32,
                                            rr_json: serde_json::to_string(&rr).unwrap_or_else(|_| "[]".into()),
                                            skin_contact,
                                            source: "history",
                                        });
                                    }
                                }
                                ParsedFrame::Metadata { meta_type, end_data } => {
                                    last_rx = Instant::now();
                                    if meta_type == META_HISTORY_END {
                                        if !pending_hist.is_empty() {
                                            let batch = std::mem::take(&mut pending_hist);
                                            if let Ok(n) = metrics.store.insert_samples(&batch) {
                                                metrics.synced_this_run += n;
                                                metrics.total_samples = metrics.store.total_samples();
                                                metrics.message = format!("Synced {} records…", metrics.synced_this_run);
                                                metrics.emit(false);
                                            }
                                        }
                                        if let Some(ed) = end_data {
                                            let _ = write_cmd(&cmd_write, &build_history_ack_frame(&ed, seq), true).await;
                                            seq = seq.wrapping_add(1);
                                        }
                                    } else if meta_type == META_HISTORY_COMPLETE {
                                        if !pending_hist.is_empty() {
                                            let batch = std::mem::take(&mut pending_hist);
                                            let _ = metrics.store.insert_samples(&batch);
                                        }
                                        break;
                                    }
                                }
                                ParsedFrame::Clock(c) => strap_clock = Some(c),
                                other => {
                                    metrics.apply(other);
                                }
                            }
                        }
                    }
                }
            }
            if !pending_hist.is_empty() {
                let batch = std::mem::take(&mut pending_hist);
                if let Ok(n) = metrics.store.insert_samples(&batch) {
                    metrics.synced_this_run += n;
                }
            }
            metrics.refresh_analytics(true);
            let recent = metrics.store.recent_hr_series(90);
            if !recent.is_empty() {
                metrics.hr_history = recent.into();
            }
        }

        // Sync strap RTC if drifted > 60s
        let wall = now_unix() as u32;
        if let Some(clk) = strap_clock {
            if wall.abs_diff(clk) > 60 {
                let _ = write_cmd(&cmd_write, &build_set_clock_frame(wall, seq), true).await;
                seq = seq.wrapping_add(1);
            }
        }

        if sync_only {
            metrics.status = "connected".into();
            metrics.message = format!("Sync complete ({} stored)", metrics.total_samples);
            metrics.emit(true);
            return 0;
        }

        // Enter live low-latency streaming mode (respecting Low-Power mode)
        metrics.status = "connected".into();
        metrics.message = "Connected".into();
        metrics.emit(true);

        let mut hr_streaming = !is_low_power() || is_popup_open();
        let _ = write_cmd(
            &cmd_write,
            &build_command_frame(
                CMD_TOGGLE_REALTIME_HR,
                seq,
                &[if hr_streaming { 0x01 } else { 0x00 }],
            ),
            false,
        )
        .await;
        seq = seq.wrapping_add(1);

        let mut control_interval = tokio::time::interval(Duration::from_millis(250));
        control_interval.tick().await;
        let mut health_interval = tokio::time::interval(Duration::from_secs(3));
        health_interval.tick().await;
        let mut batt_interval = tokio::time::interval(Duration::from_secs(300));
        batt_interval.tick().await;

        loop {
            tokio::select! {
                _ = &mut shutdown => {
                    let _ = write_cmd(&cmd_write, &build_command_frame(CMD_TOGGLE_REALTIME_HR, seq, &[0x00]), false).await;
                    metrics.flush_live_batch(true);
                    metrics.status = "disconnected".into();
                    metrics.message = "Stopped".into();
                    metrics.emit(true);
                    return 0;
                }
                _ = control_interval.tick() => {
                    let want_hr = !is_low_power() || is_popup_open();
                    if want_hr != hr_streaming {
                        hr_streaming = want_hr;
                        let _ = write_cmd(
                            &cmd_write,
                            &build_command_frame(
                                CMD_TOGGLE_REALTIME_HR,
                                seq,
                                &[if hr_streaming { 0x01 } else { 0x00 }],
                            ),
                            false,
                        )
                        .await;
                        seq = seq.wrapping_add(1);
                        metrics.emit(false);
                    }
                }
                _ = health_interval.tick() => {
                    if !dev.is_connected().await.unwrap_or(false) {
                        break;
                    }
                }
                _ = batt_interval.tick() => {
                    if !dev.is_connected().await.unwrap_or(false) {
                        break;
                    }
                    let _ = write_cmd(&cmd_write, &build_command_frame(CMD_GET_BATTERY_LEVEL, seq, &[0x00]), false).await;
                    seq = seq.wrapping_add(1);
                }
                item = streams.next() => {
                    let Some((idx, chunk)) = item else { break };
                    let mut changed = false;
                    for frame in reassemblers[idx as usize].feed(&chunk) {
                        if let Some(parsed) = parse_frame(&frame) {
                            let is_tap = matches!(parsed, ParsedFrame::DoubleTap);
                            if metrics.apply(parsed) && !is_tap {
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        metrics.emit(false);
                    }
                }
            }
        }

        metrics.flush_live_batch(true);
        metrics.status = "disconnected".into();
        metrics.message = "Reconnecting…".into();
        metrics.emit(true);

        tokio::select! {
            _ = &mut shutdown => break,
            _ = sleep(Duration::from_secs(3)) => {}
        }
    }

    metrics.flush_live_batch(true);
    metrics.status = "disconnected".into();
    metrics.message = "Stopped".into();
    metrics.emit(true);
    0
}

async fn run_buzz(addr_arg: Option<String>) -> i32 {
    let saved = load_saved_state();
    let target_addr: Option<Address> = addr_arg
        .as_deref()
        .or(if saved.address.is_empty() {
            None
        } else {
            Some(saved.address.as_str())
        })
        .and_then(|s| s.parse().ok());

    let Ok(session) = bluer::Session::new().await else {
        return 1;
    };
    let Ok(adapter) = session.default_adapter().await else {
        return 1;
    };
    let Some(dev) = find_whoop_device(&adapter, target_addr).await else {
        return 2;
    };
    if !dev.is_connected().await.unwrap_or(false) && dev.connect().await.is_err() {
        return 1;
    }
    let Some((cmd_write, _)) = find_chars(&dev).await else {
        return 1;
    };
    let _ = write_cmd(&cmd_write, &build_buzz_frame(1, 2, 3), true).await;
    0
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("");
    let mut addr: Option<String> = None;
    let mut no_sync = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--address" if i + 1 < args.len() => {
                addr = Some(args[i + 1].clone());
                i += 2;
            }
            "--no-sync" => {
                no_sync = true;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if let Err(err) = private_state::prepare(&state_dir()) {
        eprintln!("cannot secure NOOP state: {err}");
        std::process::exit(1);
    }

    let code = match cmd {
        "stream" => run_stream(addr, !no_sync, false).await,
        "sync" => run_stream(addr, true, true).await,
        "buzz" => run_buzz(addr).await,
        "gesture" => {
            if let Some(act) = args.get(1) {
                set_double_tap_action(act)
            } else {
                println!("{}", get_double_tap_action());
                0
            }
        }
        "lowpower" => {
            let on = matches!(args.get(1).map(|s| s.as_str()), Some("on" | "1" | "true"));
            set_flag_file(low_power_file(), on)
        }
        "popup" => {
            let on = matches!(args.get(1).map(|s| s.as_str()), Some("open" | "on" | "1"));
            set_flag_file(popup_open_file(), on)
        }
        _ => {
            eprintln!("Usage: noop-whoop <stream|sync|buzz|gesture|lowpower|popup> [--address MAC] [--no-sync]");
            0
        }
    };
    std::process::exit(code);
}
