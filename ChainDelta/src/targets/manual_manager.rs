use super::manager::{TargetManager, TargetPair};
use crate::config::TargetNode;
use crate::error::ChainDeltaError;
use crate::targets::executor::SHMEM_SIZE;
use async_trait::async_trait;
use tokio::process::{Command, Child};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use serde_json::{json, Value};

pub struct ManualManager {
    target1: TargetNode,
    target2: TargetNode,
    running_processes: HashMap<String, Child>,
}

impl ManualManager {
    pub fn new(target1: TargetNode, target2: TargetNode) -> Self {
        Self { 
            target1,
            target2,
            running_processes: HashMap::new(),
        }
    }
    
    fn create_shared_coverage_directory(&self) -> Result<PathBuf, ChainDeltaError> {
        let coverage_dir = PathBuf::from("/tmp/chaindelta_manual_coverage");
        std::fs::create_dir_all(&coverage_dir)
            .map_err(|e| ChainDeltaError::ProcessStartFailed("coverage_setup".to_string(), e))?;
        
        log::info!("Created shared coverage directory: {:?}", coverage_dir);
        Ok(coverage_dir)
    }
    
    fn create_coverage_file(&self, path: &PathBuf) -> Result<(), ChainDeltaError> {
        // Remove existing file to ensure clean state
        if path.exists() {
            std::fs::remove_file(path)
                .map_err(|e| ChainDeltaError::ProcessStartFailed("coverage_cleanup".to_string(), e))?;
            log::info!("Cleaned up existing coverage file: {:?}", path);
        }
        
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(true)
            .open(path)
            .map_err(|e| ChainDeltaError::ProcessStartFailed("coverage_file".to_string(), e))?;
        
        file.set_len(SHMEM_SIZE as u64)
            .map_err(|e| ChainDeltaError::ProcessStartFailed("coverage_resize".to_string(), e))?;
        
        log::info!("Pre-created clean coverage file: {:?} ({} bytes)", path, SHMEM_SIZE);
        Ok(())
    }
}

#[async_trait]
impl TargetManager for ManualManager {
    async fn start_targets(&mut self) -> Result<TargetPair, ChainDeltaError> {
        log::info!("Starting manual targets...");
        
        // Create shared coverage directory FIRST
        let coverage_dir = self.create_shared_coverage_directory()?;
        let before_coverage_path = coverage_dir.join("before.mmap");
        let after_coverage_path = coverage_dir.join("after.mmap");
        
        // Pre-create coverage files with correct size
        self.create_coverage_file(&before_coverage_path)?;
        self.create_coverage_file(&after_coverage_path)?;
        
        // Start targets with SAME paths that LibAFL will use
        let process1 = self.start_target_process_with_coverage(&self.target1, "target1", &before_coverage_path).await?;
        self.running_processes.insert("target1".to_string(), process1);
        
        // Wait for first target to be ready and get enode
        self.wait_for_target_ready(&self.target1.rpc_addr, "target1").await?;
        let enode_url = self.get_enode_url(&self.target1.rpc_addr).await?;
        log::info!("Got enode URL for target1: {}", enode_url);
        
        // Start second target with bootnode connection
        let mut target2_args = self.target2.exec_args.clone();
        target2_args.push("--bootnodes".to_string());
        target2_args.push(enode_url);
        
        let mut target2_with_bootnodes = self.target2.clone();
        target2_with_bootnodes.exec_args = target2_args;
        
        let process2 = self.start_target_process_with_coverage(&target2_with_bootnodes, "target2", &after_coverage_path).await?;
        self.running_processes.insert("target2".to_string(), process2);
        
        // Wait for second target to be ready
        self.wait_for_target_ready(&self.target2.rpc_addr, "target2").await?;
        
        log::info!("✅ Manual targets started successfully");
        
        Ok(TargetPair {
            before_rpc: self.target1.rpc_addr.clone(),
            after_rpc: self.target2.rpc_addr.clone(),
            before_coverage_path,
            after_coverage_path,
            session_id: format!("manual-{}", std::process::id()),
        })
    }
    
    async fn cleanup(&self) -> Result<(), ChainDeltaError> {
        log::info!("Cleaning up manual targets...");
        
        // Kill target processes (TODO: implement proper process tracking)
        
        // Clean up coverage files to prevent contamination between runs
        let coverage_dir = PathBuf::from("/tmp/chaindelta_manual_coverage");
        if coverage_dir.exists() {
            match std::fs::remove_dir_all(&coverage_dir) {
                Ok(_) => log::info!("✅ Cleaned up coverage directory: {:?}", coverage_dir),
                Err(e) => log::warn!("⚠️ Failed to clean up coverage directory {:?}: {}", coverage_dir, e),
            }
        }
        
        log::info!("Manual target cleanup completed");
        Ok(())
    }
}

impl ManualManager {
    async fn start_target_process_with_coverage(
        &self, 
        target: &TargetNode, 
        target_id: &str,
        coverage_path: &PathBuf
    ) -> Result<Child, ChainDeltaError> {
        log::info!("Starting {} process: {}", target_id, target.exec_path.display());
        
        let mut cmd = Command::new(&target.exec_path);
        cmd.args(&target.exec_args);
        
        // Use the EXACT same path that LibAFL will map
        cmd.env("COVERAGE_MMAP_FILE", coverage_path.to_string_lossy().as_ref());
        cmd.env("COVERAGE_SHM_SIZE", SHMEM_SIZE.to_string());
        
        // Configure logging based on build type
        #[cfg(debug_assertions)]
        {
            let log_path = format!("/tmp/chaindelta_{}.log", target_id);
            log::info!("Logging {} output to {}", target_id, log_path);
            let log_file = std::fs::File::create(&log_path)
                .map_err(|e| ChainDeltaError::ProcessStartFailed(target_id.to_string(), e))?;
            cmd.stdout(log_file);
        }
        
        #[cfg(not(debug_assertions))]
        {
            cmd.stdout(std::process::Stdio::null());
            cmd.stderr(std::process::Stdio::null());
        }
        
        cmd.spawn().map_err(|e| ChainDeltaError::ProcessStartFailed(target_id.to_string(), e))
    }
    
    async fn wait_for_target_ready(&self, rpc_addr: &str, target_id: &str) -> Result<(), ChainDeltaError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .build()?;
        
        let rpc_url = format!("http://{}", rpc_addr);
        let payload = r#"{"jsonrpc":"2.0","method":"net_version","params":[],"id":1}"#;
        let max_attempts = 30;
        
        log::info!("Waiting for {} to be ready at {}...", target_id, rpc_url);
        
        for attempt in 1..=max_attempts {
            match client
                .post(&rpc_url)
                .header("Content-Type", "application/json")
                .body(payload)
                .send()
                .await
            {
                Ok(response) => {
                    if response.status().is_success() {
                        match response.json::<serde_json::Value>().await {
                            Ok(json_body) => {
                                if json_body.get("result").is_some() {
                                    log::info!("{} is ready!", target_id);
                                    return Ok(());
                                }
                            }
                            Err(e) => {
                                log::warn!("Failed to parse JSON response from {} (attempt {}/{}): {}", target_id, attempt, max_attempts, e);
                            }
                        }
                    } else {
                        log::warn!("{} returned HTTP status {} (attempt {}/{})", target_id, response.status(), attempt, max_attempts);
                    }
                }
                Err(e) => {
                    log::warn!("Failed to connect to {} (attempt {}/{}): {}", target_id, attempt, max_attempts, e);
                }
            }
            
            if attempt < max_attempts {
                log::info!("Waiting 5 seconds before next check...");
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
        
        Err(ChainDeltaError::Validation(format!("{} failed readiness check after {} attempts", target_id, max_attempts)))
    }
    
    async fn get_enode_url(&self, rpc_addr: &str) -> Result<String, ChainDeltaError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;
        
        let rpc_url = format!("http://{}", rpc_addr);
        let payload = json!({
            "jsonrpc": "2.0",
            "method": "admin_nodeInfo",
            "params": [],
            "id": "chaindelta-fuzzer"
        });
        
        let max_attempts = 10;
        for attempt in 1..=max_attempts {
            log::info!("Attempting to retrieve enode URL (attempt {}/{})...", attempt, max_attempts);
            
            let response = match client
                .post(&rpc_url)
                .header("Content-Type", "application/json")
                .body(payload.to_string())
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(e) => {
                    log::warn!("Request failed (attempt {}/{}): {}", attempt, max_attempts, e);
                    continue;
                }
            };
            
            if !response.status().is_success() {
                log::warn!("admin_nodeInfo request failed with status: {}", response.status());
                continue;
            }
            
            let json_body: Value = match response.json().await {
                Ok(json) => json,
                Err(e) => {
                    log::warn!("Failed to parse JSON (attempt {}/{}): {}", attempt, max_attempts, e);
                    continue;
                }
            };
            
            if let Some(enode) = json_body["result"]["enode"].as_str() {
                // Check if the enode URL has a valid, non-zero port
                if !enode.contains("@127.0.0.1:0") && !enode.contains("@[::]:0") {
                    log::info!("Successfully retrieved valid enode URL: {}", enode);
                    return Ok(enode.to_string());
                }
                log::warn!("Retrieved enode with port 0: {}. Retrying...", enode);
            } else {
                log::warn!("Could not find 'enode' field in admin_nodeInfo response. Retrying...");
            }
            
            if attempt < max_attempts {
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
        
        Err(ChainDeltaError::Validation(
            "Failed to retrieve a valid enode URL with a non-zero port after several attempts".to_string()
        ))
    }
}