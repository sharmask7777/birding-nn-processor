//! Output path validation and input/output collision guards.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::error::IoError;

/// Resolves and validates an output path against the input path and overwrite policy.
///
/// Rejects empty paths, directories, and paths referring to the same file as `input`
/// (checked via `(dev, ino)` when the output exists and canonicalized path otherwise,
/// catching symlinks, hardlinks, and case-insensitive collisions).
///
/// # Errors
///
/// Returns [`IoError::OutputIsDirectory`], [`IoError::SameInputOutput`],
/// [`IoError::OutputExists`], or [`IoError::Io`] if path validation fails.
pub fn resolve_output_path(
    input: &Path,
    raw_output: &Path,
    overwrite: bool,
) -> Result<PathBuf, IoError> {
    if raw_output.as_os_str().is_empty() {
        return Err(IoError::OutputIsDirectory);
    }

    if raw_output.is_dir() {
        return Err(IoError::OutputIsDirectory);
    }

    let file_name = raw_output.file_name().ok_or(IoError::OutputIsDirectory)?;
    let parent_raw = match raw_output.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    let parent_canon = fs::canonicalize(parent_raw)?;
    let resolved = parent_canon.join(file_name);

    let input_canon = fs::canonicalize(input)?;
    let input_meta = fs::metadata(&input_canon)?;

    if let Ok(out_meta) = fs::symlink_metadata(&resolved) {
        if out_meta.is_dir() {
            return Err(IoError::OutputIsDirectory);
        }

        #[cfg(unix)]
        if let Ok(target_meta) = fs::metadata(&resolved)
            && input_meta.dev() == target_meta.dev()
            && input_meta.ino() == target_meta.ino()
        {
            return Err(IoError::SameInputOutput);
        }

        if let Ok(out_canon) = fs::canonicalize(&resolved)
            && out_canon == input_canon
        {
            return Err(IoError::SameInputOutput);
        }

        if !overwrite {
            return Err(IoError::OutputExists);
        }
    } else if resolved == input_canon {
        return Err(IoError::SameInputOutput);
    }

    Ok(resolved)
}
