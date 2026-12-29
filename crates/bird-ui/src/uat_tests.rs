//! Shifted-left UI UAT tests exercising defaults, crop/mask wiring, safety guards,
//! rounded 16-bit preview decoding, and educational option guides without a display.

use std::path::PathBuf;

use bird_core::{CropRect, ImageDims, Mode, TiffCompression, UpscaleModel};
use bird_io::{IoLimits, Rgb16Image, read_mask, write_tiff_rgb16_atomic};
use bird_workflow::JobRequest;

use crate::app::{BirdApp, PreviewLayout};
use crate::form::finish_form::{CropPreset, FinishForm, MaskMode, apply_crop_preset};
use crate::mask_gen::write_auto_mask_png;
use crate::preview::load_preview;
use crate::views::finish::{apply_mode_selection, build_finish_requests, finish_warnings};

#[test]
fn uat_bird_app_defaults_are_safe_and_educational() {
    let app = BirdApp::new();
    assert!(app.show_help());
    assert!(app.advanced_open());
    assert_eq!(app.finish_form().mask_mode, MaskMode::WholeImage);
    assert_eq!(app.preview_layout(), PreviewLayout::SideBySide);
    assert!(!app.finish_form().allow_generative);
    assert!(!app.finish_form().allow_4x);
    assert!(!app.finish_form().overwrite);
}

#[test]
fn uat_crop_preset_propagates_to_finish_request() {
    let mut form = FinishForm::default();
    form.inputs = vec![PathBuf::from("/tmp/bird_in.tif")];
    form.output_dir = Some(PathBuf::from("/tmp/bird_out"));

    let expected_crop = apply_crop_preset((1000, 800), CropPreset::Center50)
        .expect("Center50 preset should yield a valid crop rect");
    form.crop_text = format!(
        "{},{},{},{}",
        expected_crop.x, expected_crop.y, expected_crop.width, expected_crop.height
    );

    let requests = build_finish_requests(&form).expect("valid Finish form should build requests");
    assert_eq!(requests.len(), 1);
    match &requests[0] {
        JobRequest::Finish(req) => assert_eq!(req.overrides.crop, Some(expected_crop)),
        JobRequest::Prepare(_) => panic!("expected JobRequest::Finish"),
    }
}

#[test]
fn uat_auto_center_mask_writes_full_dims_png_readable_by_bird_io() {
    let dir = std::env::temp_dir().join(format!("bird_ui_uat_mask_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let limits = IoLimits {
        max_pixels: 10_000_000,
    };

    // Full-frame mask
    let full_dims = (120, 80);
    let full_mask_path = dir.join("auto_full.png");
    write_auto_mask_png(&full_mask_path, full_dims, None, 45, 25).unwrap();
    let (mask, _sha) = read_mask(&full_mask_path, limits).unwrap();
    assert_eq!(mask.dims.width(), full_dims.0);
    assert_eq!(mask.dims.height(), full_dims.1);
    assert_eq!(mask.data[40 * 120 + 60], 255);
    assert_eq!(mask.data[0], 0);

    // Cropped mask stays full-dims for bird-pipeline while centering inside crop
    let crop = CropRect {
        x: 0,
        y: 0,
        width: 41,
        height: 41,
    };
    let crop_mask_path = dir.join("auto_crop.png");
    write_auto_mask_png(&crop_mask_path, full_dims, Some(crop), 40, 20).unwrap();
    let (crop_mask, _sha) = read_mask(&crop_mask_path, limits).unwrap();
    assert_eq!(crop_mask.dims.width(), full_dims.0);
    assert_eq!(crop_mask.dims.height(), full_dims.1);
    assert_eq!(crop_mask.data[20 * 120 + 20], 255);
    assert_eq!(crop_mask.data[70 * 120 + 110], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn uat_mode_auto_pair_never_enables_allow_generative() {
    let mut form = FinishForm::default();
    form.allow_generative = true;

    apply_mode_selection(&mut form, Mode::Rescue);
    assert_eq!(form.mode, Mode::Rescue);
    assert_eq!(form.model, UpscaleModel::BsrGanX2);
    assert!(!form.allow_generative);

    form.allow_generative = true;
    apply_mode_selection(&mut form, Mode::Faithful);
    assert_eq!(form.mode, Mode::Faithful);
    assert_eq!(form.model, UpscaleModel::RealPlkSrX2);
    assert!(!form.allow_generative);
}

#[test]
fn uat_preview_load_rounds_16bit_tiff_accurately() {
    let dir = std::env::temp_dir().join(format!("bird_ui_uat_preview_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tiff_path = dir.join("rounded.tif");

    // 128 -> 0, 129 -> 1, 65_407 -> 255 (differs from truncating >> 8 which yields 255/0/0)
    let img = Rgb16Image::filled(ImageDims::new(4, 4).unwrap(), [128, 129, 65_407]).unwrap();
    write_tiff_rgb16_atomic(&tiff_path, &img, None, TiffCompression::None, true).unwrap();

    let preview = load_preview(&tiff_path, 64).expect("preview decode should succeed");
    assert_eq!(preview.width, 4);
    assert_eq!(preview.height, 4);
    // PreviewImage is pre-swizzled BGRA: [B, G, R, A]
    assert_eq!(&preview.bgra[0..4], &[255, 1, 0, 255]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn uat_finish_warnings_and_help_notes_cover_key_options() {
    let mut form = FinishForm::default();
    form.mode = Mode::Rescue;
    form.model = UpscaleModel::BsrGanX4;
    form.inputs = vec![PathBuf::from("egret.jpg")];
    let warnings = finish_warnings(&form);
    assert!(warnings.iter().any(|w| w.contains("generative")));
    assert!(warnings.iter().any(|w| w.contains("4x")));
    assert!(warnings.iter().any(|w| w.contains("JPEG")));

    let finish_src = include_str!("views/finish.rs");
    let prepare_src = include_str!("views/prepare.rs");
    assert!(finish_src.matches("help_note(").count() >= 15);
    assert!(prepare_src.matches("help_note(").count() >= 5);
    assert!(!finish_src.contains("help_note(\"\")"));
    assert!(!prepare_src.contains("help_note(\"\")"));
}
