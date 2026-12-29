//! Preset listing and loading helpers for the UI forms.

use std::path::Path;

use bird_core::{FinishConfig, PrepareConfig};
use bird_workflow::{
    builtin_finish_preset, builtin_prepare_preset, load_finish_preset_file,
    load_prepare_preset_file,
};

/// Registry of built-in and optional user-supplied presets.
#[derive(Debug, Clone, Default)]
pub struct PresetList {
    names: Vec<&'static str>,
}

impl PresetList {
    /// Returns the built-in preset list.
    pub fn builtin() -> Self {
        Self {
            names: vec!["faithful", "rescue", "r7-natural"],
        }
    }

    /// Returns the canonical built-in preset names.
    pub fn names(&self) -> Vec<&'static str> {
        self.names.clone()
    }

    /// Load a Finish preset by name, checking `user_dir/<name>.toml` first if provided.
    ///
    /// # Errors
    /// Returns a human-readable error if the preset cannot be found or parsed.
    #[allow(clippy::unused_self)]
    pub fn load_finish(&self, name: &str, user_dir: Option<&Path>) -> Result<FinishConfig, String> {
        if let Some(dir) = user_dir {
            let candidate = dir.join(format!("{name}.toml"));
            if candidate.exists() {
                return load_finish_preset_file(&candidate).map_err(|e| e.to_string());
            }
        }
        builtin_finish_preset(name).ok_or_else(|| format!("unknown finish preset '{name}'"))
    }

    /// Load a Prepare preset by name, checking `user_dir/<name>.toml` first if provided.
    ///
    /// # Errors
    /// Returns a human-readable error if the preset cannot be found or parsed.
    #[allow(clippy::unused_self)]
    pub fn load_prepare(
        &self,
        name: &str,
        user_dir: Option<&Path>,
    ) -> Result<PrepareConfig, String> {
        if let Some(dir) = user_dir {
            let candidate = dir.join(format!("{name}.toml"));
            if candidate.exists() {
                return load_prepare_preset_file(&candidate).map_err(|e| e.to_string());
            }
        }
        builtin_prepare_preset(name).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_preset_list_loads_known_presets() {
        let list = PresetList::builtin();
        assert!(list.names().contains(&"faithful"));
        assert!(list.names().contains(&"rescue"));
        assert!(list.names().contains(&"r7-natural"));
        assert!(list.load_finish("faithful", None).is_ok());
        assert!(list.load_finish("rescue", None).is_ok());
        assert!(list.load_prepare("r7-natural", None).is_ok());
        assert!(list.load_finish("does-not-exist", None).is_err());
    }
}
