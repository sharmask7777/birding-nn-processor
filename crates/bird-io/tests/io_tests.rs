//! Integration tests for `bird-io`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs::File;
use std::io::Cursor;
use std::path::Path;

use bird_core::{ImageDims, TiffCompression};
use bird_io::{
    IoError, IoLimits, Rgb16Image, preflight_output, read_mask, read_tiff_dims, read_tiff_rgb16,
    read_tiff_rgb16_unhashed, resolve_output_path, tiff_compression_supported,
    write_jpeg_rgb8_atomic, write_tiff_rgb16_atomic,
};
use lcms2::{CIExyY, CIExyYTRIPLE, Profile, ToneCurve};
use tiff::encoder::TiffEncoder;
use tiff::encoder::colortype::{RGB8, RGB16, RGBA16};
use tiff::tags::Tag;

fn make_linear_srgb_icc() -> Vec<u8> {
    let d65 = CIExyY {
        x: 0.3127,
        y: 0.3290,
        Y: 1.0,
    };
    let primaries = CIExyYTRIPLE {
        Red: CIExyY {
            x: 0.64,
            y: 0.33,
            Y: 1.0,
        },
        Green: CIExyY {
            x: 0.30,
            y: 0.60,
            Y: 1.0,
        },
        Blue: CIExyY {
            x: 0.15,
            y: 0.06,
            Y: 1.0,
        },
    };
    let linear = ToneCurve::new(1.0);
    Profile::new_rgb(&d65, &primaries, &[&linear, &linear, &linear])
        .unwrap()
        .icc()
        .unwrap()
}

fn make_display_p3_icc() -> Vec<u8> {
    let d65 = CIExyY {
        x: 0.3127,
        y: 0.3290,
        Y: 1.0,
    };
    let primaries = CIExyYTRIPLE {
        Red: CIExyY {
            x: 0.680,
            y: 0.320,
            Y: 1.0,
        },
        Green: CIExyY {
            x: 0.265,
            y: 0.690,
            Y: 1.0,
        },
        Blue: CIExyY {
            x: 0.150,
            y: 0.060,
            Y: 1.0,
        },
    };
    let srgb_gamma = ToneCurve::new(2.2);
    Profile::new_rgb(&d65, &primaries, &[&srgb_gamma, &srgb_gamma, &srgb_gamma])
        .unwrap()
        .icc()
        .unwrap()
}

fn write_tiff_with_icc(path: &Path, icc: &[u8]) {
    let mut buf = Cursor::new(Vec::new());
    let mut enc = TiffEncoder::new(&mut buf).unwrap();
    let mut img = enc.new_image::<RGB16>(4, 4).unwrap();
    img.encoder().write_tag(Tag::Unknown(34675), icc).unwrap();
    img.write_data(&[1000u16; 4 * 4 * 3]).unwrap();
    std::fs::write(path, buf.into_inner()).unwrap();
}

#[test]
fn roundtrip_preserves_16bit_pixels() {
    let img = Rgb16Image::from_fn(ImageDims::new(7, 5).unwrap(), |x, y, c| {
        u16::try_from((x * 131 + y * 977 + u32::try_from(c).unwrap() * 4099) % 65536).unwrap()
    })
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("out.tif");
    let (sha_out, meta_ok) =
        write_tiff_rgb16_atomic(&p, &img, None, TiffCompression::None, false).unwrap();
    assert!(meta_ok);
    assert_eq!(sha_out.len(), 64);

    assert_eq!(read_tiff_dims(&p).unwrap(), ImageDims::new(7, 5).unwrap());

    let (back, _meta, sha_in) = read_tiff_rgb16(
        &p,
        IoLimits {
            max_pixels: 1_000_000,
        },
    )
    .unwrap();
    assert_eq!(back, img);
    assert_eq!(sha_in, sha_out);

    let (back_u, _) = read_tiff_rgb16_unhashed(
        &p,
        IoLimits {
            max_pixels: 1_000_000,
        },
    )
    .unwrap();
    assert_eq!(back_u, img);
}

#[test]
fn rgb8_expanded_with_257() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("rgb8.tif");
    let mut enc = TiffEncoder::new(File::create(&p).unwrap()).unwrap();
    enc.write_image::<RGB8>(2, 1, &[0, 128, 255, 1, 2, 3])
        .unwrap();

    let (img, _, _) = read_tiff_rgb16(&p, IoLimits { max_pixels: 100 }).unwrap();
    assert_eq!(img.pixels, vec![0, 128 * 257, 255 * 257, 257, 514, 771]);
}

#[test]
fn display_p3_and_linear_srgb_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let p3 = dir.path().join("display_p3.tif");
    let lin = dir.path().join("linear_srgb.tif");
    write_tiff_with_icc(&p3, &make_display_p3_icc());
    write_tiff_with_icc(&lin, &make_linear_srgb_icc());

    for path in [&p3, &lin] {
        let err = read_tiff_rgb16(
            path,
            IoLimits {
                max_pixels: 1_000_000,
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, IoError::UnsupportedProfile(_)),
            "expected profile rejection for {}: {err:?}",
            path.display()
        );
    }
}

#[test]
fn alpha_and_rotated_tiffs_are_rejected() {
    let dir = tempfile::tempdir().unwrap();

    let rgba = dir.path().join("rgba.tif");
    let mut enc = TiffEncoder::new(File::create(&rgba).unwrap()).unwrap();
    enc.write_image::<RGBA16>(2, 2, &[0u16; 2 * 2 * 4]).unwrap();
    assert!(matches!(
        read_tiff_rgb16(&rgba, IoLimits { max_pixels: 100 }),
        Err(IoError::UnsupportedLayout(_))
    ));

    let rot = dir.path().join("rot.tif");
    let mut buf = Cursor::new(Vec::new());
    let mut enc = TiffEncoder::new(&mut buf).unwrap();
    let mut img = enc.new_image::<RGB16>(2, 2).unwrap();
    img.encoder().write_tag(Tag::Orientation, 6u16).unwrap();
    img.write_data(&[0u16; 2 * 2 * 3]).unwrap();
    std::fs::write(&rot, buf.into_inner()).unwrap();
    assert!(matches!(
        read_tiff_rgb16(&rot, IoLimits { max_pixels: 100 }),
        Err(IoError::UnsupportedLayout(_))
    ));
}

#[test]
fn too_many_pixels_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("big.tif");
    let img = Rgb16Image::filled(ImageDims::new(10, 10).unwrap(), [1, 2, 3]).unwrap();
    write_tiff_rgb16_atomic(&p, &img, None, TiffCompression::None, false).unwrap();

    assert!(matches!(
        read_tiff_rgb16(&p, IoLimits { max_pixels: 50 }),
        Err(IoError::TooManyPixels)
    ));
}

#[test]
fn deflate_roundtrip_preserves_16bit_pixels() {
    assert!(tiff_compression_supported(TiffCompression::None));
    assert!(tiff_compression_supported(TiffCompression::Deflate));

    let img = Rgb16Image::from_fn(ImageDims::new(13, 9).unwrap(), |x, y, c| {
        u16::try_from((x * 131 + y * 977 + u32::try_from(c).unwrap() * 4099) % 65536).unwrap()
    })
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("deflate.tif");
    let (sha_out, meta_ok) =
        write_tiff_rgb16_atomic(&p, &img, None, TiffCompression::Deflate, false).unwrap();
    assert!(meta_ok);
    assert_eq!(sha_out.len(), 64);

    let (back, _meta, sha_in) = read_tiff_rgb16(
        &p,
        IoLimits {
            max_pixels: 1_000_000,
        },
    )
    .unwrap();
    assert_eq!(back, img);
    assert_eq!(sha_in, sha_out);
}

#[test]
fn deflate_compresses_smooth_image_smaller_than_none() {
    let img = Rgb16Image::filled(ImageDims::new(128, 128).unwrap(), [12345, 23456, 34567]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let p_none = dir.path().join("none.tif");
    let p_deflate = dir.path().join("deflate.tif");

    write_tiff_rgb16_atomic(&p_none, &img, None, TiffCompression::None, false).unwrap();
    write_tiff_rgb16_atomic(&p_deflate, &img, None, TiffCompression::Deflate, false).unwrap();

    let none_len = std::fs::metadata(&p_none).unwrap().len();
    let deflate_len = std::fs::metadata(&p_deflate).unwrap().len();
    assert!(
        deflate_len < none_len,
        "expected deflate ({deflate_len}) < uncompressed ({none_len})"
    );
}

#[test]
fn jpeg_at_max_u16_does_not_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("out.jpg");
    let img = Rgb16Image::filled(ImageDims::new(4, 4).unwrap(), [65535, 32768, 0]).unwrap();
    let (sha, _) = write_jpeg_rgb8_atomic(&p, &img, None, 95, false).unwrap();
    assert_eq!(sha.len(), 64);
    assert!(p.exists());
}

#[test]
fn resolve_output_path_guards_and_noclobber() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.tif");
    std::fs::write(&input, b"input").unwrap();

    assert!(matches!(
        resolve_output_path(&input, dir.path(), false),
        Err(IoError::OutputIsDirectory)
    ));
    assert!(matches!(
        resolve_output_path(&input, &input, true),
        Err(IoError::SameInputOutput)
    ));

    let hard = dir.path().join("hard.tif");
    std::fs::hard_link(&input, &hard).unwrap();
    assert!(matches!(
        resolve_output_path(&input, &hard, true),
        Err(IoError::SameInputOutput)
    ));

    let existing = dir.path().join("exists.tif");
    std::fs::write(&existing, b"keep-me").unwrap();
    assert!(matches!(
        resolve_output_path(&input, &existing, false),
        Err(IoError::OutputExists)
    ));
    let img = Rgb16Image::filled(ImageDims::new(2, 2).unwrap(), [1, 2, 3]).unwrap();
    assert!(matches!(
        write_tiff_rgb16_atomic(&existing, &img, None, TiffCompression::None, false),
        Err(IoError::OutputExists)
    ));
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep-me");
}

#[test]
fn preflight_output_dry_run_and_probe() {
    let dir = tempfile::tempdir().unwrap();
    preflight_output(dir.path(), 1024, false, false).unwrap();
    preflight_output(dir.path(), 1024, false, true).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn read_mask_png_rgba_ignores_alpha_and_uses_bt709() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("mask.png");
    let mut img = image::RgbaImage::new(2, 1);
    img.put_pixel(0, 0, image::Rgba([255, 0, 0, 0])); // BT.709 red ~= 54, alpha ignored
    img.put_pixel(1, 0, image::Rgba([0, 255, 0, 128])); // BT.709 green ~= 182, alpha ignored
    img.save(&p).unwrap();

    let (mask, sha) = read_mask(&p, IoLimits { max_pixels: 100 }).unwrap();
    assert_eq!(sha.len(), 64);
    assert_eq!(mask.dims, ImageDims::new(2, 1).unwrap());
    assert!((i32::from(mask.data[0]) - 54).abs() <= 1);
    assert!((i32::from(mask.data[1]) - 182).abs() <= 1);
}
