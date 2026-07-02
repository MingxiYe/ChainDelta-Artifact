use crate::error::ChainDeltaError;
use async_trait::async_trait;

#[async_trait]
pub trait TargetManager {
    async fn start_targets(&mut self) -> Result<TargetPair, ChainDeltaError>;
    async fn cleanup(&self) -> Result<(), ChainDeltaError>;
}

#[derive(Debug, Clone)]
pub struct TargetPair {
    pub before_rpc: String,
    pub after_rpc: String,
    
    // NEW: Exact coverage file paths (not just volume)
    pub before_coverage_path: std::path::PathBuf,
    pub after_coverage_path: std::path::PathBuf,
    
    pub session_id: String, // For cleanup (enclave_id or process group)
}