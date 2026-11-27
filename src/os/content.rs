use std::{fs::OpenOptions, io::Read, path::Path};

pub const DEFAULT_LIMIT: usize = 16 * 1024 * 1024;

// On-demand text only: no cache files, helper processes, document extraction or
// network calls. Reparse points, symlinks and non-regular files are never read.
pub fn read_text(path: &Path, limit: usize, current: &dyn Fn() -> bool) -> Result<String, String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file()
        || super::metadata::attributes(&meta, path) & (0x400 | 0x1000 | 0x400000) != 0
    {
        return Err("content requires a regular, non-reparse, locally available file".into());
    }
    if meta.len() > limit as u64 {
        return Err(format!(
            "content exceeds {} MiB safety limit",
            limit / 1024 / 1024
        ));
    }
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if !current() {
            return Err("Search canceled".into());
        }
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        if bytes.len().saturating_add(count) > limit {
            return Err("content grew beyond safety limit".into());
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        if bytes.len() % 2 != 0 {
            return Err("invalid UTF-16 length".into());
        }
        let little = bytes[0] == 0xff;
        let words = bytes[2..].as_chunks::<2>().0.iter().map(|s| {
            if little {
                u16::from_le_bytes([s[0], s[1]])
            } else {
                u16::from_be_bytes([s[0], s[1]])
            }
        });
        char::decode_utf16(words)
            .collect::<Result<String, _>>()
            .map_err(|_| "invalid UTF-16 content".into())
    } else {
        let start = usize::from(bytes.starts_with(&[0xef, 0xbb, 0xbf])) * 3;
        if bytes[start..].contains(&0) {
            return Err("binary/unsupported text encoding (UTF-8 or BOM UTF-16 required)".into());
        }
        let text = std::str::from_utf8(&bytes[start..])
            .map_err(|_| "unsupported text encoding (UTF-8 or BOM UTF-16 required)")?;
        Ok(text.to_owned())
    }
}
