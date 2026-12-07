use std::path::{Path, PathBuf};

pub fn capture_path(path: &Path) -> std::io::Result<PathBuf> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("anyclip"))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "expected an .anyclip file",
        ));
    }
    std::path::absolute(path)
}

pub fn capture_url(value: &str) -> Option<PathBuf> {
    let url = url::Url::parse(value).ok()?;
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    capture_path(&url.to_file_path().ok()?).ok()
}

pub fn open(paths: Vec<PathBuf>, cx: &mut gpui_kit::App) -> gpui_kit::Result<()> {
    crate::shell::open_or_activate(cx, crate::probe::Probe::default())?;
    crate::workspace::import_files(paths, cx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_file_urls_decode_unicode_spaces_and_literal_percent() {
        let path = std::path::absolute("tmp/网页 100% #1.ANYCLIP").unwrap();
        let url = url::Url::from_file_path(&path).unwrap();
        assert_eq!(capture_url(url.as_str()), Some(path));
        for value in [
            "https://example.com/a.anyclip",
            "file:///tmp/a.md",
            "file:///tmp/a.anyclip?download=1",
        ] {
            assert_eq!(capture_url(value), None);
        }
    }
}
