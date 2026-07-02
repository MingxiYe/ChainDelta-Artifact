use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::Duration};
use crate::error::Error;
use crate::coverage::analyzer::DifferentialConfig;
use clap::Parser;

#[derive(Parser, Debug)]
#[command(
    name = "chaindelta",
    about = "Differential fuzzer for blockchain clients.",
    version = "0.2.0"
)]
pub struct CliOptions {
    #[arg(
        long,
        help = "Path to the fuzzer configuration file.",
        default_value = "config.toml"
    )]
    pub config_path: PathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "mode")]
pub enum FuzzerConfig {
    #[serde(rename = "manual")]
    Manual {
        target1: TargetNode,
        target2: TargetNode,
        fuzzer: FuzzerSettings,
        
        /// Path to call graph report JSON file from go-fuzz-instrumenter (ONLY needed field)
        #[serde(default = "default_callgraph_path")]
        callgraph_report_path: PathBuf,
        
        /// Differential configuration
        #[serde(default)]
        differential_config: DifferentialConfig,
    },
    
    #[serde(rename = "kurtosis")]
    Kurtosis {
        fuzzer: FuzzerSettings,
        
        /// Path to Kurtosis YAML configuration file (SIMPLE!)
        kurtosis_config_path: PathBuf,
        
        /// Enclave name for this fuzzing session
        enclave_name: String,
        
        /// Auto cleanup when done (optional)
        #[serde(default = "default_auto_cleanup")]
        auto_cleanup: bool,
        
        /// Path to call graph report JSON file (will be populated by Kurtosis build)
        #[serde(default = "default_callgraph_path")]
        callgraph_report_path: PathBuf,
        
        /// Differential configuration
        #[serde(default)]
        differential_config: DifferentialConfig,
    },
}

fn default_auto_cleanup() -> bool {
    true
}

fn default_callgraph_path() -> PathBuf {
    PathBuf::from("instrumented_target_data/callgraph_report.json")
}

// EXISTING structures remain unchanged for backward compatibility
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TargetNode {
    pub exec_path: PathBuf,
    pub rpc_addr: String,
    pub exec_args: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FuzzerSettings {
    pub corpus_dir: PathBuf,
    pub output_dir: PathBuf,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    pub log_dir: Option<PathBuf>,
}

fn default_timeout() -> u64 {
    5000
}

impl FuzzerConfig {
    pub fn load_from_path(path: &PathBuf) -> Result<Self, Error> {
        let content = fs::read_to_string(path)
            .map_err(|e| Error::Validation(format!("Failed to read config file: {}", e)))?;
        let config: FuzzerConfig = toml::from_str(&content)
            .map_err(|e| Error::Validation(format!("Failed to parse config file: {}", e)))?;
        config.validate()?;
        Ok(config)
    }

    pub fn is_kurtosis_mode(&self) -> bool {
        matches!(self, FuzzerConfig::Kurtosis { .. })
    }
    
    pub fn is_manual_mode(&self) -> bool {
        matches!(self, FuzzerConfig::Manual { .. })
    }

    // Helper functions to eliminate match patterns
    pub fn get_fuzzer_settings(&self) -> &FuzzerSettings {
        match self {
            FuzzerConfig::Manual { fuzzer, .. } => fuzzer,
            FuzzerConfig::Kurtosis { fuzzer, .. } => fuzzer,
        }
    }
    
    pub fn get_output_dir(&self) -> &PathBuf {
        &self.get_fuzzer_settings().output_dir
    }
    
    pub fn get_corpus_dir(&self) -> &PathBuf {
        &self.get_fuzzer_settings().corpus_dir
    }
    
    pub fn get_callgraph_path(&self) -> &PathBuf {
        match self {
            FuzzerConfig::Manual { callgraph_report_path, .. } => callgraph_report_path,
            FuzzerConfig::Kurtosis { callgraph_report_path, .. } => callgraph_report_path,
        }
    }
    
    pub fn get_differential_config(&self) -> &DifferentialConfig {
        match self {
            FuzzerConfig::Manual { differential_config, .. } => differential_config,
            FuzzerConfig::Kurtosis { differential_config, .. } => differential_config,
        }
    }

    pub fn get_timeout_duration(&self) -> Duration {
        Duration::from_millis(self.get_fuzzer_settings().timeout_ms)
    }

    fn validate(&self) -> Result<(), Error> {
        match self {
            FuzzerConfig::Manual { target1, target2, fuzzer, .. } => {
                if !target1.exec_path.exists() {
                    return Err(Error::Validation(format!(
                        "Execution path for target1 does not exist: {}",
                        target1.exec_path.display()
                    )));
                }
                if !target2.exec_path.exists() {
                    return Err(Error::Validation(format!(
                        "Execution path for target2 does not exist: {}",
                        target2.exec_path.display()
                    )));
                }
                self.validate_fuzzer_settings(fuzzer)
            }
            FuzzerConfig::Kurtosis { fuzzer, kurtosis_config_path, .. } => {
                if !kurtosis_config_path.exists() {
                    return Err(Error::Validation(format!(
                        "Kurtosis config path does not exist: {}",
                        kurtosis_config_path.display()
                    )));
                }
                self.validate_fuzzer_settings(fuzzer)
            }
        }
    }

    fn validate_fuzzer_settings(&self, fuzzer: &FuzzerSettings) -> Result<(), Error> {
        if !fuzzer.corpus_dir.exists() {
            return Err(Error::Validation(format!(
                "Corpus path does not exist: {}",
                fuzzer.corpus_dir.display()
            )));
        }
        if !fuzzer.output_dir.exists() {
            if let Err(e) = std::fs::create_dir_all(&fuzzer.output_dir) {
                return Err(Error::Validation(format!(
                    "Failed to create output directory {}: {}",
                    fuzzer.output_dir.display(),
                    e
                )));
            } else {
                log::info!(
                    "[+] Created output directory: {}",
                    fuzzer.output_dir.display()
                );
            }
        } else if !fuzzer.output_dir.is_dir() {
            return Err(Error::Validation(format!(
                "Output path exists but is not a directory: {}",
                fuzzer.output_dir.display()
            )));
        }
        Ok(())
    }
}