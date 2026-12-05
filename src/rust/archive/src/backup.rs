use crate::{
    Result, backup_fs as files, fail, plan,
    provider::{invoke, path_str},
    settings::{Settings, safe_component},
    volume,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, IsTerminal},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c|
        matches!(c,std::path::Component::Normal(s) if s.to_str().is_some_and(safe_component)))
}

// An unavailable volume identity should keep the archive usable and disable later deletion.
pub fn origin(cfg: &Settings, selected: Option<&Path>) -> Value {
    let Some((base, source)) = cfg.device_dir.as_deref().zip(selected) else {
        return Value::Null;
    };
    let Ok(rel) = source.strip_prefix(base) else {
        return Value::Null;
    };
    if !safe_relative(rel) {
        return Value::Null;
    }
    let uuid = files::directory(base)
        .and_then(|f| volume::device_uuid(&f))
        .ok();
    json!({"relative_path":rel,"volume_uuid":uuid})
}

#[derive(Serialize)]
pub struct Report {
    pub status: &'static str,
    pub cleanup: &'static str,
    stage: &'static str,
    file: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    retry: String,
}
pub fn attempt(
    cfg: &Settings,
    output: &Path,
    id: &str,
    authorized: Option<&str>,
    manual: bool,
) -> Report {
    let mut report = Report {
        status: "pending",
        cleanup: "retained",
        stage: "receipt",
        file: output.to_owned(),
        destination: None,
        error: None,
        retry: format!("fit-archive backup --id {id}"),
    };
    if let Err(e) = perform(&mut report, cfg, output, id, authorized, manual) {
        if report.status == "pending" {
            report.status = "failed";
        }
        report.error = Some(e.to_string());
    }
    report
}

struct Original {
    file: File,
    name: String,
    model: String,
    entry: Value,
}
fn archived_original(r: &mut Report, cfg: &Settings, output: &Path, id: &str) -> Result<Original> {
    let ride = output.parent().ok_or("missing ride directory")?;
    let receipt: Value =
        serde_json::from_reader(files::regular(&files::directory(ride)?, "ride.json")?)?;
    if receipt["bryton_id"] != id
        || receipt["filename"].as_str() != output.file_name().and_then(|s| s.to_str())
    {
        return fail("archive receipt identity mismatch");
    }
    let sources = receipt["sources"].as_array().ok_or("missing sources")?;
    let mut primaries = sources.iter().filter(|s| s["source"] == "bryton");
    let entry = primaries.next().ok_or("missing Bryton receipt")?;
    if primaries.next().is_some() || entry["id"] != id || entry["sha256"] != id {
        return fail("expected one matching Bryton SHA-256 receipt");
    }
    let rel = Path::new(
        entry["path"]
            .as_str()
            .ok_or("missing Bryton artifact path")?,
    );
    let name = rel
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| safe_component(s))
        .ok_or("invalid original filename")?;
    if rel != Path::new("sources/bryton").join(name)
        || !rel
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fit"))
    {
        return fail("unexpected Bryton artifact path");
    }
    r.file = ride.join(rel);
    r.stage = "archive_sha256";
    let parent = r.file.parent().ok_or("missing archived source directory")?;
    let archive_dir = files::directory(parent)?;
    let mut archived = files::regular(&archive_dir, name)?;
    files::verify(&mut archived, id)?;
    r.stage = "identify_device";
    let read = invoke(
        "fit-query-files",
        &["--dir", path_str(parent)?, "read", "--id", id, "--json"],
        None,
    )?;
    let activity = &read["activity"];
    let device = &activity["device"];
    if activity["id"] != id
        || activity["path"].as_str() != r.file.to_str()
        || format!("{}/{}", device["manufacturer"], device["product"]) != cfg.bryton_device
    {
        return fail("archived FIT does not match the configured recording device");
    }
    let model = device["name"]
        .as_str()
        .filter(|s| safe_component(s))
        .ok_or("unrecognized or unsafe device name")?;
    Ok(Original {
        file: archived,
        name: name.into(),
        model: model.into(),
        entry: entry.clone(),
    })
}

fn device_path<'a>(entry: &'a Value, name: &'a str, uuid: &str) -> Result<&'a Path> {
    // Legacy receipts only recorded the original basename. Never search for alternatives.
    let device_rel = match entry.get("origin") {
        None => Path::new(name),
        Some(origin) => {
            if origin["volume_uuid"].as_str() != Some(uuid) {
                return fail(
                    "source volume differs from the recorded volume or has no recorded identity",
                );
            }
            let relative = Path::new(
                origin["relative_path"]
                    .as_str()
                    .ok_or("missing source location")?,
            );
            if !safe_relative(relative) || relative.file_name() != Some(std::ffi::OsStr::new(name))
            {
                return fail("invalid recorded source location");
            }
            relative
        }
    };
    Ok(device_rel)
}

fn locate_source(parent: &File, path: &Path, name: &str, id: &str) -> Result<Option<(File, bool)>> {
    let holding = path
        .parent()
        .unwrap()
        .join(format!(".fit-archive-cleanup-{id}"));
    let found = match files::regular(parent, name) {
        Ok(file) => (file, false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // Distinguish an absent file from an in-progress cleanup after a crash.
            match holding.symlink_metadata() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Ok(None);
                }
                Err(e) => return Err(e.into()),
                Ok(_) => {}
            }
            let h = files::directory(&holding)?;
            files::same_volume(&h, parent)?;
            match files::regular(&h, "original") {
                Ok(file) => (file, true),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Ok(None);
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(e) => return Err(e.into()),
    };
    Ok(Some(found))
}

fn perform(
    r: &mut Report,
    cfg: &Settings,
    output: &Path,
    id: &str,
    authorized: Option<&str>,
    manual: bool,
) -> Result<()> {
    let Some(root) = cfg.backup.as_deref() else {
        r.status = "not_configured";
        if manual {
            return fail("set tools.fit-archive.backup");
        }
        return Ok(());
    };
    let mut source = archived_original(r, cfg, output, id)?;
    let name = source.name.as_str();
    let model = source.model.as_str();
    let archive_path = r.file.clone();
    let destination = root.join(model).join(name);
    r.destination = Some(destination.clone());
    r.stage = "backup_directory";
    let backup_root = files::directory(root)?;
    if root.starts_with(&cfg.root)
        || cfg.root.starts_with(root)
        || cfg
            .device_dir
            .as_deref()
            .is_some_and(|d| root.starts_with(d) || d.starts_with(root))
    {
        return fail("backup, archive and device directories must be separate");
    }
    let mount = volume::inspect(&backup_root)?;
    if root.starts_with("/Volumes") && !mount.mount.starts_with("/Volumes") {
        return fail("backup volume is not mounted");
    }
    let authority = mount.cleanup_destination(root);
    if authorized.is_some() && authority != authorized {
        return fail("backup destination differs from --delete-source or is a sync-only location");
    }
    let backup_dir = files::child(&backup_root, model)?;
    files::same_volume(&backup_root, &backup_dir)?;
    r.stage = "copy";
    let mut saved = files::publish(&backup_dir, name, &mut source.file, id)?;
    r.stage = "backup_sha256";
    files::same_volume(&backup_dir, &saved)?;
    if files::same(&source.file, &saved)? {
        return fail("backup aliases the archived original");
    }
    if mount.share.is_some() {
        volume::uncached(&saved)?;
    }
    files::verify(&mut saved, id)?;
    if !files::same(
        &saved,
        &files::regular(&files::directory(destination.parent().unwrap())?, name)?,
    )? {
        return fail("backup path changed during read-back");
    }
    r.status = if mount.share.is_some() {
        "nas_verified"
    } else {
        "local_verified"
    };
    let Some(destination_label) = authority else {
        return Ok(());
    };
    if authorized.is_none() && !io::stdin().is_terminal() {
        r.cleanup = "awaiting_confirmation";
        return Ok(());
    }
    r.stage = "identify_source";
    let base = cfg
        .device_dir
        .as_deref()
        .ok_or("set tools.fit-query-files.dir to the mounted device directory")?;
    let displayed = source.entry["origin"]["relative_path"]
        .as_str()
        .map(Path::new)
        .filter(|p| safe_relative(p))
        .unwrap_or(Path::new(name));
    r.stage = "cleanup";
    let consent = match authorized {
        Some(_) => true,
        None if io::stdin().is_terminal() => plan::prompt(&format!(
            "Verified {destination_label}. Delete {} from device? [y/N] ",
            base.join(displayed).display()
        ))?
        .is_some_and(|s| s.eq_ignore_ascii_case("y") || s.eq_ignore_ascii_case("yes")),
        None => false,
    };
    if !consent {
        r.cleanup = "awaiting_confirmation";
        return Ok(());
    }
    r.stage = "identify_source";
    let device_dir = files::directory(base)?;
    let uuid = volume::device_uuid(&device_dir)?;
    if device_dir.metadata()?.dev() == saved.metadata()?.dev() {
        return fail("backup is on the source device");
    }
    let device_rel = device_path(&source.entry, name, &uuid)?;
    let path = base.join(device_rel);
    r.file = path.clone();
    let parent = files::directory(path.parent().unwrap())?;
    files::same_volume(&parent, &device_dir)?;
    parent.try_lock()?;
    let Some((mut original, held)) = locate_source(&parent, &path, name, id)? else {
        r.cleanup = "source_absent";
        return Ok(());
    };
    r.stage = "source_sha256";
    files::same_volume(&original, &parent)?;
    if files::same(&original, &source.file)? || files::same(&original, &saved)? {
        return fail("device original aliases a preserved copy");
    }
    files::verify(&mut original, id)?;
    r.stage = "cleanup";
    let recheck = || -> Result<()> {
        if !files::same(&parent, &files::directory(path.parent().unwrap())?)?
            || !files::same(
                &backup_dir,
                &files::directory(destination.parent().unwrap())?,
            )?
        {
            return fail("device or backup directory changed");
        }
        let mut fresh = files::regular(&backup_dir, name)?;
        if !files::same(&fresh, &saved)? || volume::inspect(&fresh)? != mount {
            return fail("verified backup changed");
        }
        if mount.share.is_some() {
            volume::uncached(&fresh)?;
        }
        files::verify(&mut fresh, id)?;
        files::verify(
            &mut files::regular(&files::directory(archive_path.parent().unwrap())?, name)?,
            id,
        )
    };
    recheck()?;
    r.cleanup = "unconfirmed";
    files::remove_verified(&parent, name, id, &original, held, recheck)?;
    r.cleanup = "deleted";
    Ok(())
}
