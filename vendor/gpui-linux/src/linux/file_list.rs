//! Files a file manager copied, read from a `text/uri-list` body: one URI a line, `#` lines
//! comments. Only `file://` URIs name local files; other links are left out.
use std::path::PathBuf;

pub(crate) fn paths(bytes: &[u8]) -> Vec<PathBuf> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| url::Url::parse(line).ok()?.to_file_path().ok())
        .collect()
}
