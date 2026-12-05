//! Filesystem identity comes from the open file, including after a volume is unplugged.
use crate::{Result, fail};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub struct Volume {
    pub mount: PathBuf,
    pub share: Option<String>,
    external_disk: bool,
    local_disk: bool,
}

#[cfg(target_os = "macos")]
pub fn inspect(file: &File) -> Result<Volume> {
    use std::{ffi::CStr, mem::MaybeUninit, os::fd::AsRawFd};
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // fstatfs initializes the fixed-size, NUL-terminated mount names on success.
    let info = unsafe {
        if libc::fstatfs(file.as_raw_fd(), info.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        info.assume_init()
    };
    let field = |s: &[libc::c_char]| -> Result<String> {
        let bytes = unsafe { std::slice::from_raw_parts(s.as_ptr().cast::<u8>(), s.len()) };
        Ok(CStr::from_bytes_until_nul(bytes)?.to_str()?.to_owned())
    };
    let mount = PathBuf::from(field(&info.f_mntonname)?);
    let source = field(&info.f_mntfromname)?;
    let share = if field(&info.f_fstypename)? == "smbfs" {
        let (server, share) = source
            .strip_prefix("//")
            .and_then(|s| s.split_once('/'))
            .ok_or("unrecognized SMB mount identity")?;
        let host = server.rsplit('@').next().unwrap_or("");
        if host.is_empty() || share.is_empty() {
            return fail("missing SMB server or share");
        }
        Some(format!("//{host}/{share}"))
    } else {
        None
    };
    Ok(Volume {
        local_disk: info.f_flags as u64 & libc::MNT_LOCAL as u64 != 0
            && matches!(
                field(&info.f_fstypename)?.as_str(),
                "apfs" | "hfs" | "msdos" | "exfat"
            ),
        external_disk: source.starts_with("/dev/disk")
            && mount.parent() == Some(Path::new("/Volumes")),
        mount,
        share,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn inspect(_file: &File) -> Result<Volume> {
    Ok(Volume {
        mount: "/".into(),
        share: None,
        external_disk: false,
        local_disk: false,
    })
}

impl Volume {
    pub fn cleanup_destination<'a>(&'a self, root: &'a Path) -> Option<&'a str> {
        let in_sync_folder = root.ancestors().any(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            p.parent()
                .and_then(Path::file_name)
                .is_some_and(|s| s.eq_ignore_ascii_case("Library"))
                && (name.eq_ignore_ascii_case("CloudStorage")
                    || name.eq_ignore_ascii_case("Mobile Documents"))
        });
        if in_sync_folder {
            return None;
        }
        if let Some(share) = self.share.as_deref() {
            return Some(share);
        }
        if self.local_disk { root.to_str() } else { None }
    }
}

pub fn device_uuid(file: &File) -> Result<String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let volume = inspect(file)?;
    if !volume.external_disk {
        return fail("source is not a mounted external device");
    }
    let disk = Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist"])
        .arg(&volume.mount)
        .output()?;
    if !disk.status.success() {
        return fail("cannot identify the mounted device");
    }
    let property = |key: &str| -> Result<String> {
        let mut child = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or("missing plutil stdin")?
            .write_all(&disk.stdout)?;
        let result = child.wait_with_output()?;
        if !result.status.success() {
            return fail(format!("missing device property {key}"));
        }
        Ok(String::from_utf8(result.stdout)?.trim().to_owned())
    };
    if property("Internal")? != "false" {
        return fail("expected an external device");
    }
    let uuid = property("VolumeUUID")?;
    if uuid.is_empty() || uuid == "00000000-0000-0000-0000-000000000000" {
        return fail("missing device volume UUID");
    }
    Ok(uuid)
}

// Ask the SMB filesystem for a fresh read instead of relying on the Mac's data cache.
pub fn uncached(file: &File) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) } == -1 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}
