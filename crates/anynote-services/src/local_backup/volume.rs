//! Native volume facts and deterministic mount fixtures. Device IDs are not physical-disk proof.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub filesystem: String,
    pub device_id: String,
    pub volume_uuid: Option<String>,
    pub mount_point: PathBuf,
    pub available_bytes: u64,
    pub remote: bool,
    pub maximum_file_bytes: Option<u64>,
}
impl VolumeInfo {
    pub fn require_local(&self, largest: u64, needed: u64) -> Result<()> {
        require(
            !self.remote,
            "UNSUPPORTED_FILESYSTEM",
            anynote_core::tr!("backup.network_and_cloud_drive_mounts_are_not_supported"),
        )?;
        require(
            self.maximum_file_bytes.is_none_or(|n| largest <= n),
            "UNSUPPORTED_FILESYSTEM",
            anynote_core::tr!("backup.destination_file_size_limit_is_too_small"),
        )?;
        require(
            self.available_bytes >= needed,
            "NO_SPACE",
            anynote_core::tr!("backup.not_enough_space_on_backup_disk"),
        )
    }
    pub fn same_volume(&self, other: &Self) -> bool {
        self.device_id == other.device_id && self.volume_uuid == other.volume_uuid
    }
}
pub trait VolumeProbe {
    fn inspect(&self, path: &Path) -> Result<VolumeInfo>;
}
pub struct NativeVolumes;
impl VolumeProbe for NativeVolumes {
    fn inspect(&self, path: &Path) -> Result<VolumeInfo> {
        native(path)
    }
}
fn maximum(fs: &str) -> Option<u64> {
    matches!(
        fs.to_ascii_lowercase().as_str(),
        "fat" | "fat32" | "vfat" | "msdos"
    )
    .then_some(u32::MAX as u64)
}
fn remote(fs: &str) -> bool {
    matches!(
        fs,
        "nfs" | "nfs4" | "cifs" | "smbfs" | "smb3" | "9p" | "afs" | "davfs" | "davfs2"
    ) || fs.starts_with("fuse.")
}
fn unescape(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}
pub fn linux_mountinfo(text: &str, path: &Path, available_bytes: u64) -> Result<VolumeInfo> {
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let fields: Vec<_> = left.split_whitespace().collect();
            let fs = right.split_whitespace().next()?;
            let mount = PathBuf::from(unescape(fields.get(4)?));
            if !path.starts_with(&mount) {
                return None;
            }
            Some(VolumeInfo {
                filesystem: fs.into(),
                device_id: fields.get(2)?.to_string(),
                volume_uuid: None,
                mount_point: mount,
                available_bytes,
                remote: remote(fs),
                maximum_file_bytes: maximum(fs),
            })
        })
        .max_by_key(|v| v.mount_point.components().count())
        .ok_or_else(|| {
            Error::new(
                "VOLUME_UNKNOWN",
                anynote_core::tr!("backup.could_not_determine_destination_mount_point"),
            )
        })
}
#[cfg(unix)]
#[allow(unsafe_code, clippy::unnecessary_cast)]
fn free_bytes(path: &Path) -> Result<u64> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::new("PATH_UNSAFE", anynote_core::tr!("backup.path_contains_nul")))?;
    let mut value = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // The initialized C string and output storage remain alive for the syscall.
    if unsafe { libc::statvfs(path.as_ptr(), value.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let value = unsafe { value.assume_init() };
    Ok((value.f_bavail as u64).saturating_mul(value.f_frsize as u64))
}
#[cfg(target_os = "linux")]
fn native(path: &Path) -> Result<VolumeInfo> {
    let path = fs::canonicalize(path)?;
    let mut info = linux_mountinfo(
        &fs::read_to_string("/proc/self/mountinfo")?,
        &path,
        free_bytes(&path)?,
    )?;
    let device = PathBuf::from("/dev/block").join(&info.device_id);
    if let Ok(device) = fs::canonicalize(device)
        && let Ok(entries) = fs::read_dir("/dev/disk/by-uuid")
    {
        for entry in entries.flatten() {
            if fs::canonicalize(entry.path()).ok().as_ref() == Some(&device) {
                info.volume_uuid = entry.file_name().into_string().ok();
                break;
            }
        }
    }
    Ok(info)
}
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn native(path: &Path) -> Result<VolumeInfo> {
    use std::{
        ffi::{CStr, CString},
        os::unix::{ffi::OsStrExt, fs::MetadataExt},
    };
    let p = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::new("PATH_UNSAFE", anynote_core::tr!("backup.path_contains_nul")))?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(p.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stat = unsafe { stat.assume_init() };
    let filesystem = unsafe { CStr::from_ptr(stat.f_fstypename.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    let mount = unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    let mut attributes = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mount_c = CString::new(mount.as_bytes()).map_err(|_| {
        Error::new(
            "PATH_UNSAFE",
            anynote_core::tr!("backup.mount_point_contains_nul"),
        )
    })?;
    let mut uuid_bytes = [0u8; 20];
    // ATTR_VOL_UUID returns a length-prefixed 16-byte UUID; unsupported filesystems keep the weaker identity.
    let volume_uuid = if unsafe {
        libc::getattrlist(
            mount_c.as_ptr(),
            (&mut attributes as *mut libc::attrlist).cast(),
            uuid_bytes.as_mut_ptr().cast(),
            uuid_bytes.len(),
            libc::FSOPT_NOFOLLOW,
        )
    } == 0
    {
        macos_volume_uuid(&uuid_bytes)
    } else {
        None
    };
    Ok(VolumeInfo {
        remote: remote(&filesystem),
        maximum_file_bytes: maximum(&filesystem),
        filesystem,
        device_id: fs::metadata(path)?.dev().to_string(),
        volume_uuid,
        mount_point: mount.into(),
        available_bytes: free_bytes(path)?,
    })
}
/// Decode the fixed ATTR_VOL_UUID response without claiming a UUID when the filesystem omits it.
pub fn macos_volume_uuid(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 20 || u32::from_ne_bytes(bytes[..4].try_into().ok()?) != 20 {
        return None;
    }
    let id = uuid::Uuid::from_bytes(bytes[4..].try_into().ok()?);
    (!id.is_nil()).then(|| id.to_string())
}
