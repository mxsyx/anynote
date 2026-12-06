use super::*;
use cap_std::fs::{Dir, OpenOptions};
use std::{
    fs::File,
    path::{Component, Path, PathBuf},
};

/// Created only from the native directory chooser, never from imported HTML or UI JSON.
pub struct DirectoryGrant {
    path: PathBuf,
    identity: same_file::Handle,
    directory: Dir,
}
impl DirectoryGrant {
    pub fn authorize(path: &Path) -> ImportResult<Self> {
        let path = path.canonicalize()?;
        check(
            path.is_dir(),
            anynote_core::tr!("importer.the_authorized_path_is_not_a_directory"),
        )?;
        let identity = same_file::Handle::from_path(&path)?;
        let directory = Dir::open_ambient_dir(&path, cap_std::ambient_authority())?;
        check(
            same_file::Handle::from_file(directory.try_clone()?.into_std_file())? == identity,
            anynote_core::tr!("importer.the_authorized_directory_has_changed"),
        )?;
        Ok(Self {
            path,
            identity,
            directory,
        })
    }
    pub fn open(&self, source: &str) -> ImportResult<File> {
        check(
            self.path.canonicalize()? == self.path
                && same_file::Handle::from_path(&self.path)? == self.identity,
            anynote_core::tr!("importer.the_authorized_directory_has_changed_authorize_it_again"),
        )?;
        let relative = relative_path(source)?;
        // Resolve inward symlinks, then open beneath the retained directory handle.
        // cap-std prevents a raced parent symlink from opening outside that capability.
        let actual = self.path.join(relative).canonicalize()?;
        let relative = actual.strip_prefix(&self.path).map_err(|_| {
            ImportError::invalid(anynote_core::tr!(
                "importer.a_symbolic_link_points_outside_the_authorized_directory"
            ))
        })?;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = self.directory.open_with(relative, &options)?.into_std();
        check(
            file.metadata()?.is_file(),
            anynote_core::tr!("importer.the_resource_is_not_a_regular_file"),
        )?;
        check(
            same_file::Handle::from_file(file.try_clone()?)?
                == same_file::Handle::from_path(&actual)?
                && same_file::Handle::from_path(&self.path)? == self.identity,
            anynote_core::tr!("importer.the_resource_path_changed_while_opening_it"),
        )?;
        Ok(file)
    }
}
fn relative_path(source: &str) -> ImportResult<PathBuf> {
    let raw = if source.starts_with("https://anynote.invalid/") {
        source.strip_prefix("https://anynote.invalid/").unwrap()
    } else {
        source
    };
    let raw = raw.split(['?', '#']).next().unwrap_or("");
    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| {
            ImportError::invalid(anynote_core::tr!("importer.invalid_resource_path_encoding"))
        })?;
    check(
        !decoded.is_empty() && !decoded.contains(['\\', '\0', ':']),
        anynote_core::tr!("importer.the_resource_path_is_outside_the_authorized_directory"),
    )?;
    let path = PathBuf::from(decoded.as_ref());
    check(
        path.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        anynote_core::tr!("importer.the_resource_path_escapes_the_authorized_directory"),
    )?;
    Ok(path)
}
