//! The JSONL keeps the user's original bytes. The journal owns only its new tail.
use crate::{
    Result, fail,
    plan::{Plan, Visit, digest},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const FILE: &str = "place-visits.jsonl";

#[derive(Deserialize, Serialize)]
struct Entry {
    place_id: String,
    place_name: String,
    date: Date,
    count: u64,
    source: String,
    activity_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ride_path: Option<PathBuf>,
}

type Day = (String, Date);

#[derive(Default)]
pub struct History {
    days: HashMap<Day, u64>,
    legacy: HashMap<String, Vec<(Date, Date, u64)>>,
    highest: HashMap<String, u64>,
    archive_rows: HashSet<(Day, String)>,
    pub reserved: HashSet<PathBuf>,
    revision: String,
}

fn bytes(root: &Path) -> Result<Vec<u8>> {
    let path = root.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => Ok(fs::read(path)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.into()),
        _ => fail(format!("{FILE} must be a regular file")),
    }
}

impl History {
    pub fn load(root: &Path) -> Result<Self> {
        let raw = bytes(root)?;
        let mut history = Self {
            revision: digest(&raw),
            ..Self::default()
        };
        for (i, line) in std::str::from_utf8(&raw)?.lines().enumerate() {
            let row: Entry =
                serde_json::from_str(line).map_err(|e| format!("{FILE} line {}: {e}", i + 1))?;
            let key = (row.place_id.clone(), row.date);
            if row.count == 0
                || row.place_name.trim().is_empty()
                || row.place_id.trim().is_empty()
                || row.activity_id.trim().is_empty()
                || !matches!(row.source.as_str(), "strava" | "archive")
                || history.days.get(&key).is_some_and(|&n| n != row.count)
            {
                return fail(format!(
                    "{FILE} line {}: invalid visit or conflicting daily number",
                    i + 1
                ));
            }
            history.remember(&row.place_id, row.date, row.count);
            if row.source == "archive" {
                history.archive_rows.insert((key, row.activity_id));
            }
        }
        Ok(history)
    }

    // Older receipts contain one number per ride and no per-sample visit dates.
    pub fn observe_legacy(&mut self, ride: &Value, zone: &TimeZone) -> Result<()> {
        let Some(places) = ride["places"].as_array() else {
            return Ok(());
        };
        for p in places.iter().filter(|p| p.get("date").is_none()) {
            let local = |field: &str| -> Result<Date> {
                let stamp: Timestamp = ride[field]
                    .as_str()
                    .ok_or("missing legacy ride time")?
                    .parse()?;
                Ok(stamp.to_zoned_datetime(zone.clone()).date())
            };
            self.legacy
                .entry(p["id"].as_str().ok_or("missing legacy place ID")?.into())
                .or_default()
                .push((
                    local("start_utc")?,
                    local("end_utc")?,
                    p["count"].as_u64().ok_or("missing legacy count")?,
                ));
        }
        Ok(())
    }

    pub fn reload(&mut self, root: &Path) -> Result<()> {
        let mut fresh = Self::load(root)?;
        fresh.legacy = std::mem::take(&mut self.legacy);
        *self = fresh;
        Ok(())
    }

    fn remember(&mut self, id: &str, date: Date, count: u64) {
        self.days.insert((id.to_owned(), date), count);
        let high = self.highest.entry(id.to_owned()).or_default();
        *high = (*high).max(count);
    }

    pub fn number(&self, id: &str, date: Date, next: &mut u64) -> Result<u64> {
        if let Some(n) = self.days.get(&(id.to_owned(), date)) {
            return Ok(*n);
        }
        if let Some(previous) = self.legacy.get(id) {
            let mut number = None;
            for &(start, end, count) in previous {
                if date < start || date > end {
                    continue;
                }
                if start != end {
                    return fail(format!(
                        "confirm {id} on {date} in place-visits.jsonl: legacy overnight receipt has no visit date"
                    ));
                }
                number = Some(number.map_or(count, |n: u64| n.min(count)));
            }
            if let Some(n) = number {
                *next = (*next).max(n);
                return Ok(n);
            }
        }
        *next = (*next)
            .max(*self.highest.get(id).unwrap_or(&0))
            .checked_add(1)
            .ok_or("counter overflow")?;
        Ok(*next)
    }

    pub fn project(&mut self, visits: &[Visit]) {
        for visit in visits {
            if let Some(n) = visit.count {
                self.remember(&visit.id, visit.date, n);
            }
        }
    }

    pub fn append_for(&self, root: &Path, plan: &Plan, receipt: &Path) -> Result<Option<Append>> {
        if plan.places.is_empty() {
            return Ok(None);
        }
        let before = bytes(root)?;
        if digest(&before) != self.revision {
            return fail(format!("{FILE} changed; preview again"));
        }
        let mut text = Vec::new();
        for v in &plan.places {
            if self
                .archive_rows
                .contains(&((v.id.clone(), v.date), plan.bryton.id.clone()))
            {
                continue;
            }
            if text.is_empty() && !before.is_empty() && !before.ends_with(b"\n") {
                text.push(b'\n');
            }
            let row = Entry {
                place_id: v.id.clone(),
                place_name: v.place_name.clone(),
                date: v.date,
                count: v.count.ok_or("unconfirmed visit")?,
                source: "archive".into(),
                activity_id: plan.bryton.id.clone(),
                ride_path: Some(receipt.into()),
            };
            serde_json::to_writer(&mut text, &row)?;
            text.push(b'\n');
        }
        Ok((!text.is_empty()).then(|| Append {
            offset: before.len(),
            before: self.revision.clone(),
            text: String::from_utf8(text).expect("JSON is UTF-8"),
        }))
    }
}

#[derive(Deserialize, Serialize)]
pub struct Append {
    offset: usize,
    before: String,
    text: String,
}

impl Append {
    pub fn finish(&self, root: &Path) -> Result<()> {
        let current = bytes(root)?;
        let Some((prefix, tail)) = current.split_at_checked(self.offset) else {
            return fail("visit log shortened during pending commit");
        };
        let expected = self.text.as_bytes();
        if digest(prefix) != self.before || !expected.starts_with(tail) {
            return fail(
                "place-visits.jsonl changed during pending commit; preserve edits and reconcile before recovery",
            );
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join(FILE))?;
        file.write_all(&expected[tail.len()..])?;
        file.sync_all()?;
        File::open(root)?.sync_all()?;
        Ok(())
    }
}
