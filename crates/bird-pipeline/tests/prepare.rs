#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Integration tests for the Prepare CR3-to-linear-DNG pipeline.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use bird_core::{CancelToken, FloatImage, ImageDims, ModelId, PrepareConfig, RunPolicy};
use bird_models::ExecutionProvider;
use bird_pipeline::{DngEncoder, FrameDecoder, FrameDenoiser, PipelineError, prepare_with_backend};
use bird_raw::{BayerFrame, CfaPattern, RawMetadata};

fn synthetic_r7_frame(dims: ImageDims) -> BayerFrame {
    let n = usize::try_from(dims.pixel_count()).unwrap();
    BayerFrame {
        dims,
        cfa: CfaPattern::Rggb,
        samples: vec![1024; n],
        black: [512, 512, 512, 512],
        white: 16383,
        metadata: RawMetadata {
            make: "Canon".to_owned(),
            model: "Canon EOS R7".to_owned(),
            unique_camera_model: "Canon EOS R7".to_owned(),
            orientation: 1,
            datetime: None,
            color_matrix1: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            color_matrix2: None,
            illuminant1: 21,
            illuminant2: None,
            as_shot_neutral: [0.5, 1.0, 0.6],
            extra_exif: None,
        },
        is_c_raw: false,
    }
}

struct FakeDecoder {
    log: Rc<RefCell<Vec<&'static str>>>,
    frame: BayerFrame,
}

impl FrameDecoder for FakeDecoder {
    fn decode(&mut self, _path: &Path) -> Result<(BayerFrame, String), PipelineError> {
        self.log.borrow_mut().push("decode");
        Ok((self.frame.clone(), "a".repeat(64)))
    }
}

struct FakeDenoiser {
    log: Rc<RefCell<Vec<&'static str>>>,
    samples: Vec<f32>,
    dims: ImageDims,
}

impl Drop for FakeDenoiser {
    fn drop(&mut self) {
        self.log.borrow_mut().push("drop_denoiser");
    }
}

impl FrameDenoiser for FakeDenoiser {
    fn execution_provider(&self) -> ExecutionProvider {
        ExecutionProvider::Cpu
    }

    fn denoise(
        &mut self,
        _frame: &BayerFrame,
        _overlap: u32,
        cancel: &CancelToken,
        progress: &mut dyn FnMut(u32, u32),
    ) -> Result<(FloatImage, Vec<String>), PipelineError> {
        if cancel.is_cancelled() {
            return Err(PipelineError::Cancelled);
        }
        self.log.borrow_mut().push("denoise");
        progress(1, 1);
        Ok((
            FloatImage {
                dims: self.dims,
                data: self.samples.clone(),
            },
            vec!["test warning".to_owned()],
        ))
    }
}

struct FakeEncoder {
    log: Rc<RefCell<Vec<&'static str>>>,
    captured: Option<Vec<u16>>,
}

impl DngEncoder for FakeEncoder {
    fn encode(
        &mut self,
        _path: &Path,
        rgb16: &[u16],
        _dims: ImageDims,
        _metadata: &RawMetadata,
        _overwrite: bool,
    ) -> Result<String, PipelineError> {
        self.log.borrow_mut().push("encode");
        self.captured = Some(rgb16.to_vec());
        Ok("b".repeat(64))
    }
}

#[test]
fn prepare_runs_in_exact_order_and_drops_denoiser_before_encode() {
    let dir = std::env::temp_dir().join("birdproc_prepare_test_order");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.CR3");
    let output = dir.join("out.linear.dng");
    std::fs::write(&input, b"stub").unwrap();

    let dims = ImageDims::new(4, 2).unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut decoder = FakeDecoder {
        log: Rc::clone(&log),
        frame: synthetic_r7_frame(dims),
    };
    let denoiser = FakeDenoiser {
        log: Rc::clone(&log),
        samples: [0.0, 0.5, 1.0, -0.25, 1.5, 0.25].repeat(4),
        dims,
    };
    let mut encoder = FakeEncoder {
        log: Rc::clone(&log),
        captured: None,
    };

    let mut progress_calls = Vec::new();
    let report = prepare_with_backend(
        &mut decoder,
        denoiser,
        &mut encoder,
        &input,
        &output,
        &PrepareConfig::default(),
        RunPolicy::default(),
        &CancelToken::new(),
        &mut |done, total| progress_calls.push((done, total)),
    )
    .unwrap();

    assert_eq!(
        *log.borrow(),
        vec!["decode", "denoise", "drop_denoiser", "encode"]
    );
    assert_eq!(progress_calls, vec![(1, 1)]);
    assert_eq!(report.model_id, ModelId::Okeinla);
    assert_eq!(report.execution_provider, ExecutionProvider::Cpu);
    assert_eq!(report.input_dims, dims);
    assert_eq!(report.output_dims, dims);
    assert_eq!(report.input_sha256, "a".repeat(64));
    assert_eq!(report.output_sha256, "b".repeat(64));
    assert_eq!(report.warnings, vec!["test warning".to_owned()]);

    let rgb16 = encoder.captured.unwrap();
    assert_eq!(rgb16[0], 0);
    assert_eq!(rgb16[1], 32768);
    assert_eq!(rgb16[2], 65535);
    assert_eq!(rgb16[3], 0);
    assert_eq!(rgb16[4], 65535);
    assert_eq!(rgb16[5], 16384);

    // Sidecar must NOT be written by prepare_with_backend.
    assert!(!dir.join("out.linear.dng.birdproc.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prepare_rejects_non_finite_denoised_output_before_encode() {
    let dir = std::env::temp_dir().join("birdproc_prepare_test_nan");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.CR3");
    let output = dir.join("out.linear.dng");
    std::fs::write(&input, b"stub").unwrap();

    let dims = ImageDims::new(2, 2).unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut decoder = FakeDecoder {
        log: Rc::clone(&log),
        frame: synthetic_r7_frame(dims),
    };
    let mut samples = vec![0.5; 12];
    samples[5] = f32::NAN;
    let denoiser = FakeDenoiser {
        log: Rc::clone(&log),
        samples,
        dims,
    };
    let mut encoder = FakeEncoder {
        log: Rc::clone(&log),
        captured: None,
    };

    let err = prepare_with_backend(
        &mut decoder,
        denoiser,
        &mut encoder,
        &input,
        &output,
        &PrepareConfig::default(),
        RunPolicy::default(),
        &CancelToken::new(),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(err, PipelineError::InvalidOutput(_)));
    assert!(encoder.captured.is_none());
    assert_eq!(*log.borrow(), vec!["decode", "denoise", "drop_denoiser"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prepare_cancelled_before_start_does_not_decode_or_encode() {
    let dir = std::env::temp_dir().join("birdproc_prepare_test_cancel");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.CR3");
    let output = dir.join("out.linear.dng");
    std::fs::write(&input, b"stub").unwrap();

    let dims = ImageDims::new(2, 2).unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut decoder = FakeDecoder {
        log: Rc::clone(&log),
        frame: synthetic_r7_frame(dims),
    };
    let denoiser = FakeDenoiser {
        log: Rc::clone(&log),
        samples: vec![0.5; 12],
        dims,
    };
    let mut encoder = FakeEncoder {
        log: Rc::clone(&log),
        captured: None,
    };

    let cancel = CancelToken::new();
    cancel.cancel();

    let err = prepare_with_backend(
        &mut decoder,
        denoiser,
        &mut encoder,
        &input,
        &output,
        &PrepareConfig::default(),
        RunPolicy::default(),
        &cancel,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert_eq!(err, PipelineError::Cancelled);
    assert!(encoder.captured.is_none());
    assert_eq!(*log.borrow(), vec!["drop_denoiser"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prepare_existing_output_without_overwrite_fails_before_decode() {
    let dir = std::env::temp_dir().join("birdproc_prepare_test_exists");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.CR3");
    let output = dir.join("out.linear.dng");
    std::fs::write(&input, b"stub").unwrap();
    std::fs::write(&output, b"existing").unwrap();

    let dims = ImageDims::new(2, 2).unwrap();
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut decoder = FakeDecoder {
        log: Rc::clone(&log),
        frame: synthetic_r7_frame(dims),
    };
    let denoiser = FakeDenoiser {
        log: Rc::clone(&log),
        samples: vec![0.5; 12],
        dims,
    };
    let mut encoder = FakeEncoder {
        log: Rc::clone(&log),
        captured: None,
    };

    let err = prepare_with_backend(
        &mut decoder,
        denoiser,
        &mut encoder,
        &input,
        &output,
        &PrepareConfig::default(),
        RunPolicy::default(),
        &CancelToken::new(),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(err, PipelineError::Io(_)));
    assert_eq!(*log.borrow(), vec!["drop_denoiser"]);
    let _ = std::fs::remove_dir_all(&dir);
}
