use crate::{
    Result, fail,
    plan::{Plan, apply_counts, digest},
    provider::{export, invoke, path_str},
    settings::{Counters, Settings, Source, safe_component},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const JOURNAL: &str = ".pending-ride.json";

fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("missing destination directory")?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Deserialize, Serialize)]
struct Pending {
    stage: PathBuf,
    destination: PathBuf,
    id: String,
    before: String,
    after_yaml: String,
    #[serde(default)]
    visits: Option<crate::visits::Append>,
}

// The caller holds the archive directory's OS lock until all three changes finish.
pub fn recover(root: &Path) -> Result<()> {
    let journal = root.join(JOURNAL);
    if !journal.try_exists()? {
        return Ok(());
    }
    let p: Pending = serde_json::from_reader(File::open(&journal)?)?;
    let mut parts = p.destination.iter();
    let year = parts.next().and_then(|s| s.to_str()).unwrap_or("");
    let stem = parts.next().and_then(|s| s.to_str()).unwrap_or("");
    if year.len() != 4
        || !year.bytes().all(|b| b.is_ascii_digit())
        || !safe_component(stem)
        || parts.next().is_some()
        || p.stage.components().count() != 1
        || !p.stage.to_str().is_some_and(|s| s.starts_with(".ride-"))
    {
        return fail("invalid paths in pending ride journal");
    }
    let dest = root.join(&p.destination);
    let stage = root.join(&p.stage);
    let counter_file = root.join("counters.yaml");
    let current = fs::read(&counter_file)?;
    if digest(&current) != p.before && current != p.after_yaml.as_bytes() {
        return fail(
            "counters.yaml changed during pending commit; restore the expected copy before recovery",
        );
    }
    let published = dest.try_exists()?;
    let folder = if published { &dest } else { &stage };
    let ride: Value = serde_json::from_reader(File::open(folder.join("ride.json"))?)?;
    let filename = ride["filename"]
        .as_str()
        .ok_or("pending ride has no filename")?;
    if ride["bryton_id"] != p.id
        || filename.strip_suffix(".fit") != Some(stem)
        || !folder.join(filename).is_file()
    {
        return fail("pending ride identity or artifact does not match the journal");
    }
    if !published {
        fs::rename(&stage, &dest)?;
        File::open(dest.parent().ok_or("missing year")?)?.sync_all()?;
    }
    if let Some(append) = p.visits {
        append.finish(root)?;
    }
    if current != p.after_yaml.as_bytes() {
        atomic(&counter_file, p.after_yaml.as_bytes())?;
    }
    fs::remove_file(journal)?;
    File::open(root)?.sync_all()?;
    Ok(())
}

pub fn completed(
    root: &Path,
    mut observe: impl FnMut(&Value) -> Result<()>,
) -> Result<HashMap<String, PathBuf>> {
    if root.join(JOURNAL).try_exists()? {
        return fail(
            "pending archive transaction; run fit-archive run to recover, then preview again",
        );
    }
    let mut map = HashMap::new();
    for year in fs::read_dir(root)? {
        let year = year?;
        let name = year.file_name();
        if name.len() != 4
            || !name.to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            || !year.file_type()?.is_dir()
        {
            continue;
        }
        for dir in fs::read_dir(year.path())? {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            let manifest = dir.path().join("ride.json");
            if !manifest.try_exists()? {
                continue;
            }
            let ride: Value = serde_json::from_reader(File::open(&manifest)?)?;
            observe(&ride)?;
            let id = ride["bryton_id"]
                .as_str()
                .ok_or("ride.json missing bryton_id")?;
            let name = ride["filename"]
                .as_str()
                .filter(|s| safe_component(s))
                .ok_or("invalid filename in ride.json")?;
            let path = dir.path().join(name);
            if !path.is_file() || map.insert(id.into(), path).is_some() {
                return fail(format!("inconsistent archive at {}", manifest.display()));
            }
        }
    }
    Ok(map)
}

fn file_hash(path: &Path) -> Result<String> {
    let mut sha = Sha256::new();
    io::copy(&mut File::open(path)?, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

fn apple_original(cfg: &Settings) -> Result<(PathBuf, String)> {
    let original = cfg
        .apple_zip
        .as_ref()
        .ok_or("set tools.fit-query-apple.archive")?;
    let dir = cfg.root.join("sources/apple");
    fs::create_dir_all(&dir)?;
    let hash = file_hash(original)?;
    let path = dir.join(format!("{hash}.zip"));
    if path.try_exists()? {
        if file_hash(&path)? != hash {
            return fail("archived Apple ZIP digest mismatch");
        }
    } else {
        let mut tmp = NamedTempFile::new_in(&dir)?;
        io::copy(&mut File::open(original)?, &mut tmp)?;
        if file_hash(tmp.path())? != hash {
            return fail("Apple ZIP changed during copy");
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&path)?;
    }
    Ok((path, hash))
}
fn relative(base: &Path, path: &Path) -> Result<PathBuf> {
    Ok(path.strip_prefix(base)?.to_owned())
}

pub fn filename(name: &str) -> Result<String> {
    if !safe_component(name) || name.len() > 255 {
        return fail("enter one filename without a directory");
    }
    let name = if name.ends_with(".fit") {
        name.to_string()
    } else {
        format!("{name}.fit")
    };
    if name.len() > 255 {
        return fail("filename is too long");
    }
    Ok(name)
}
pub fn destination(cfg: &Settings, plan: &Plan, name: &str) -> PathBuf {
    cfg.root
        .join(&plan.date[..4])
        .join(name.strip_suffix(".fit").unwrap_or(name))
}

pub fn commit(
    cfg: &Settings,
    data: &Counters,
    history: &crate::visits::History,
    plan: &Plan,
    name: &str,
    offline: bool,
) -> Result<PathBuf> {
    if !plan.issues.is_empty() {
        return fail("ride has unresolved issues");
    }
    let root = &cfg.root;
    let dest = destination(cfg, plan, name);
    if dest.try_exists()? {
        return fail(format!("destination exists: {}", dest.display()));
    }
    let counter_file = root.join("counters.yaml");
    let before = fs::read(&counter_file)?;
    let fresh = Counters::read(root)?;
    if serde_json::to_value(&fresh)? != serde_json::to_value(data)? {
        return fail("counters changed; preview again");
    }
    let stage = tempfile::Builder::new().prefix(".ride-").tempdir_in(root)?;
    let temp = stage.path();
    let (primary, sha) = export(
        "fit-query-files",
        &plan.bryton.id,
        &temp.join("sources/bryton"),
        &[],
    )?;
    if sha != plan.bryton.id {
        return fail("Bryton original changed");
    }
    let mut artifacts = vec![
        json!({"source":"bryton","id":plan.bryton.id,"path":relative(temp,&primary)?,"sha256":sha,"origin":crate::backup::origin(cfg,plan.bryton.path.as_deref())}),
    ];
    let mut previous = primary;
    let output = temp.join(name);
    let derived = temp.join("derived");
    let mut intermediates = vec![];
    if !cfg.sources.is_empty() {
        fs::create_dir(&derived)?;
    }
    for (i, (spec, matched)) in cfg.sources.iter().zip(&plan.sources).enumerate() {
        let selected = matched
            .selected
            .as_ref()
            .ok_or("missing selected activity")?;
        let id = &selected.id;
        let kind = spec.kind();
        let mut zip = None;
        let (overlay, hash) = match spec {
            Source::Apple { .. } => {
                let (original, checksum) = apple_original(cfg)?;
                let exported = export(
                    "fit-query-apple",
                    id,
                    &derived,
                    &["--archive", path_str(&original)?],
                )?;
                zip = Some(json!({"path":relative(root,&original)?,"sha256":checksum}));
                let path = derived.join("apple-watch.fit");
                fs::rename(exported.0, &path)?;
                (path, exported.1)
            }
            Source::Garmin { dir: Some(dir), .. } => export(
                "fit-query-files",
                id,
                &temp.join("sources/garmin"),
                &["--dir", path_str(dir)?],
            )?,
            Source::Garmin { .. } => export(
                "fit-query-garmin",
                id,
                &temp.join("sources/garmin"),
                if offline { &["--offline"] } else { &[] },
            )?,
        };
        if selected.sha256.as_ref() != Some(&hash) {
            return fail(format!("{kind} changed after preview; run plan again"));
        }
        artifacts.push(json!({"source":kind,"id":id,"path":relative(temp,&overlay)?,"sha256":hash,"streams":spec.streams(),"original_zip":zip}));
        let mut check = vec!["inspect", path_str(&overlay)?];
        let out = if i + 1 == cfg.sources.len() {
            output.clone()
        } else {
            derived.join(format!("{:02}-bryton-{kind}.fit", i + 1))
        };
        let mut merge = vec![
            "--primary",
            path_str(&previous)?,
            "--overlay",
            path_str(&overlay)?,
            "--out",
            path_str(&out)?,
            "--json",
        ];
        for stream in spec.streams() {
            check.extend(["--stream", stream]);
            merge.extend(["--stream", stream]);
        }
        invoke("fit-inspector", &check, None)?;
        invoke("fit-merge", &merge, None)?;
        if out != output {
            intermediates.push(relative(temp, &out)?);
        }
        previous = out;
    }
    if cfg.sources.is_empty() {
        fs::copy(previous, &output)?;
    }
    invoke("fit-inspector", &["inspect", path_str(&output)?], None)?;
    let record = json!({"bryton_id":plan.bryton.id,"start_utc":plan.bryton.start_utc,"end_utc":plan.bryton.end_utc,
        "filename":name,"places":plan.places,"sources":artifacts,"intermediates":intermediates,"sha256":file_hash(&output)?});
    atomic(
        &temp.join("ride.json"),
        &serde_json::to_vec_pretty(&record)?,
    )?;
    let mut updated = data.clone();
    apply_counts(&mut updated, &plan.places);
    let after_yaml = if updated
        .places
        .iter()
        .zip(&data.places)
        .all(|(a, b)| a.count == b.count)
    {
        String::from_utf8(before.clone())?
    } else {
        serde_yaml_ng::to_string(&updated)?
    };
    if fs::read(&counter_file)? != before {
        return fail("counters.yaml changed; preview again");
    }
    fs::create_dir_all(dest.parent().ok_or("missing year")?)?;
    let pending = Pending {
        stage: relative(root, temp)?,
        destination: relative(root, &dest)?,
        id: plan.bryton.id.clone(),
        visits: history.append_for(root, plan, &relative(root, &dest.join("ride.json"))?)?,
        before: digest(&before),
        after_yaml,
    };
    // Retain the stage once its name can be observed in the journal.
    let stage_path = stage.keep();
    if let Err(e) = atomic(&root.join(JOURNAL), &serde_json::to_vec(&pending)?) {
        if !root.join(JOURNAL).try_exists()? {
            fs::remove_dir_all(stage_path)?;
        }
        return Err(e);
    }
    recover(root)?;
    Ok(dest.join(name))
}
