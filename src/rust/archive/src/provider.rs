use crate::{
    Result, fail,
    settings::{Settings, Source},
};
use jiff::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub fn invoke(tool: &str, args: &[&str], input: Option<&Value>) -> Result<Value> {
    let sibling = env::current_exe()?.canonicalize()?.with_file_name(tool);
    let exe = if sibling.is_file() {
        sibling
    } else {
        PathBuf::from(tool)
    };
    let mut child = Command::new(exe)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("start {tool}: {e}"))?;
    if let Some(input) = input {
        let mut stdin = child.stdin.take().ok_or("missing child stdin")?;
        stdin.write_all(&serde_json::to_vec(input)?)?;
    }
    let output = child.wait_with_output()?;
    let parsed = serde_json::from_slice::<Value>(&output.stdout);
    if !output.status.success() {
        if let Ok(doc) = &parsed
            && doc["status"] == "partial"
            && doc["activities"].is_array()
        {
            eprintln!("{tool}: {}", doc["errors"]);
            return Ok(doc.clone());
        }
        let message = parsed
            .as_ref()
            .ok()
            .and_then(|v| v.get("errors").or(v.get("error")).or(v.get("message")))
            .map(Value::to_string)
            .unwrap_or_else(|| String::from_utf8_lossy(&output.stderr).trim().to_owned());
        return fail(format!("{tool} exited {}: {message}", output.status));
    }
    Ok(parsed.map_err(|e| format!("{tool}: invalid JSON output: {e}"))?)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Activity {
    pub id: String,
    pub start_utc: Timestamp,
    pub end_utc: Timestamp,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub device: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}
fn activities(result: Value) -> Result<Vec<Activity>> {
    Ok(serde_json::from_value(
        result
            .get("activities")
            .ok_or("query omitted activities")?
            .clone(),
    )?)
}
pub fn primaries(cfg: &Settings, date: Date, id: Option<&str>) -> Result<Vec<Activity>> {
    if let Some(id) = id {
        let doc = invoke("fit-query-files", &["read", "--id", id, "--json"], None)?;
        let dev = &doc["activity"]["device"];
        let device = format!("{}/{}", dev["manufacturer"], dev["product"]);
        if device != cfg.bryton_device {
            return fail("the selected ID is not the configured Bryton device");
        }
        return Ok(vec![serde_json::from_value(doc["activity"].clone())?]);
    }
    activities(invoke(
        "fit-query-files",
        &[
            "list",
            "--device",
            &cfg.bryton_device,
            "--date",
            &date.to_string(),
            "--json",
        ],
        None,
    )?)
}

pub fn candidates(
    cfg: &Settings,
    source: &Source,
    ride: &Activity,
    offline: bool,
) -> Result<Vec<Activity>> {
    let from = ride
        .start_utc
        .to_zoned_datetime(cfg.zone.clone())
        .date()
        .yesterday()?
        .to_string();
    let until = ride
        .end_utc
        .to_zoned_datetime(cfg.zone.clone())
        .date()
        .tomorrow()?
        .to_string();
    let mut args = vec!["list", "--from", &from, "--until", &until, "--json"];
    let matches = match source {
        Source::Garmin { dir: Some(dir), .. } => {
            args.extend(["--dir", path_str(dir)?]);
            activities(invoke("fit-query-files", &args, None)?)?
        }
        Source::Garmin {
            activity_id: Some(id),
            ..
        } => {
            let mut args = vec!["read", "--id", id, "--json"];
            if offline {
                args.push("--offline");
            }
            vec![serde_json::from_value(
                invoke("fit-query-garmin", &args, None)?["activity"].clone(),
            )?]
        }
        Source::Garmin { .. } => {
            if offline {
                return fail("offline Garmin requires a local dir or a cached activity_id");
            }
            activities(invoke("fit-query-garmin", &args, None)?)?
        }
        Source::Apple { source_name, .. } => {
            args.extend(["--source-name", source_name]);
            activities(invoke("fit-query-apple", &args, None)?)?
        }
    };
    Ok(matches
        .into_iter()
        .filter(|a| {
            // Local directories can contain originals from multiple manufacturers.
            if matches!(source, Source::Garmin { dir: Some(_), .. })
                && a.device.as_ref().and_then(|v| v["manufacturer"].as_u64()) != Some(1)
            {
                return false;
            }
            let start = a.start_utc.max(ride.start_utc).as_millisecond();
            let end = a.end_utc.min(ride.end_utc).as_millisecond();
            let longest = (a.end_utc.as_millisecond() - a.start_utc.as_millisecond())
                .max(ride.end_utc.as_millisecond() - ride.start_utc.as_millisecond());
            end > start && (end - start) as f64 >= cfg.min_overlap * longest as f64
        })
        .collect())
}
pub fn path_str(path: &Path) -> Result<&str> {
    Ok(path.to_str().ok_or("non-UTF8 path")?)
}

pub fn revision(source: &Source, selected: &Activity, offline: bool) -> Result<String> {
    if matches!(source, Source::Garmin { dir: Some(_), .. }) {
        return Ok(selected.id.clone());
    }
    if let Some(hash) = &selected.sha256 {
        return Ok(hash.clone());
    }
    let mut args = vec!["read", "--id", &selected.id, "--json"];
    let hash = match source {
        Source::Garmin { .. } => {
            if offline {
                args.push("--offline");
            }
            invoke("fit-query-garmin", &args, None)?["activity"]["sha256"].clone()
        }
        Source::Apple { .. } => invoke("fit-query-apple", &args, None)?["sha256"].clone(),
    };
    Ok(hash
        .as_str()
        .ok_or("source did not return a revision digest")?
        .into())
}

pub fn export(tool: &str, id: &str, out: &Path, extra: &[&str]) -> Result<(PathBuf, String)> {
    let mut args = vec!["export", "--id", id, "--out", path_str(out)?, "--json"];
    args.extend_from_slice(extra);
    let doc = invoke(tool, &args, None)?;
    let rows = doc["exports"].as_array().ok_or("query omitted exports")?;
    let [row] = rows.as_slice() else {
        return fail("expected exactly one export");
    };
    if row["id"] != id || !matches!(row["status"].as_str(), Some("exported" | "reused")) {
        return fail("unexpected export result");
    }
    let path = PathBuf::from(row["path"].as_str().ok_or("missing export path")?);
    Ok((
        path,
        row["sha256"]
            .as_str()
            .ok_or("missing export digest")?
            .to_owned(),
    ))
}
