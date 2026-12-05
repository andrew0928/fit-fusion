//! Anchor filesystem mutations in open directories so remounts cannot redirect them.
use crate::{Result, fail};
use rustix::fs::{
    AtFlags, CWD, Mode, OFlags, RenameFlags, mkdirat, openat, renameat, renameat_with, unlinkat,
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Seek},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

pub fn directory(path: &Path) -> Result<File> {
    if !path.is_absolute() {
        return fail("expected absolute directory");
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut dir = File::from(openat(CWD, "/", flags, Mode::empty())?);
    for component in path.components() {
        match component {
            Component::Normal(name) => {
                dir = File::from(
                    openat(&dir, name, flags, Mode::empty())
                        .map_err(|e| format!("open directory {}: {e}", path.display()))?,
                )
            }
            Component::RootDir => {}
            _ => return fail("unexpected directory traversal"),
        }
    }
    Ok(dir)
}

pub fn child(dir: &File, name: &str) -> Result<File> {
    match mkdirat(dir, name, Mode::RWXU) {
        Ok(()) => dir.sync_all()?,
        Err(rustix::io::Errno::EXIST) => {}
        Err(e) => return Err(e.into()),
    }
    Ok(File::from(openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )?))
}

pub fn regular(dir: &File, name: &str) -> io::Result<File> {
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    Ok(file)
}

pub fn same(a: &File, b: &File) -> Result<bool> {
    let (a, b) = (a.metadata()?, b.metadata()?);
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}
pub fn same_volume(a: &File, b: &File) -> Result<()> {
    if a.metadata()?.dev() != b.metadata()?.dev() {
        return fail("volume changed");
    }
    Ok(())
}
pub fn verify(file: &mut File, id: &str) -> Result<()> {
    let before = file.metadata()?;
    file.rewind()?;
    let mut sha = Sha256::new();
    io::copy(file, &mut sha)?;
    let after = file.metadata()?;
    if (before.len(), before.mtime(), before.mtime_nsec())
        != (after.len(), after.mtime(), after.mtime_nsec())
    {
        return fail("file changed during SHA-256 verification");
    }
    if format!("{:x}", sha.finalize()) != id {
        return fail("SHA-256 mismatch");
    }
    Ok(())
}

// Return the final file reopened by name. Never truncate or replace an existing destination.
pub fn publish(dir: &File, name: &str, archived: &mut File, id: &str) -> Result<File> {
    match regular(dir, name) {
        Ok(existing) => return Ok(existing),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let stage = format!(".fit-backup-{:032x}.part", u128::from_le_bytes(random));
    let mut tmp = File::from(openat(
        dir,
        stage.as_str(),
        OFlags::CREATE | OFlags::EXCL | OFlags::RDWR | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let result = (|| -> Result<()> {
        archived.rewind()?;
        io::copy(archived, &mut tmp)?;
        tmp.sync_all()?;
        verify(&mut tmp, id)?;
        renameat_with(dir, stage.as_str(), dir, name, RenameFlags::NOREPLACE)?;
        Ok(())
    })();
    if let Err(e) = result {
        if regular(dir, &stage).is_ok_and(|entry| same(&entry, &tmp).unwrap_or(false)) {
            let _ = unlinkat(dir, stage.as_str(), AtFlags::empty());
        }
        return Err(e);
    }
    drop(tmp);
    dir.sync_all()?;
    Ok(regular(dir, name)?)
}

// Move to an isolated directory first. A name replacement just before rename must never
// cause unrelated bytes to be unlinked. The fixed holding name also survives interruption.
pub fn remove_verified(
    parent: &File,
    name: &str,
    id: &str,
    expected: &File,
    held: bool,
    recheck: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let holding_name = format!(".fit-archive-cleanup-{id}");
    let holding = if held {
        File::from(openat(
            parent,
            holding_name.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    } else {
        // FAT does not implement RENAME_EXCL. mkdirat with exclusive creation gives this
        // transaction a fresh namespace; never use plain rename into an existing directory.
        match mkdirat(parent, holding_name.as_str(), Mode::RWXU) {
            // Interrupted between creating the reserved directory and moving the FIT.
            // rmdir can only reclaim an empty directory; it cannot discard a held file.
            Err(rustix::io::Errno::EXIST) => {
                unlinkat(parent, holding_name.as_str(), AtFlags::REMOVEDIR)?;
                mkdirat(parent, holding_name.as_str(), Mode::RWXU)?;
            }
            result => result?,
        }
        let h = File::from(openat(
            parent,
            holding_name.as_str(),
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        same_volume(parent, &h)?;
        if let Err(e) = renameat(parent, name, &h, "original") {
            let _ = unlinkat(parent, holding_name.as_str(), AtFlags::REMOVEDIR);
            return Err(e.into());
        }
        h
    };
    same_volume(parent, &holding)?;
    let result = (|| -> Result<()> {
        let mut moved = regular(&holding, "original")?;
        if !same(&moved, expected)? {
            return fail("device file changed before cleanup");
        }
        recheck()?;
        verify(&mut moved, id)?;
        if !same(&regular(&holding, "original")?, expected)? {
            return fail("device entry changed during cleanup");
        }
        unlinkat(&holding, "original", AtFlags::empty())?;
        Ok(())
    })();
    if let Err(e) = result {
        return match renameat_with(&holding, "original", parent, name, RenameFlags::NOREPLACE) {
            Ok(()) => {
                let _ = unlinkat(parent, holding_name.as_str(), AtFlags::REMOVEDIR);
                Err(e)
            }
            Err(restore) => fail(format!(
                "{e}; inspect {holding_name}/original (restore: {restore})"
            )),
        };
    }
    holding
        .sync_all()
        .map_err(|e| format!("cleanup durability unknown: {e}"))?;
    unlinkat(parent, holding_name.as_str(), AtFlags::REMOVEDIR)?;
    parent
        .sync_all()
        .map_err(|e| format!("cleanup durability unknown: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn partial_copy_is_never_published() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = File::open(tmp.path()).unwrap();
        fs::write(tmp.path().join("in"), b"truncated").unwrap();
        let mut input = regular(&dir, "in").unwrap();
        let expected = crate::plan::digest(b"complete");
        assert!(publish(&dir, "out.fit", &mut input, &expected).is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn replaced_source_or_lost_backup_is_restored() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = File::open(tmp.path()).unwrap();
        let path = tmp.path().join("ride.fit");
        fs::write(&path, b"expected").unwrap();
        let original = regular(&parent, "ride.fit").unwrap();
        let id = crate::plan::digest(b"expected");
        assert!(
            remove_verified(&parent, "ride.fit", &id, &original, false, || fail(
                "backup offline"
            ))
            .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), b"expected");
        fs::rename(&path, tmp.path().join("still-safe")).unwrap();
        fs::write(&path, b"replacement").unwrap();
        assert!(remove_verified(&parent, "ride.fit", &id, &original, false, || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        assert_eq!(
            fs::read(tmp.path().join("still-safe")).unwrap(),
            b"expected"
        );
    }

    #[test]
    fn resumes_interrupted_cleanup_from_verified_held_file() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = File::open(tmp.path()).unwrap();
        let id = crate::plan::digest(b"verified");
        let holding = tmp.path().join(format!(".fit-archive-cleanup-{id}"));
        fs::create_dir(&holding).unwrap();
        fs::write(holding.join("original"), b"verified").unwrap();
        let expected = File::open(holding.join("original")).unwrap();
        remove_verified(&parent, "ride.fit", &id, &expected, true, || Ok(())).unwrap();
        assert!(!holding.exists());
    }
}
