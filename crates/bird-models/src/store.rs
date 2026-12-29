//! Hash-pinned on-disk model store management.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};

use bird_core::{ModelId, UpscaleModel};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::error::ModelError;
use crate::manifest::{MODEL_REGISTRY, ModelDescriptor, model_spec};
use crate::session::{ExecutionProvider, ModelSession};

/// Workflow subset for scoped model verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkflowScope {
    /// Finish upscaling models (`RealPLKSR` and `BSRGAN`).
    Finish,
    /// Raw preparation models (`Okeinla`).
    Prepare,
}

/// Scope passed to [`ModelStore::verify_scope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyScope {
    /// Verify every model in [`MODEL_REGISTRY`].
    All,
    /// Verify models belonging to a specific workflow.
    Workflow(WorkflowScope),
    /// Verify a single model.
    Model(ModelId),
}

/// Current installation and hash state of a pinned model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    /// Present and SHA-256 matches the pinned manifest.
    Installed,
    /// File does not exist at the expected store path.
    Missing,
    /// File exists but SHA-256 does not match.
    HashMismatch {
        /// Expected lowercase hex digest.
        expected: String,
        /// Actual lowercase hex digest.
        actual: String,
    },
}

/// Status entry returned by [`ModelStore::verify_all`] and [`ModelStore::verify_scope`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelStatus {
    /// Logical model identifier.
    pub id: ModelId,
    /// Expected path inside the model store.
    pub path: PathBuf,
    /// Verification state.
    pub state: ModelState,
}

/// Verified handle for a single model file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedModel {
    /// Descriptor from [`MODEL_REGISTRY`].
    pub descriptor: &'static ModelDescriptor,
    /// Full path to the verified ONNX file.
    pub path: PathBuf,
}

/// Per-model outcome of [`ModelStore::install_from`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// Models newly copied and verified.
    pub imported: Vec<ModelId>,
    /// Models already installed with matching SHA-256.
    pub already_valid: Vec<ModelId>,
    /// Models not found in the source directory.
    pub missing: Vec<ModelId>,
    /// Models whose source or existing destination failed SHA-256 verification.
    pub mismatched: Vec<ModelId>,
}

/// Hash-pinned model store rooted at a local directory.
#[derive(Debug, Clone)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    /// Create a new store handle rooted at `root`.
    pub const fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Root directory of this model store.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Expected filesystem path for `id`.
    pub fn model_path(&self, id: ModelId) -> PathBuf {
        self.root.join(model_spec(id).store_rel_path)
    }

    /// Directory used to cache compiled `CoreML` models.
    pub fn coreml_cache_dir(&self) -> PathBuf {
        self.root.join(".coreml-cache")
    }

    /// Verify a single model's presence and SHA-256 digest.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::Missing`], [`ModelError::HashMismatch`], or [`ModelError::Io`].
    pub fn verify(&self, id: ModelId) -> Result<VerifiedModel, ModelError> {
        let descriptor = model_spec(id);
        let path = self.root.join(descriptor.store_rel_path);
        if !path.exists() {
            return Err(ModelError::Missing { id, path });
        }
        let actual = sha256_file(&path)?;
        if !actual.eq_ignore_ascii_case(descriptor.sha256) {
            return Err(ModelError::HashMismatch {
                id,
                expected: descriptor.sha256.to_owned(),
                actual,
            });
        }
        Ok(VerifiedModel { descriptor, path })
    }

    /// Verify every model in [`MODEL_REGISTRY`].
    pub fn verify_all(&self) -> Vec<ModelStatus> {
        self.verify_scope(VerifyScope::All)
    }

    /// Verify models matching `scope`.
    pub fn verify_scope(&self, scope: VerifyScope) -> Vec<ModelStatus> {
        MODEL_REGISTRY
            .iter()
            .filter(|desc| match scope {
                VerifyScope::All => true,
                VerifyScope::Workflow(WorkflowScope::Finish) => desc.upscale_model.is_some(),
                VerifyScope::Workflow(WorkflowScope::Prepare) => desc.id == ModelId::Okeinla,
                VerifyScope::Model(id) => desc.id == id,
            })
            .map(|desc| {
                let path = self.root.join(desc.store_rel_path);
                let state = match self.verify(desc.id) {
                    Ok(_) => ModelState::Installed,
                    Err(ModelError::HashMismatch {
                        expected, actual, ..
                    }) => ModelState::HashMismatch { expected, actual },
                    Err(_) => ModelState::Missing,
                };
                ModelStatus {
                    id: desc.id,
                    path,
                    state,
                }
            })
            .collect()
    }

    /// Import pinned models from a darktable model directory `source`.
    ///
    /// When `only` is `Some(id)`, only that model is inspected/imported.
    /// Existing files with a matching SHA-256 are left untouched and reported in
    /// `already_valid`. Mismatched source or destination files are never overwritten
    /// and are recorded in `mismatched`.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError::Io`] if destination directories or temp files cannot be created.
    pub fn install_from(
        &self,
        source: &Path,
        only: Option<ModelId>,
    ) -> Result<ImportReport, ModelError> {
        let mut report = ImportReport::default();

        for desc in MODEL_REGISTRY {
            if let Some(target) = only
                && desc.id != target
            {
                continue;
            }

            let dst = self.root.join(desc.store_rel_path);
            let src = source.join(desc.darktable_rel_path);

            if !src.exists() {
                report.missing.push(desc.id);
                continue;
            }

            let src_hash = sha256_file(&src)?;
            if !src_hash.eq_ignore_ascii_case(desc.sha256) {
                report.mismatched.push(desc.id);
                continue;
            }

            if dst.exists() {
                let dst_hash = sha256_file(&dst)?;
                if dst_hash.eq_ignore_ascii_case(desc.sha256) {
                    report.already_valid.push(desc.id);
                } else {
                    report.mismatched.push(desc.id);
                }
                continue;
            }

            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
                let mut tmp = NamedTempFile::new_in(parent)?;
                let mut reader = BufReader::new(File::open(&src)?);
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let n = reader.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    tmp.write_all(&buf[..n])?;
                }
                tmp.as_file().sync_all()?;
                match tmp.persist_noclobber(&dst) {
                    Ok(_) => {
                        if let Ok(dir) = File::open(parent) {
                            let _ = dir.sync_all();
                        }
                    }
                    Err(e) => {
                        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                            let existing_hash = sha256_file(&dst)?;
                            if existing_hash.eq_ignore_ascii_case(desc.sha256) {
                                report.already_valid.push(desc.id);
                                continue;
                            }
                            report.mismatched.push(desc.id);
                            continue;
                        }
                        return Err(ModelError::Io(e.error));
                    }
                }
            }

            let verified_hash = sha256_file(&dst)?;
            if verified_hash.eq_ignore_ascii_case(desc.sha256) {
                report.imported.push(desc.id);
            } else {
                report.mismatched.push(desc.id);
            }
        }

        Ok(report)
    }

    /// Verify `model` and open an ONNX Runtime session using `ep`.
    ///
    /// # Errors
    ///
    /// Returns [`ModelError`] if verification fails or session creation fails.
    pub fn session(
        &self,
        model: UpscaleModel,
        ep: ExecutionProvider,
    ) -> Result<ModelSession, ModelError> {
        let verified = self.verify(model.model_id())?;
        let cache_dir = self.coreml_cache_dir();
        ModelSession::open(&verified, model, ep, &cache_dir)
    }
}

/// Compute the lowercase hex SHA-256 digest of a file in streaming chunks.
fn sha256_file(path: &Path) -> Result<String, std::io::Error> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}
