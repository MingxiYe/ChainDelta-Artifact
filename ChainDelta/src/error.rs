use libafl::Error as LibAflError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("LibAFL error: {0}")]
    LibAFL(#[from] LibAflError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Configuration validation error: {0}")]
    Validation(String),

    #[error("Kurtosis command failed: {0}")]
    KurtosisCommand(std::io::Error),

    #[error("Kurtosis launch failed: {0}")]
    KurtosisLaunchFailed(String),

    #[error("Service not found: {0}")]
    ServiceNotFound(String),

    #[error("JSON parsing error: {0}")]
    JsonParse(#[from] serde_json::Error),
    
    #[error("YAML parsing error: {0}")]
    YamlParse(#[from] serde_yaml::Error),

    #[error("Process start failed for {0}: {1}")]
    ProcessStartFailed(String, std::io::Error),

    #[error("HTTP request failed: {0}")]
    HttpRequest(#[from] reqwest::Error),
}

// Alias for backward compatibility
pub type ChainDeltaError = Error;