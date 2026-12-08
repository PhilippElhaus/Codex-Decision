//! Read only a single-link, owner-private regular file through its open handle.
use super::*;

pub(super) fn read(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, String> {
    check_dir_if_exists(path.parent().ok_or("missing handoff directory")?)?;
    let file = match codex_decision::open_read_nofollow(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("unavailable handoff file".into()),
    };
    let metadata = file.metadata().map_err(|_| "unavailable handoff file")?;
    if !metadata.is_file() || codex_decision::is_link(&metadata) || metadata.len() > limit as u64 {
        return Err("invalid handoff file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: geteuid reads the effective user ID without arguments.
        if metadata.uid() != unsafe { libc::geteuid() }
            || metadata.nlink() != 1
            || metadata.permissions().mode() & 0o077 != 0
        {
            return Err("invalid handoff file permissions".into());
        }
    }
    #[cfg(windows)]
    codex_decision::windows::private(&file, 1)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "unavailable handoff file")?;
    if bytes.len() > limit {
        return Err("invalid handoff file size".into());
    }
    Ok(Some(bytes))
}
