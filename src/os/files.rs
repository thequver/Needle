use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
pub fn open(path: &Path) -> Result<(), String> {
    let status = std::process::Command::new("xdg-open")
        .arg(path)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("System opener returned {status}"))
    }
}

#[cfg(target_os = "windows")]
pub fn open(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let raw: Vec<u16> = path.as_os_str().encode_wide().collect();
    // Rust canonicalize returns verbatim paths. The Windows shell expects an
    // ordinary drive/UNC path. Preserve native UTF-16, including unpaired units.
    let prefix: Vec<u16> = r"\\?\".encode_utf16().collect();
    let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
    let mut file = if raw.starts_with(&unc) {
        let mut value: Vec<u16> = r"\\".encode_utf16().collect();
        value.extend_from_slice(&raw[unc.len()..]);
        value
    } else if raw.starts_with(&prefix) && raw.get(5) == Some(&(b':' as u16)) {
        raw[prefix.len()..].to_vec()
    } else {
        raw
    };
    if file.contains(&0) {
        return Err("Path contains NUL".into());
    }
    file.push(0);
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    // SAFETY: NUL-terminated UTF-16 arguments remain alive for this synchronous
    // call; null owner/parameters/directory are explicitly allowed by Win32.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(format!(
            "Windows shell open failed (code {result}); shell long-path support varies"
        ))
    }
}

#[cfg(target_os = "linux")]
pub fn rename_no_replace(from: &Path, to: &Path) -> Result<(), String> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(|e| e.to_string())
}
#[cfg(target_os = "windows")]
pub fn rename_no_replace(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // Zero flags deliberately omit REPLACE_EXISTING. Both strings are native,
    // NUL-terminated UTF-16 and remain alive for the synchronous Win32 call.
    if unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0)
    } != 0
    {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

pub fn recycle(mut paths: Vec<PathBuf>) -> Result<usize, String> {
    // A selected directory already covers selected descendants. Symlinks
    // are not treated as directories and are never resolved here.
    let dirs: Vec<PathBuf> = paths
        .iter()
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
        .cloned()
        .collect();
    paths.retain(|p| !dirs.iter().any(|d| p != d && p.starts_with(d)));
    if paths.is_empty() {
        return Err("No selected items".into());
    }
    let count = paths.len();
    let mut done = 0;
    for path in paths {
        trash::delete(&path).map_err(|e| {
            format!(
                "{done}/{count} moved; {}: {e}. No permanent-delete fallback.",
                crate::os::paths::display(&path)
            )
        })?;
        done += 1;
    }
    Ok(done)
}

#[cfg(target_os = "linux")]
pub fn replace_file(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::rename(from, to).map_err(|e| e.to_string())
}
#[cfg(target_os = "windows")]
pub fn replace_file(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // Both NUL-terminated paths remain alive; replacement is confined to the executable directory by PortableFile.
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } != 0
    {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}
