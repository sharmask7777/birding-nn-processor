//! Bounded Kani model-checking harnesses for `bird-core`.

use crate::{
    CropRect, FinishConfig, ImageDims, MAX_OUTPUT_PIXELS, Mode, RunPolicy, UpscaleModel,
    axis_spans, axis_weights, checked_weight_sum, mask_alpha, validate_finish,
    validate_finish_fields,
};

#[kani::proof]
#[kani::unwind(16)]
fn axis_spans_cover_bounded() {
    let extent: u32 = kani::any();
    let tile: u32 = kani::any();
    let overlap: u32 = kani::any();
    let p: u32 = kani::any();
    kani::assume((1..=12).contains(&extent));
    kani::assume((1..=6).contains(&tile));
    kani::assume(overlap < tile);
    kani::assume(p < extent);

    let Ok(spans) = axis_spans(extent, tile, overlap) else {
        kani::assert(false, "valid inputs must produce spans");
        return;
    };

    let mut covered = false;
    let mut i = 0usize;
    while i < spans.len() {
        let s = spans[i];
        assert!(s.len > 0 && s.start + s.len <= extent);
        if s.start <= p && p < s.start + s.len {
            covered = true;
        }
        i += 1;
    }
    assert!(covered);
}

#[kani::proof]
#[kani::unwind(8)]
fn axis_weights_positive() {
    let len: u32 = kani::any();
    let overlap: u32 = kani::any();
    let i: u32 = kani::any();
    kani::assume((1..=6).contains(&len));
    kani::assume(overlap <= 8);
    kani::assume(i < len);

    let Ok(weights) = axis_weights(len, overlap) else {
        kani::assert(false, "valid inputs must produce weights");
        return;
    };
    assert!(weights.len() == len as usize);
    assert!(weights[i as usize] >= 1);
}

#[kani::proof]
#[kani::unwind(10)]
fn weight_accumulator_no_overflow() {
    const MAX_WEIGHT: u32 = 513 * 513;
    let mut terms = [0u32; 9];
    let mut i = 0usize;
    while i < terms.len() {
        let w: u32 = kani::any();
        kani::assume(w <= MAX_WEIGHT);
        terms[i] = w;
        i += 1;
    }
    let Ok(sum) = checked_weight_sum(&terms) else {
        kani::assert(false, "9 bounded tile weights must not overflow u32");
        return;
    };
    assert!(sum <= 9 * MAX_WEIGHT);
}

#[kani::proof]
fn validate_policy_gates() {
    let mode_idx: u8 = kani::any();
    let model_idx: u8 = kani::any();
    let allow_generative: bool = kani::any();
    let allow_4x: bool = kani::any();
    let overlap: u32 = kani::any();
    kani::assume(mode_idx < 2);
    kani::assume(model_idx < 4);
    kani::assume(overlap <= 128 && overlap.is_multiple_of(8));

    let mode = if mode_idx == 0 {
        Mode::Faithful
    } else {
        Mode::Rescue
    };
    let model = match model_idx {
        0 => UpscaleModel::RealPlkSrX2,
        1 => UpscaleModel::BsrGanX2,
        2 => UpscaleModel::RealPlkSrX4,
        _ => UpscaleModel::BsrGanX4,
    };
    let mut cfg = FinishConfig::faithful();
    cfg.mode = mode;
    cfg.upscale_model = model;
    cfg.overlap = overlap;
    let policy = RunPolicy {
        allow_generative,
        allow_4x,
        overwrite: false,
    };

    if validate_finish_fields(&cfg, policy).is_ok() {
        assert!((mode == Mode::Faithful) == !model.is_generative());
        assert!((mode == Mode::Rescue) == model.is_generative());
        assert!(!model.is_generative() || allow_generative);
        assert!(model.scale() != 4 || allow_4x);
    }
}

#[kani::proof]
fn crop_output_checked() {
    let in_w: u32 = kani::any();
    let in_h: u32 = kani::any();
    let x: u32 = kani::any();
    let y: u32 = kani::any();
    let w: u32 = kani::any();
    let h: u32 = kani::any();
    let Ok(input) = ImageDims::new(in_w, in_h) else {
        return;
    };

    let mut cfg = FinishConfig::faithful();
    cfg.crop = Some(CropRect {
        x,
        y,
        width: w,
        height: h,
    });
    if let Ok(validated) = validate_finish(&cfg, RunPolicy::default(), input) {
        let c = validated.crop;
        let scale = u64::from(cfg.upscale_model.scale());
        assert!(c.width > 0 && c.height > 0);
        assert!(u64::from(c.x) + u64::from(c.width) <= u64::from(input.width()));
        assert!(u64::from(c.y) + u64::from(c.height) <= u64::from(input.height()));
        assert!(u64::from(validated.output_dims.width()) == u64::from(c.width) * scale);
        assert!(u64::from(validated.output_dims.height()) == u64::from(c.height) * scale);
        assert!(validated.output_dims.pixel_count() <= MAX_OUTPUT_PIXELS);
    }
}

#[kani::proof]
fn mask_alpha_bounded() {
    let mask: u8 = kani::any();
    let strength: u8 = kani::any();
    kani::assume(strength <= 100);

    let prod = u32::from(mask).checked_mul(u32::from(strength));
    assert!(prod.is_some());
    let num = prod.unwrap().checked_add(127);
    assert!(num.is_some());

    let alpha = mask_alpha(mask, strength);
    assert!(alpha <= strength);
}

#[kani::proof]
fn bayer_tile_indices_in_bounds() {
    let qw: usize = kani::any();
    let qh: usize = kani::any();
    let tile_quads: usize = kani::any();
    let ty: usize = kani::any();
    let tx: usize = kani::any();
    let plane: usize = kani::any();
    let offset_x: usize = kani::any();
    let offset_y: usize = kani::any();

    kani::assume((1..=8).contains(&qw));
    kani::assume((1..=8).contains(&qh));
    kani::assume((1..=8).contains(&tile_quads));
    kani::assume(tx < tile_quads);
    kani::assume(ty < tile_quads);
    kani::assume(plane < 4);
    kani::assume(offset_x < qw);
    kani::assume(offset_y < qh);

    let qx = crate::mirror_index(offset_x + tx, qw);
    let qy = crate::mirror_index(offset_y + ty, qh);
    assert!(qx < qw);
    assert!(qy < qh);

    let sensor_w = 2 * qw;
    let sensor_len = sensor_w * (2 * qh);
    let s_idx = crate::quad_to_sensor_index(qx, qy, plane, sensor_w);
    assert!(s_idx < sensor_len);

    let nchw_len = 4 * tile_quads * tile_quads;
    let t_idx = crate::quad_nchw_index(plane, ty, tx, tile_quads);
    assert!(t_idx < nchw_len);
}

#[kani::proof]
fn prepare_overlap_valid() {
    let overlap: u32 = kani::any();
    let keep_orientation: bool = kani::any();
    let cfg = crate::PrepareConfig {
        overlap,
        keep_orientation,
        ..crate::PrepareConfig::default()
    };
    if let Ok(validated) = crate::validate_prepare(&cfg, RunPolicy::default()) {
        assert!(validated.overlap >= 16);
        assert!(validated.overlap <= 512);
        assert!(validated.overlap.is_multiple_of(16));
        assert!(validated.keep_orientation);
        assert!(validated.output == crate::PrepareOutput::LinearDng);
        assert!(validated.raw_model == crate::ModelId::Okeinla);
    }
}
