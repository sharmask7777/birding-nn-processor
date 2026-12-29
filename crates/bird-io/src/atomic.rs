//! Race-free atomic file writes and pre-flight destination checks.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::error::IoError;

/// Writer wrapper that computes a lowercase hex SHA-256 digest while forwarding bytes.
pub(crate) struct HashingWriter<W> {
    inner: W,
    hasher: Sha256,
}

impl<W> HashingWriter<W> {
    pub(crate) fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
        }
    }

    pub(crate) fn into_parts(self) -> (W, String) {
        let digest = self.hasher.finalize();
        let hex = hex_lower(&digest);
        (self.inner, hex)
    }
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        if let Some(written) = buf.get(..n) {
            self.hasher.update(written);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Encodes raw bytes as lowercase hexadecimal.
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.push(char::from(HEX[usize::from(b >> 4)]));
        out.push(char::from(HEX[usize::from(b & 0x0f)]));
    }
    out
}

/// Writes to a temporary file in `path`'s parent directory, syncs it, atomically
/// persists it (using `persist_noclobber` when `!overwrite`), and syncs the parent directory.
///
/// Returns the lowercase hex SHA-256 digest of the written bytes together with the
/// closure's metadata return value `M`.
///
/// # Errors
///
/// Returns [`IoError::OutputExists`] when `!overwrite` and the destination already exists,
/// [`IoError::UnsupportedFilesystem`] when the filesystem rejects `persist_noclobber`
/// (e.g. exFAT), or [`IoError::Io`] on any I/O failure.
pub(crate) fn write_atomic_with_hash<M, F>(
    path: &Path,
    overwrite: bool,
    write_fn: F,
) -> Result<(String, M), IoError>
where
    F: FnOnce(&mut HashingWriter<&mut File>) -> Result<M, IoError>,
{
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    let mut tmp = NamedTempFile::new_in(parent)?;
    let (sha256, meta) = {
        let mut hashing = HashingWriter::new(tmp.as_file_mut());
        let meta = write_fn(&mut hashing)?;
        hashing.flush()?;
        let (file, sha) = hashing.into_parts();
        file.sync_all()?;
        (sha, meta)
    };

    if overwrite {
        tmp.persist(path).map_err(|e| IoError::Io(e.error))?;
    } else {
        tmp.persist_noclobber(path).map_err(|e| match e.error.kind() {
            io::ErrorKind::AlreadyExists => IoError::OutputExists,
            io::ErrorKind::Unsupported => IoError::UnsupportedFilesystem(
                "destination filesystem does not support atomic no-clobber rename (e.g. exFAT); target an APFS volume instead".to_string(),
            ),
            _ => IoError::Io(e.error),
        })?;
    }

    sync_parent_dir(parent)?;
    Ok((sha256, meta))
}

fn sync_parent_dir(parent: &Path) -> Result<(), IoError> {
    let dir = File::open(parent)?;
    // Some filesystems do not support fsync on directories; ignore only InvalidInput/Unsupported.
    if let Err(err) = dir.sync_all()
        && !matches!(
            err.kind(),
            io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
        )
    {
        return Err(IoError::Io(err));
    }
    Ok(())
}

/// Performs a fast pre-flight check on the destination directory before loading models or running inference.
///
/// When `!overwrite && probe_write`, probes `persist_noclobber` with a tiny temporary file
/// that is removed immediately. Dry runs should pass `probe_write = false` so `dest_dir` is
/// never mutated.
///
/// # Errors
///
/// Returns [`IoError::UnsupportedFilesystem`] if the destination filesystem does not support
/// atomic no-clobber rename (e.g. exFAT), or [`IoError::Io`] on I/O failure.
pub fn preflight_output(
    dest_dir: &Path,
    _est_bytes: u64,
    overwrite: bool,
    probe_write: bool,
) -> Result<(), IoError> {
    let dir = if dest_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dest_dir
    };

    if !dir.is_dir() {
        return Err(IoError::Io(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!("output directory is not a directory: {}", dir.display()),
        )));
    }

    if !overwrite && probe_write {
        let probe_tmp = NamedTempFile::new_in(dir)?;
        let probe_target = dir.join(format!(
            ".birdproc-preflight-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let persisted = probe_tmp.persist_noclobber(&probe_target).map_err(|e| match e.error.kind() {
            io::ErrorKind::Unsupported => IoError::UnsupportedFilesystem(
                "destination filesystem does not support atomic no-clobber rename (e.g. exFAT); target an APFS volume instead".to_string(),
            ),
            _ => IoError::Io(e.error),
        })?;
        drop(persisted);
        let _ = std::fs::remove_file(&probe_target);
    }

    Ok(())
}
