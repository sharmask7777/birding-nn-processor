//! `birdproc presets` subcommands: `list`, `show`.

use crate::args::{PresetsArgs, PresetsCommand};
use crate::exit::CliError;
use crate::recipe::{list_presets, load_finish_preset_by_name};

pub(crate) fn run(args: &PresetsArgs) -> Result<(), CliError> {
    match &args.command {
        PresetsCommand::List { workflow, json } => {
            let items = list_presets(workflow.as_str());
            if *json {
                let out = serde_json::to_string_pretty(&items)
                    .map_err(|e| CliError::io(format!("JSON serialization error: {e}")))?;
                println!("{out}");
            } else {
                for item in &items {
                    println!("{:<20} {:<10} {}", item.name, item.workflow, item.source);
                }
            }
        }
        PresetsCommand::Show {
            name,
            workflow,
            json,
        } => {
            if workflow.as_str() != "finish" {
                return Err(CliError::usage(format!(
                    "no presets available for workflow '{}'",
                    workflow.as_str()
                )));
            }
            let (cfg, notice) = load_finish_preset_by_name(name)?;
            if let Some(n) = notice {
                eprintln!("note: {n}");
            }
            if *json {
                let out = serde_json::to_string_pretty(&cfg)
                    .map_err(|e| CliError::io(format!("JSON serialization error: {e}")))?;
                println!("{out}");
            } else {
                let out = toml::to_string_pretty(&cfg)
                    .map_err(|e| CliError::io(format!("TOML serialization error: {e}")))?;
                print!("{out}");
            }
        }
    }
    Ok(())
}
