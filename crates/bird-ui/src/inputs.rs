//! Main-thread file pickers and input extension validation helpers.

use std::path::{Path, PathBuf};

/// Returns `true` if `path` has one of the `allowed` extensions (case-insensitive, no dot).
pub fn has_ext(path: &Path, allowed: &[&str]) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    allowed.iter().any(|a| ext.eq_ignore_ascii_case(a))
}

/// Returns `true` for Finish inputs (`.tif` / `.tiff` / `.jpg` / `.jpeg`).
pub fn is_finish_input(path: &Path) -> bool {
    has_ext(path, &["tif", "tiff", "jpg", "jpeg"])
}

/// Returns `true` for Prepare inputs (`.cr3`).
pub fn is_prepare_input(path: &Path) -> bool {
    has_ext(path, &["cr3"])
}

/// Returns `true` for mask inputs (`.png` / `.tif` / `.tiff`).
pub fn is_mask_input(path: &Path) -> bool {
    has_ext(path, &["png", "tif", "tiff"])
}

/// Validates a non-empty list of Finish input files.
///
/// # Errors
///
/// Returns a readable error if no files are provided or any file is not a TIFF or JPEG.
pub fn validate_finish_inputs(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("select at least one TIFF or JPEG input file".to_owned());
    }
    for path in paths {
        if !is_finish_input(path) {
            return Err(format!(
                "unsupported Finish input '{}': expected .tif, .tiff, .jpg, or .jpeg",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Validates a non-empty list of Prepare input files.
///
/// # Errors
///
/// Returns a readable error if no files are provided or any file is not a `.CR3`.
pub fn validate_prepare_inputs(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("select at least one .CR3 input file".to_owned());
    }
    for path in paths {
        if !is_prepare_input(path) {
            return Err(format!(
                "unsupported Prepare input '{}': expected .cr3",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Validates an optional mask input file.
///
/// # Errors
///
/// Returns a readable error if the file is not a PNG or TIFF.
pub fn validate_mask_input(path: &Path) -> Result<(), String> {
    if !is_mask_input(path) {
        return Err(format!(
            "unsupported mask file '{}': expected .png, .tif, or .tiff",
            path.display()
        ));
    }
    Ok(())
}

/// Opens a multi-select file dialog for Finish TIFF/JPEG inputs.
///
/// Must be constructed on the macOS main thread (`AppKit` requirement).
pub async fn pick_finish_files() -> Vec<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Select TIFF or JPEG input(s)")
        .add_filter(
            "TIFF / JPEG images",
            &["tif", "tiff", "TIF", "TIFF", "jpg", "jpeg", "JPG", "JPEG"],
        );
    dialog.pick_files().await.map_or_else(Vec::new, |handles| {
        handles
            .into_iter()
            .map(|h| h.path().to_path_buf())
            .collect()
    })
}

/// Opens a multi-select file dialog for Prepare CR3 inputs.
///
/// Must be constructed on the macOS main thread (`AppKit` requirement).
pub async fn pick_prepare_files() -> Vec<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Select Canon CR3 RAW file(s)")
        .add_filter("Canon CR3", &["cr3", "CR3"]);
    dialog.pick_files().await.map_or_else(Vec::new, |handles| {
        handles
            .into_iter()
            .map(|h| h.path().to_path_buf())
            .collect()
    })
}

/// Opens a single-select file dialog for an optional detail mask.
///
/// Must be constructed on the macOS main thread (`AppKit` requirement).
pub async fn pick_mask_file() -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Select mask image")
        .add_filter("Mask images", &["png", "tif", "tiff", "PNG", "TIF", "TIFF"]);
    dialog.pick_file().await.map(|h| h.path().to_path_buf())
}

/// Opens a save dialog for exporting an auto-generated center mask PNG preview.
///
/// Must be constructed on the macOS main thread (`AppKit` requirement).
pub async fn pick_save_mask_path() -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("Save auto center mask preview")
        .add_filter("PNG image", &["png", "PNG"])
        .set_file_name("auto_center_mask.png");
    dialog.save_file().await.map(|h| h.path().to_path_buf())
}

/// Opens a folder picker dialog for output directories.
///
/// Must be constructed on the macOS main thread (`AppKit` requirement).
pub async fn pick_output_folder() -> Option<PathBuf> {
    let dialog = rfd::AsyncFileDialog::new().set_title("Select output folder");
    dialog.pick_folder().await.map(|h| h.path().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_extension_validation() {
        assert!(is_finish_input(Path::new("bird.tif")));
        assert!(is_finish_input(Path::new("bird.TIFF")));
        assert!(is_finish_input(Path::new("bird.jpg")));
        assert!(is_finish_input(Path::new("bird.JPEG")));
        assert!(!is_finish_input(Path::new("bird.cr3")));
        assert!(!is_finish_input(Path::new("bird.png")));

        assert!(validate_finish_inputs(&[PathBuf::from("a.tif")]).is_ok());
        assert!(validate_finish_inputs(&[PathBuf::from("a.jpg")]).is_ok());
        assert!(validate_finish_inputs(&[PathBuf::from("a.jpeg")]).is_ok());
        assert!(validate_finish_inputs(&[]).is_err());
        assert!(validate_finish_inputs(&[PathBuf::from("a.png")]).is_err());
    }

    #[test]
    fn prepare_extension_validation() {
        assert!(is_prepare_input(Path::new("IMG_0001.CR3")));
        assert!(is_prepare_input(Path::new("img.cr3")));
        assert!(!is_prepare_input(Path::new("img.tif")));

        assert!(validate_prepare_inputs(&[PathBuf::from("a.CR3")]).is_ok());
        assert!(validate_prepare_inputs(&[]).is_err());
        assert!(validate_prepare_inputs(&[PathBuf::from("a.tif")]).is_err());
    }

    #[test]
    fn mask_extension_validation() {
        assert!(is_mask_input(Path::new("mask.png")));
        assert!(is_mask_input(Path::new("mask.tif")));
        assert!(is_mask_input(Path::new("mask.TIFF")));
        assert!(!is_mask_input(Path::new("mask.jpg")));

        assert!(validate_mask_input(Path::new("mask.png")).is_ok());
        assert!(validate_mask_input(Path::new("mask.cr3")).is_err());
    }
}
