use std::{borrow::Cow, path::Path};

// Presentation only. Keep the original Path for indexing, persistence and I/O.
pub fn display(path: &Path) -> Cow<'_, str> {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    return windows_display(text);
    #[cfg(not(windows))]
    text
}

#[cfg(windows)]
fn windows_display(text: Cow<'_, str>) -> Cow<'_, str> {
    let Some(tail) = text.strip_prefix(r"\\?\") else {
        return text;
    };
    let bytes = tail.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return match text {
            Cow::Borrowed(text) => Cow::Borrowed(&text[4..]),
            Cow::Owned(mut text) => {
                text.drain(..4);
                Cow::Owned(text)
            }
        };
    }
    if tail
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("UNC\\"))
    {
        let rest = &tail[4..];
        if rest.split_once('\\').is_some_and(|(server, share)| {
            !server.is_empty() && !share.is_empty() && !share.starts_with('\\')
        }) {
            return Cow::Owned(format!(r"\\{rest}"));
        }
    }
    // Volume GUIDs and device namespaces have no equivalent ordinary spelling.
    text
}
