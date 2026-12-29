#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
//! Tag-sorted, uncompressed 16-bit linear DNG writer for Birdproc.

pub mod error;
pub mod tags;
pub mod writer;

pub use error::DngError;
pub use tags::{
    AS_SHOT_NEUTRAL_DENOM, COLOR_MATRIX_DENOM, TagEntry, TagValue, TiffType, build_ifd_entries,
    tag_id,
};
pub use writer::{LinearDng, encode_linear_dng, write_linear_dng_atomic};

#[cfg(test)]
mod tests {
    use bird_core::ImageDims;
    use bird_raw::RawMetadata;

    use super::*;

    fn sample_metadata() -> RawMetadata {
        RawMetadata {
            make: "Canon".to_owned(),
            model: "Canon EOS R7".to_owned(),
            unique_camera_model: "Canon EOS R7".to_owned(),
            orientation: 1,
            datetime: Some("2026:12:28 12:34:56".to_owned()),
            color_matrix1: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            color_matrix2: Some([[0.9, -0.1, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.8]]),
            illuminant1: 21,
            illuminant2: Some(17),
            as_shot_neutral: [0.5, 1.0, 0.6],
            extra_exif: None,
        }
    }

    #[test]
    fn ifd_entries_are_strictly_sorted_and_typed() {
        let dims = ImageDims::new(4, 2).unwrap();
        let meta = sample_metadata();
        let entries = build_ifd_entries(dims, &meta).unwrap();

        for w in entries.windows(2) {
            assert!(
                w[0].tag < w[1].tag,
                "expected strictly ascending tags, got {} then {}",
                w[0].tag,
                w[1].tag
            );
        }

        let find = |id: u16| entries.iter().find(|e| e.tag == id).unwrap();
        assert_eq!(
            find(tag_id::PHOTOMETRIC_INTERPRETATION).value,
            TagValue::Short(vec![34892])
        );
        assert_eq!(
            find(tag_id::SAMPLES_PER_PIXEL).value,
            TagValue::Short(vec![3])
        );
        assert_eq!(
            find(tag_id::BITS_PER_SAMPLE).value,
            TagValue::Short(vec![16, 16, 16])
        );
        assert_eq!(find(tag_id::COMPRESSION).value, TagValue::Short(vec![1]));
        assert_eq!(
            find(tag_id::PLANAR_CONFIGURATION).value,
            TagValue::Short(vec![1])
        );
        assert_eq!(find(tag_id::ORIENTATION).value, TagValue::Short(vec![1]));
        assert_eq!(
            find(tag_id::DNG_VERSION).value,
            TagValue::Byte(vec![1, 4, 0, 0])
        );
        assert_eq!(
            find(tag_id::DNG_BACKWARD_VERSION).value,
            TagValue::Byte(vec![1, 1, 0, 0])
        );
        assert_eq!(
            find(tag_id::BLACK_LEVEL).value,
            TagValue::Long(vec![0, 0, 0])
        );
        assert_eq!(
            find(tag_id::WHITE_LEVEL).value,
            TagValue::Long(vec![65535, 65535, 65535])
        );

        match &find(tag_id::COLOR_MATRIX_1).value {
            TagValue::SRational(v) => {
                assert_eq!(v.len(), 9);
                assert_eq!(v[0], (10_000, COLOR_MATRIX_DENOM));
            }
            other => panic!("unexpected ColorMatrix1 value: {other:?}"),
        }

        match &find(tag_id::AS_SHOT_NEUTRAL).value {
            TagValue::Rational(v) => {
                assert_eq!(v.len(), 3);
                assert_eq!(v[0], (500_000, AS_SHOT_NEUTRAL_DENOM));
                assert_eq!(v[1], (1_000_000, AS_SHOT_NEUTRAL_DENOM));
                assert_eq!(v[2], (600_000, AS_SHOT_NEUTRAL_DENOM));
            }
            other => panic!("unexpected AsShotNeutral value: {other:?}"),
        }

        match &find(tag_id::DATE_TIME).value {
            TagValue::Ascii(b) => {
                assert_eq!(b.len(), 20);
                assert_eq!(b[19], 0);
            }
            other => panic!("unexpected DateTime value: {other:?}"),
        }
    }

    #[test]
    fn datetime_omitted_when_none() {
        let dims = ImageDims::new(4, 2).unwrap();
        let mut meta = sample_metadata();
        meta.datetime = None;
        let entries = build_ifd_entries(dims, &meta).unwrap();
        assert!(!entries.iter().any(|e| e.tag == tag_id::DATE_TIME));
    }

    #[test]
    fn rejects_invalid_rgb_len_and_metadata() {
        let dims = ImageDims::new(2, 2).unwrap();
        let meta = sample_metadata();
        let bad_rgb = vec![0u16; 3];
        let dng = LinearDng {
            rgb: &bad_rgb,
            dims,
            metadata: &meta,
            software: "birdproc",
        };
        assert!(matches!(encode_linear_dng(&dng), Err(DngError::Layout(_))));

        let mut bad_meta = sample_metadata();
        bad_meta.as_shot_neutral[0] = -1.0;
        assert!(matches!(
            build_ifd_entries(dims, &bad_meta),
            Err(DngError::Encode(_))
        ));

        let mut bad_cm = sample_metadata();
        bad_cm.color_matrix1[0][0] = f32::NAN;
        assert!(matches!(
            build_ifd_entries(dims, &bad_cm),
            Err(DngError::Encode(_))
        ));
    }

    #[test]
    fn atomic_write_respects_overwrite_flag() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.linear.dng");
        let dims = ImageDims::new(2, 2).unwrap();
        let meta = sample_metadata();
        let rgb = vec![1000u16; 2 * 2 * 3];
        let dng = LinearDng {
            rgb: &rgb,
            dims,
            metadata: &meta,
            software: "birdproc",
        };

        let sha = write_linear_dng_atomic(&path, &dng, false).unwrap();
        assert_eq!(sha.len(), 64);

        assert!(matches!(
            write_linear_dng_atomic(&path, &dng, false),
            Err(DngError::OutputExists)
        ));

        let sha2 = write_linear_dng_atomic(&path, &dng, true).unwrap();
        assert_eq!(sha, sha2);

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..2], b"II");
        assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), 42);
    }
}
