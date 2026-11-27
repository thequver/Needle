use std::path::PathBuf;

#[derive(Debug)]
pub struct LocalRoots {
    pub roots: Vec<PathBuf>,
    // Virtual/network mounts are pruned only in explicit all-local scope on Linux.
    pub excluded: Vec<PathBuf>,
}

#[cfg(windows)]
pub fn local() -> Result<LocalRoots, String> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    // SAFETY: GetLogicalDrives takes no pointers. Each GetDriveTypeW argument is
    // a valid NUL-terminated drive-root string alive for the duration of the call.
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(format!(
            "Cannot enumerate local drives: {}",
            std::io::Error::last_os_error()
        ));
    }
    let mut roots = Vec::new();
    for index in 0..26 {
        if mask & (1u32 << index) == 0 {
            continue;
        }
        let drive = [b'A' as u16 + index as u16, b':' as u16, b'\\' as u16, 0];
        let kind = unsafe { GetDriveTypeW(drive.as_ptr()) };
        // Local fixed/removable/RAM drives, not mapped network drives or optical media.
        if matches!(kind, 2 | 3 | 6) {
            roots.push(PathBuf::from(format!(
                "{}:\\",
                (b'A' + index as u8) as char
            )));
        }
    }
    if roots.is_empty() {
        return Err("No local drives found. Choose a root explicitly.".into());
    }
    Ok(LocalRoots {
        roots,
        excluded: Vec::new(),
    })
}

#[cfg(target_os = "linux")]
pub fn local() -> Result<LocalRoots, String> {
    let text = std::fs::read_to_string("/proc/self/mountinfo")
        .map_err(|e| format!("Cannot discover local filesystems: {e}"))?;
    parse_mounts(&text)
}
#[cfg(target_os = "linux")]
fn unescape_path(value: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let bytes = value.as_bytes();
    let mut decoded = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1..i + 4]
                .iter()
                .all(|b| (b'0'..=b'7').contains(b))
        {
            let n = (bytes[i + 1] - b'0') as u16 * 64
                + (bytes[i + 2] - b'0') as u16 * 8
                + (bytes[i + 3] - b'0') as u16;
            if n <= 255 {
                decoded.push(n as u8);
                i += 4;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(std::ffi::OsString::from_vec(decoded))
}
#[cfg(target_os = "linux")]
pub fn parse_mounts(text: &str) -> Result<LocalRoots, String> {
    let mut roots = Vec::new();
    let mut excluded = Vec::new();
    let mut mounts = std::collections::BTreeMap::new();
    for line in text.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            return Err("Malformed Linux mount table".into());
        };
        let fields: Vec<_> = left.split_whitespace().collect();
        if fields.len() < 6 {
            return Err("Malformed Linux mount table".into());
        }
        let path = unescape_path(fields[4]);
        if !path.is_absolute() {
            return Err("Non-absolute mount path".into());
        }
        let fs = right
            .split_whitespace()
            .next()
            .ok_or("Missing filesystem type")?;
        let local = matches!(
            fs,
            "ext2"
                | "ext3"
                | "ext4"
                | "btrfs"
                | "xfs"
                | "f2fs"
                | "zfs"
                | "ntfs"
                | "ntfs3"
                | "fuseblk"
                | "vfat"
                | "exfat"
                | "overlay"
                | "ubifs"
                | "jfs"
                | "reiserfs"
                | "bcachefs"
        );
        mounts.insert(path, local);
    }
    for (path, local) in mounts {
        if local {
            roots.push(path)
        } else {
            excluded.push(path)
        }
    }
    if roots.is_empty() {
        return Err("No supported local filesystems found; choose roots explicitly".into());
    }
    roots.sort();
    roots.dedup();
    excluded.sort();
    excluded.dedup();
    Ok(LocalRoots { roots, excluded })
}
