use std::{fs::Metadata, path::Path};

// Use Windows attribute bits on both platforms. Unix only exposes equivalent
// readonly, dot-hidden, directory and symlink flags; other Windows flags are absent.
pub fn attributes(meta: &Metadata, path: &Path) -> u32 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let _ = path;
        meta.file_attributes()
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut bits = 0;
        if meta.permissions().mode() & 0o222 == 0 {
            bits |= 1;
        }
        if path
            .file_name()
            .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."))
        {
            bits |= 2;
        }
        if meta.is_dir() {
            bits |= 0x10;
        }
        if meta.file_type().is_symlink() {
            bits |= 0x400;
        }
        if bits == 0 {
            bits = 0x80;
        }
        bits
    }
}
pub const ATTRIBUTES: [(char, u32); 18] = [
    ('R', 1),
    ('H', 2),
    ('S', 4),
    ('D', 0x10),
    ('A', 0x20),
    ('N', 0x80),
    ('T', 0x100),
    ('L', 0x400),
    ('C', 0x800),
    ('O', 0x1000),
    ('I', 0x2000),
    ('E', 0x4000),
    ('V', 0x8000),
    ('X', 0x20000),
    ('P', 0x80000),
    ('U', 0x100000),
    ('M', 0x400000),
    ('B', 0x200),
];
pub fn attribute_text(bits: u32) -> String {
    ATTRIBUTES
        .iter()
        .filter(|(_, bit)| bits & bit != 0)
        .map(|(c, _)| c)
        .collect()
}
