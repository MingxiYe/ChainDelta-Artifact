use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OracleConfig {
    // Simplified config - no filtering options needed
}

impl Default for OracleConfig {
    fn default() -> Self {
        Self {}
    }
}