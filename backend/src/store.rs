use std::collections::BTreeMap;
use std::path::Path;

use chrono::{Local, TimeZone};
use rusqlite::{params, Connection};

use crate::protocol::rmssd_sequential;

pub const DEFAULT_RESTING_HR: f64 = 58.0;
const DEFAULT_MAX_HR: f64 = 190.0;
const SLEEP_NEED_HOURS: f64 = 8.0;

pub struct SampleRow {
    pub unix: i64,
    pub hr: i32,
    pub rr_json: String,
    pub skin_contact: i32,
    pub source: &'static str,
}

#[derive(Debug, Clone)]
pub struct DailyAnalytics {
    pub resting_hr: f64,
    pub strain: Option<f64>,
    pub today_min: Option<i32>,
    pub today_max: Option<i32>,
    pub sleep_pct: Option<i32>,
    pub sleep_hours: Option<f64>,
    pub recovery_pct: Option<i32>,
    pub total_samples: i64,
}

pub struct WhoopStore {
    conn: Connection,
}

impl WhoopStore {
    pub fn open(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        crate::private_state::prepare_database(path)?;
        Ok(Self::from_connection(Connection::open(path)?)?)
    }

    fn from_connection(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS samples (
                unix INTEGER PRIMARY KEY,
                hr INTEGER,
                rr_json TEXT,
                skin_contact INTEGER,
                source TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS meta (
                k TEXT PRIMARY KEY,
                v TEXT
            );
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=NORMAL;",
        )?;
        Ok(Self { conn })
    }

    pub fn insert_samples(&mut self, rows: &[SampleRow]) -> rusqlite::Result<usize> {
        if rows.is_empty() {
            return Ok(0);
        }
        let tx = self.conn.transaction()?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO samples (unix, hr, rr_json, skin_contact, source) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for r in rows {
                count += stmt.execute(params![r.unix, r.hr, r.rr_json, r.skin_contact, r.source])?;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn total_samples(&self) -> i64 {
        self.conn
            .query_row("SELECT COUNT(*) FROM samples", [], |row| row.get(0))
            .unwrap_or(0)
    }

    pub fn recent_hr_series(&self, limit: usize) -> Vec<i32> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT hr FROM samples WHERE hr BETWEEN 25 AND 240 ORDER BY unix DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let mut out: Vec<i32> = stmt
            .query_map(params![limit as i64], |r| r.get(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .collect();
        out.reverse();
        out
    }

    pub fn compute_daily_analytics(&self, now_unix: i64) -> DailyAnalytics {
        let local_dt = Local
            .timestamp_opt(now_unix, 0)
            .single()
            .unwrap_or_else(Local::now);
        let midnight = local_dt
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|naive| Local.from_local_datetime(&naive).earliest())
            .map(|dt| dt.timestamp())
            .unwrap_or(now_unix - 86400);

        // Resting HR baseline from last 7 days (8th percentile)
        let mut week_hrs: Vec<i32> = self
            .conn
            .prepare(
                "SELECT hr FROM samples WHERE unix >= ?1 AND hr BETWEEN 32 AND 220 \
                 AND (skin_contact IS NULL OR skin_contact > 0)",
            )
            .ok()
            .and_then(|mut st| {
                st.query_map(params![now_unix - 7 * 86400], |r| r.get(0))
                    .ok()
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();

        let resting_hr = if week_hrs.len() >= 60 {
            week_hrs.sort_unstable();
            week_hrs[(week_hrs.len() * 8) / 100] as f64
        } else {
            DEFAULT_RESTING_HR
        };

        // 1. Daily Strain since local midnight
        let today_rows: Vec<(i64, i32)> = self
            .conn
            .prepare(
                "SELECT unix, hr FROM samples WHERE unix >= ?1 AND unix <= ?2 \
                 AND hr BETWEEN 32 AND 240 AND (skin_contact IS NULL OR skin_contact > 0) \
                 ORDER BY unix ASC",
            )
            .ok()
            .and_then(|mut st| {
                st.query_map(params![midnight, now_unix], |r| Ok((r.get(0)?, r.get(1)?)))
                    .ok()
                    .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();

        let mut strain = None;
        let mut today_min = None;
        let mut today_max = None;
        if today_rows.len() >= 10 {
            let mut min_v = i32::MAX;
            let mut max_v = i32::MIN;
            let mut load = 0.0f64;
            for (i, &(ts_i, hr_i)) in today_rows.iter().enumerate() {
                if hr_i < min_v {
                    min_v = hr_i;
                }
                if hr_i > max_v {
                    max_v = hr_i;
                }
                let dt_s = if i == 0 {
                    1.0
                } else {
                    ((ts_i - today_rows[i - 1].0) as f64).clamp(1.0, 60.0)
                };
                // WHOOP-style HR-zone cardiovascular load:
                // Sleeping / resting (<50% Max HR, ~95 bpm) contributes zero strain.
                let pct_max = (hr_i as f64) / DEFAULT_MAX_HR;
                let rate_per_min = if pct_max < 0.50 {
                    0.0
                } else if pct_max < 0.60 {
                    0.025
                } else if pct_max < 0.70 {
                    0.18
                } else if pct_max < 0.80 {
                    0.60
                } else if pct_max < 0.90 {
                    1.50
                } else {
                    3.20
                };
                load += (dt_s / 60.0) * rate_per_min;
            }
            today_min = Some(min_v);
            today_max = Some(max_v);
            let s = (4.2 * (load * 0.55).ln_1p()).min(21.0);
            strain = Some((s * 10.0).round() / 10.0);
        }

        // 2. Overnight Sleep detection (longest low-HR contiguous block >= 2h in last 24h)
        let sleep_rows: Vec<(i64, i32, String)> = self
            .conn
            .prepare(
                "SELECT unix, hr, COALESCE(rr_json, '[]') FROM samples \
                 WHERE unix >= ?1 AND unix <= ?2 AND hr BETWEEN 32 AND 200 \
                 AND (skin_contact IS NULL OR skin_contact > 0) ORDER BY unix ASC",
            )
            .ok()
            .and_then(|mut st| {
                st.query_map(params![now_unix - 24 * 3600, now_unix], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .ok()
                .map(|rows| rows.filter_map(Result::ok).collect())
            })
            .unwrap_or_default();

        let mut sleep_pct = None;
        let mut sleep_hours = None;
        let mut recovery_pct = None;

        if sleep_rows.len() >= 120 {
            let mut bins: BTreeMap<i64, Vec<(i32, Vec<u16>)>> = BTreeMap::new();
            for (ts, hr, rr_j) in sleep_rows {
                let rrs: Vec<u16> = if rr_j.len() > 2 {
                    serde_json::from_str(&rr_j).unwrap_or_default()
                } else {
                    Vec::new()
                };
                bins.entry(ts / 300).or_default().push((hr, rrs));
            }

            let thresh = resting_hr + 12.0;
            let mut best_run: Vec<i64> = Vec::new();
            let mut cur_run: Vec<i64> = Vec::new();
            for (&b, items) in &bins {
                let mean_hr = items.iter().map(|x| x.0 as f64).sum::<f64>() / items.len() as f64;
                if mean_hr <= thresh {
                    if let Some(&last) = cur_run.last() {
                        if b - last <= 3 {
                            cur_run.push(b);
                        } else {
                            if cur_run.len() > best_run.len() {
                                best_run = std::mem::take(&mut cur_run);
                            } else {
                                cur_run.clear();
                            }
                            cur_run.push(b);
                        }
                    } else {
                        cur_run.push(b);
                    }
                } else {
                    if cur_run.len() > best_run.len() {
                        best_run = std::mem::take(&mut cur_run);
                    } else {
                        cur_run.clear();
                    }
                }
            }
            if cur_run.len() > best_run.len() {
                best_run = cur_run;
            }

            if best_run.len() >= 24 {
                let hrs = ((best_run.len() as f64 * 5.0 / 60.0) * 100.0).round() / 100.0;
                let sp = ((hrs / SLEEP_NEED_HOURS) * 100.0).clamp(1.0, 100.0).round() as i32;
                sleep_hours = Some(hrs);
                sleep_pct = Some(sp);

                let mut sleep_hrs = Vec::new();
                let mut sleep_rrs = Vec::new();
                for b in &best_run {
                    if let Some(items) = bins.get(b) {
                        for (h, rrs) in items {
                            sleep_hrs.push(*h);
                            sleep_rrs.extend_from_slice(rrs);
                        }
                    }
                }
                sleep_hrs.sort_unstable();
                let sleep_rhr = if !sleep_hrs.is_empty() {
                    sleep_hrs[(sleep_hrs.len() * 20) / 100] as f64
                } else {
                    resting_hr
                };
                let sleep_hrv = rmssd_sequential(&sleep_rrs);
                let rhr_score = ((78.0 - sleep_rhr) / 28.0).clamp(0.0, 1.0);
                let sleep_score = (sp as f64 / 100.0).min(1.0);
                let rec = if let Some(hrv) = sleep_hrv {
                    let hrv_score = ((hrv.max(5.0).ln() - 2.6) / 2.0).clamp(0.0, 1.0);
                    (0.60 * hrv_score + 0.25 * rhr_score + 0.15 * sleep_score) * 100.0
                } else {
                    (0.60 * rhr_score + 0.40 * sleep_score) * 100.0
                };
                recovery_pct = Some(rec.clamp(1.0, 99.0).round() as i32);
            }
        }

        DailyAnalytics {
            resting_hr: (resting_hr * 10.0).round() / 10.0,
            strain,
            today_min,
            today_max,
            sleep_pct,
            sleep_hours,
            recovery_pct,
            total_samples: self.total_samples(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daily_analytics_honest_empty_vs_sleep() {
        let mut store = WhoopStore::from_connection(Connection::open_in_memory().unwrap()).unwrap();
        let now = chrono::Utc::now().timestamp();
        let short: Vec<SampleRow> = (0..120)
            .map(|i| SampleRow {
                unix: now - 600 + i * 5,
                hr: 72,
                rr_json: "[830]".into(),
                skin_contact: 1,
                source: "live",
            })
            .collect();
        store.insert_samples(&short).unwrap();
        let a_short = store.compute_daily_analytics(now);
        assert!(a_short.sleep_pct.is_none());
        assert!(a_short.recovery_pct.is_none());
        assert!(a_short.strain.is_some());

        let sleep_start = now - 8 * 3600;
        let sleep: Vec<SampleRow> = (0..840)
            .map(|i| SampleRow {
                unix: sleep_start + i * 30,
                hr: 52 + (i as i32 % 4),
                rr_json: format!("[{}]", 1050 + (i % 5) * 20),
                skin_contact: 1,
                source: "history",
            })
            .collect();
        store.insert_samples(&sleep).unwrap();
        let a_full = store.compute_daily_analytics(now);
        assert!(a_full.sleep_pct.unwrap() >= 80);
        assert!(a_full.recovery_pct.unwrap() >= 50);
    }
}
