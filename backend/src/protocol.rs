use uuid::Uuid;

// WHOOP 4.0 ("Harvard") GATT UUIDs
pub const WHOOP4_SERVICE: Uuid = Uuid::from_u128(0x61080001_8d6d_82b8_614a_1c8cb0f8dcc6);
pub const WHOOP4_CMD_WRITE: Uuid = Uuid::from_u128(0x61080002_8d6d_82b8_614a_1c8cb0f8dcc6);
pub const WHOOP4_CMD_NOTIFY: Uuid = Uuid::from_u128(0x61080003_8d6d_82b8_614a_1c8cb0f8dcc6);
pub const WHOOP4_EVENT_NOTIFY: Uuid = Uuid::from_u128(0x61080004_8d6d_82b8_614a_1c8cb0f8dcc6);
pub const WHOOP4_DATA_NOTIFY: Uuid = Uuid::from_u128(0x61080005_8d6d_82b8_614a_1c8cb0f8dcc6);

// PacketType enum
pub const PKT_COMMAND: u8 = 35;
pub const PKT_COMMAND_RESPONSE: u8 = 36;
pub const PKT_REALTIME_DATA: u8 = 40;
pub const PKT_HISTORICAL_DATA: u8 = 47;
pub const PKT_EVENT: u8 = 48;
pub const PKT_METADATA: u8 = 49;

// MetadataType enum
pub const META_HISTORY_END: u8 = 2;
pub const META_HISTORY_COMPLETE: u8 = 3;

// CommandNumber enum
pub const CMD_TOGGLE_REALTIME_HR: u8 = 3;
pub const CMD_REPORT_VERSION_INFO: u8 = 7;
pub const CMD_SET_CLOCK: u8 = 10;
pub const CMD_GET_CLOCK: u8 = 11;
pub const CMD_SEND_HISTORICAL_DATA: u8 = 22;
pub const CMD_HISTORICAL_DATA_RESULT: u8 = 23;
pub const CMD_GET_BATTERY_LEVEL: u8 = 26;
pub const CMD_RUN_HAPTICS_PATTERN: u8 = 79;
pub const CMD_GET_EXTENDED_BATTERY_INFO: u8 = 98;

// EventNumber enum
pub const EV_BATTERY_LEVEL: u8 = 3;
pub const EV_CHARGING_ON: u8 = 7;
pub const EV_CHARGING_OFF: u8 = 8;
pub const EV_WRIST_ON: u8 = 9;
pub const EV_WRIST_OFF: u8 = 10;
pub const EV_DOUBLE_TAP: u8 = 14;

pub const UNIX_LO: u32 = 1_700_000_000;
pub const UNIX_HI: u32 = 1_950_000_000;

const fn make_crc8_table() -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u8;
        let mut bit = 0;
        while bit < 8 {
            c = if (c & 0x80) != 0 {
                (c << 1) ^ 0x07
            } else {
                c << 1
            };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

static CRC8_TABLE: [u8; 256] = make_crc8_table();

pub fn crc8(data: &[u8]) -> u8 {
    let mut c = 0u8;
    for &b in data {
        c = CRC8_TABLE[(c ^ b) as usize];
    }
    c
}

pub fn crc32(data: &[u8]) -> u32 {
    crc32fast::hash(data)
}

pub fn build_command_frame(cmd: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut inner = Vec::with_capacity(3 + payload.len());
    inner.push(PKT_COMMAND);
    inner.push(seq);
    inner.push(cmd);
    inner.extend_from_slice(payload);

    let length = (inner.len() + 4) as u16;
    let len_bytes = length.to_le_bytes();
    let header_crc = crc8(&len_bytes);
    let trailer = crc32(&inner).to_le_bytes();

    let mut frame = Vec::with_capacity(4 + inner.len() + 4);
    frame.push(0xAA);
    frame.extend_from_slice(&len_bytes);
    frame.push(header_crc);
    frame.extend_from_slice(&inner);
    frame.extend_from_slice(&trailer);
    frame
}

pub fn build_buzz_frame(seq: u8, pattern: u8, loops: u8) -> Vec<u8> {
    build_command_frame(CMD_RUN_HAPTICS_PATTERN, seq, &[pattern, loops, 0, 0, 0])
}

pub fn build_set_clock_frame(now_unix: u32, seq: u8) -> Vec<u8> {
    let mut payload = [0u8; 9];
    payload[0..4].copy_from_slice(&now_unix.to_le_bytes());
    build_command_frame(CMD_SET_CLOCK, seq, &payload)
}

pub fn build_history_ack_frame(end_data: &[u8; 8], seq: u8) -> Vec<u8> {
    let mut payload = [0u8; 9];
    payload[0] = 0x01;
    payload[1..9].copy_from_slice(end_data);
    build_command_frame(CMD_HISTORICAL_DATA_RESULT, seq, &payload)
}

pub fn verify_frame(frame: &[u8]) -> bool {
    if frame.len() < 11 || frame[0] != 0xAA {
        return false;
    }
    let declared_len = u16::from_le_bytes([frame[1], frame[2]]) as usize;
    if crc8(&frame[1..3]) != frame[3] {
        return false;
    }
    if frame.len() != declared_len + 4 {
        return false;
    }
    let inner = &frame[4..frame.len() - 4];
    let expected = u32::from_le_bytes([
        frame[frame.len() - 4],
        frame[frame.len() - 3],
        frame[frame.len() - 2],
        frame[frame.len() - 1],
    ]);
    crc32(inner) == expected
}

pub fn history_end_data(frame: &[u8]) -> Option<[u8; 8]> {
    if frame.len() < 25 || frame[4] != PKT_METADATA || frame[6] != META_HISTORY_END {
        return None;
    }
    if !verify_frame(frame) {
        return None;
    }
    let mut out = [0u8; 8];
    out.copy_from_slice(&frame[17..25]);
    Some(out)
}

#[derive(Default)]
pub struct FrameReassembler {
    buf: Vec<u8>,
}

impl FrameReassembler {
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(chunk);
        let mut frames = Vec::new();
        loop {
            let Some(sof) = self.buf.iter().position(|&b| b == 0xAA) else {
                self.buf.clear();
                break;
            };
            if sof > 0 {
                self.buf.drain(..sof);
            }
            if self.buf.len() < 4 {
                break;
            }
            if crc8(&self.buf[1..3]) != self.buf[3] {
                self.buf.remove(0);
                continue;
            }
            let declared_len = u16::from_le_bytes([self.buf[1], self.buf[2]]) as usize;
            if !(7..=4096).contains(&declared_len) {
                self.buf.remove(0);
                continue;
            }
            let total = declared_len + 4;
            if self.buf.len() < total {
                break;
            }
            let candidate = &self.buf[..total];
            if verify_frame(candidate) {
                frames.push(candidate.to_vec());
                self.buf.drain(..total);
            } else {
                self.buf.remove(0);
            }
        }
        frames
    }
}

#[derive(Debug, PartialEq)]
pub enum ParsedFrame {
    RealtimeHr {
        hr: u8,
        rr: Vec<u16>,
    },
    Historical {
        timestamp: u32,
        hr: u8,
        rr: Vec<u16>,
        skin_contact: i32,
    },
    Metadata {
        meta_type: u8,
        end_data: Option<[u8; 8]>,
    },
    Battery {
        pct: Option<f64>,
        mv: Option<u16>,
        charging: Option<bool>,
    },
    Clock(u32),
    Version(String),
    Charging(bool),
    Wrist(bool),
    DoubleTap,
}

fn u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn parse_frame(frame: &[u8]) -> Option<ParsedFrame> {
    if !verify_frame(frame) {
        return None;
    }
    let pkt_type = frame[4];
    let payload_limit = frame.len() - 4;

    match pkt_type {
        PKT_REALTIME_DATA if payload_limit >= 14 => {
            let hr = frame[12];
            let rr_count = frame[13] as usize;
            let mut rr = Vec::with_capacity(rr_count);
            for i in 0..rr_count {
                let off = 14 + i * 2;
                if off + 2 <= payload_limit {
                    let v = u16_le(frame, off);
                    if (250..=2200).contains(&v) {
                        rr.push(v);
                    }
                }
            }
            Some(ParsedFrame::RealtimeHr { hr, rr })
        }
        PKT_HISTORICAL_DATA if payload_limit >= 23 => {
            let ver = frame[5];
            let timestamp = u32_le(frame, 11);
            let hr = frame[21];
            let rr_count = (frame[22] as usize).min(4);
            let mut rr = Vec::with_capacity(rr_count);
            for i in 0..rr_count {
                let off = 23 + i * 2;
                if off + 2 <= payload_limit {
                    let v = u16_le(frame, off);
                    if (250..=2200).contains(&v) {
                        rr.push(v);
                    }
                }
            }
            let skin_contact = if (ver == 12 || ver == 24) && payload_limit > 55 {
                frame[55] as i32
            } else if (25..=240).contains(&hr) {
                1
            } else {
                0
            };
            Some(ParsedFrame::Historical {
                timestamp,
                hr,
                rr,
                skin_contact,
            })
        }
        PKT_METADATA if payload_limit >= 7 => {
            let meta_type = frame[6];
            let end_data = if meta_type == META_HISTORY_END {
                history_end_data(frame)
            } else {
                None
            };
            Some(ParsedFrame::Metadata {
                meta_type,
                end_data,
            })
        }
        PKT_COMMAND_RESPONSE if payload_limit >= 9 => {
            let resp_cmd = frame[6];
            let pay = &frame[7..payload_limit];
            match resp_cmd {
                CMD_GET_BATTERY_LEVEL if pay.len() >= 4 => {
                    let raw = u16_le(pay, 2);
                    if raw <= 1100 {
                        return Some(ParsedFrame::Battery {
                            pct: Some((raw as f64) / 10.0),
                            mv: None,
                            charging: None,
                        });
                    }
                    None
                }
                CMD_GET_CLOCK if pay.len() >= 6 => Some(ParsedFrame::Clock(u32_le(pay, 2))),
                CMD_GET_EXTENDED_BATTERY_INFO if pay.len() >= 9 => {
                    let mv = u16_le(pay, 7);
                    if (2800..=4500).contains(&mv) {
                        return Some(ParsedFrame::Battery {
                            pct: None,
                            mv: Some(mv),
                            charging: None,
                        });
                    }
                    None
                }
                CMD_REPORT_VERSION_INFO if pay.len() >= 31 => {
                    let mut buf = [0u8; 35];
                    let n = pay.len().min(35);
                    buf[..n].copy_from_slice(&pay[..n]);
                    let v = format!(
                        "{}.{}.{}.{}",
                        u32_le(&buf, 3),
                        u32_le(&buf, 7),
                        u32_le(&buf, 11),
                        u32_le(&buf, 15)
                    );
                    Some(ParsedFrame::Version(v))
                }
                _ => None,
            }
        }
        PKT_EVENT if payload_limit >= 12 => match frame[6] {
            EV_BATTERY_LEVEL if payload_limit >= 19 => {
                let raw = u16_le(frame, 17);
                let pct = if raw <= 1100 {
                    Some((raw as f64) / 10.0)
                } else {
                    None
                };
                let mv = if payload_limit >= 23 {
                    let v = u16_le(frame, 21);
                    if (2800..=4500).contains(&v) {
                        Some(v)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let charging = if payload_limit >= 27 && frame[26] <= 1 {
                    Some((frame[26] & 1) != 0)
                } else {
                    None
                };
                Some(ParsedFrame::Battery { pct, mv, charging })
            }
            EV_CHARGING_ON => Some(ParsedFrame::Charging(true)),
            EV_CHARGING_OFF => Some(ParsedFrame::Charging(false)),
            EV_WRIST_ON => Some(ParsedFrame::Wrist(true)),
            EV_WRIST_OFF => Some(ParsedFrame::Wrist(false)),
            EV_DOUBLE_TAP => Some(ParsedFrame::DoubleTap),
            _ => None,
        },
        _ => None,
    }
}

pub fn rmssd_sequential(rr_ms: &[u16]) -> Option<f64> {
    if rr_ms.len() < 4 {
        return None;
    }
    let mut glitch = vec![false; rr_ms.len()];
    for i in 1..rr_ms.len() {
        let prev = rr_ms[i - 1] as f64;
        let cur = rr_ms[i] as f64;
        if prev <= 0.0 || (cur - prev).abs() > 0.30 * prev {
            glitch[i] = true;
        }
    }
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;
    for i in 1..rr_ms.len() {
        if !glitch[i - 1] && !glitch[i] {
            let d = (rr_ms[i] as f64) - (rr_ms[i - 1] as f64);
            sum_sq += d * d;
            count += 1;
        }
    }
    if count < 3 {
        return None;
    }
    Some(((sum_sq / count as f64).sqrt() * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_framing_and_reassembly() {
        let f = build_command_frame(CMD_GET_BATTERY_LEVEL, 1, &[0x00]);
        assert!(verify_frame(&f));
        let mut r = FrameReassembler::default();
        let mut part1 = vec![0x00, 0xFF];
        part1.extend_from_slice(&f[..5]);
        assert!(r.feed(&part1).is_empty());
        let out = r.feed(&f[5..]);
        assert_eq!(out, vec![f]);
    }

    #[test]
    fn test_realtime_and_double_tap() {
        // REALTIME_DATA
        let mut inner = vec![PKT_REALTIME_DATA, 0x01];
        inner.extend_from_slice(&1_750_000_000u32.to_le_bytes());
        inner.extend_from_slice(&0u16.to_le_bytes());
        inner.push(72);
        inner.push(2);
        inner.extend_from_slice(&830u16.to_le_bytes());
        inner.extend_from_slice(&860u16.to_le_bytes());
        let len_b = ((inner.len() + 4) as u16).to_le_bytes();
        let mut frame = vec![0xAA, len_b[0], len_b[1], crc8(&len_b)];
        frame.extend_from_slice(&inner);
        frame.extend_from_slice(&crc32(&inner).to_le_bytes());
        assert_eq!(
            parse_frame(&frame),
            Some(ParsedFrame::RealtimeHr {
                hr: 72,
                rr: vec![830, 860]
            })
        );

        // EVENT DOUBLE_TAP
        let mut e_inner = vec![PKT_EVENT, 0x02, EV_DOUBLE_TAP, 0x00];
        e_inner.extend_from_slice(&1_750_000_000u32.to_le_bytes());
        let e_len = ((e_inner.len() + 4) as u16).to_le_bytes();
        let mut e_frame = vec![0xAA, e_len[0], e_len[1], crc8(&e_len)];
        e_frame.extend_from_slice(&e_inner);
        e_frame.extend_from_slice(&crc32(&e_inner).to_le_bytes());
        assert_eq!(parse_frame(&e_frame), Some(ParsedFrame::DoubleTap));
    }

    #[test]
    fn test_rmssd() {
        let v = rmssd_sequential(&[820, 860, 810, 855, 830, 875]).unwrap();
        assert!((30.0..=55.0).contains(&v));
    }
}
