//! Unified exit codes and CLI error type.

use std::fmt;
use std::process::ExitCode;

/// Success.
pub(crate) const EXIT_OK: u8 = 0;
/// Usage, config, policy, or path-guard error.
pub(crate) const EXIT_USAGE: u8 = 2;
/// Model missing, hash mismatch, or ONNX runtime failure.
pub(crate) const EXIT_MODEL: u8 = 3;
/// I/O, pipeline, or sidecar write failure.
pub(crate) const EXIT_IO: u8 = 4;
/// Cancelled by user.
pub(crate) const EXIT_CANCELLED: u8 = 5;
/// Not yet implemented.
#[allow(dead_code)]
pub(crate) const EXIT_NOT_IMPLEMENTED: u8 = 6;

/// Error carrying a unified Birdproc exit code and user-facing message.
#[derive(Debug)]
pub(crate) struct CliError {
    code: u8,
    message: String,
}

impl CliError {
    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_USAGE,
            message: message.into(),
        }
    }

    pub(crate) fn model(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_MODEL,
            message: message.into(),
        }
    }

    pub(crate) fn io(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_IO,
            message: message.into(),
        }
    }

    pub(crate) fn cancelled(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_CANCELLED,
            message: message.into(),
        }
    }

    pub(crate) const fn code(&self) -> u8 {
        self.code
    }

    pub(crate) fn exit_code(&self) -> ExitCode {
        ExitCode::from(self.code)
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
