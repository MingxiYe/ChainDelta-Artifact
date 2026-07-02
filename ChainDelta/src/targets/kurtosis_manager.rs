use super::manager::{TargetManager, TargetPair};
use super::executor::SHMEM_SIZE;
use crate::error::ChainDeltaError;
use async_trait::async_trait;
use std::path::PathBuf;
use std::fs;
use std::io::Write;
use tokio::process::Command;
use serde_yaml;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone)]
struct ServicePort {
    port_type: String,  // e.g., "rpc", "engine-rpc", "metrics"
    container_port: u16,
    host_port: u16,
    protocol: String,   // e.g., "tcp", "udp"
}

#[derive(Debug, Clone)]
struct KurtosisService {
    uuid: String,
    name: String,
    ports: Vec<ServicePort>,
    status: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ChainDeltaParams {
    coverage_dir: String,
    enclave_name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct KurtosisConfig {
    #[serde(flatten)]
    config: HashMap<String, serde_yaml::Value>,
    chaindelta_params: Option<ChainDeltaParams>,
}

pub struct KurtosisManager {
    enclave_name: String,
    kurtosis_config_path: PathBuf,
    auto_cleanup: bool,
}

impl KurtosisManager {
    pub fn new(enclave_name: String, kurtosis_config_path: PathBuf, auto_cleanup: bool) -> Self {
        Self { enclave_name, kurtosis_config_path, auto_cleanup }
    }
    
    fn create_host_coverage_files(&self) -> Result<PathBuf, ChainDeltaError> {
        // Create coverage directory within the package directory so it can be mounted as relative path
        let coverage_dir = format!("./chaindelta-ethereum-package/coverage_{}", self.enclave_name);
        let coverage_path = PathBuf::from(&coverage_dir);
        
        log::info!("Creating host coverage directory: {}", coverage_path.display());
        
        // Remove existing directory if it exists
        if coverage_path.exists() {
            fs::remove_dir_all(&coverage_path)
                .map_err(ChainDeltaError::Io)?;
        }
        
        // Create directory
        fs::create_dir_all(&coverage_path)
            .map_err(ChainDeltaError::Io)?;
        
        // Create coverage files with correct size
        self.create_coverage_file(&coverage_path.join("before.mmap"))?;
        self.create_coverage_file(&coverage_path.join("after.mmap"))?;
        
        log::info!("✅ Pre-created coverage files in: {}", coverage_path.display());
        
        Ok(coverage_path)
    }
    
    fn create_coverage_file(&self, file_path: &PathBuf) -> Result<(), ChainDeltaError> {
        let mut file = fs::File::create(file_path)
            .map_err(ChainDeltaError::Io)?;
        
        // Write zeros to create a file of exactly SHMEM_SIZE bytes
        let zeros = vec![0u8; SHMEM_SIZE];
        file.write_all(&zeros)
            .map_err(ChainDeltaError::Io)?;
        
        file.flush()
            .map_err(ChainDeltaError::Io)?;
        
        log::debug!("Pre-created clean coverage file: {}", file_path.display());
        
        Ok(())
    }
    
    fn inject_coverage_dir_into_config(&self, coverage_dir: &PathBuf) -> Result<PathBuf, ChainDeltaError> {
        // Read the original config file
        let original_content = fs::read_to_string(&self.kurtosis_config_path)
            .map_err(ChainDeltaError::Io)?;
        
        // Parse as raw YAML to preserve structure
        let mut yaml_value: serde_yaml::Value = serde_yaml::from_str(&original_content)
            .map_err(ChainDeltaError::YamlParse)?;
        
        // Inject chaindelta_params
        if let serde_yaml::Value::Mapping(ref mut map) = yaml_value {
            let chaindelta_params = serde_yaml::Value::Mapping({
                let mut params = serde_yaml::Mapping::new();
                params.insert(
                    serde_yaml::Value::String("coverage_dir".to_string()),
                    serde_yaml::Value::String(coverage_dir.to_string_lossy().to_string())
                );
                params.insert(
                    serde_yaml::Value::String("enclave_name".to_string()),
                    serde_yaml::Value::String(self.enclave_name.clone())
                );
                params
            });
            
            map.insert(
                serde_yaml::Value::String("chaindelta_params".to_string()),
                chaindelta_params
            );
        }
        
        // Create temporary config file
        let temp_config_path = self.kurtosis_config_path
            .with_file_name(format!("{}_temp.yaml", self.enclave_name));
        
        let modified_content = serde_yaml::to_string(&yaml_value)
            .map_err(ChainDeltaError::YamlParse)?;
        
        fs::write(&temp_config_path, modified_content)
            .map_err(ChainDeltaError::Io)?;
        
        log::debug!("Created temporary config file with coverage directory: {}", temp_config_path.display());
        
        Ok(temp_config_path)
    }
}

#[async_trait]
impl TargetManager for KurtosisManager {
    async fn start_targets(&mut self) -> Result<TargetPair, ChainDeltaError> {
        log::info!("Starting Kurtosis testnet: {}", self.enclave_name);
        
        // Step 1: Create host coverage files first
        let coverage_dir = self.create_host_coverage_files()?;
        
        // Check if enclave already exists
        let enclave_exists = self.check_enclave_exists().await?;
        
        if enclave_exists {
            log::info!("Enclave {} already exists, connecting to existing services", self.enclave_name);
        } else {
            // Optional cleanup
            if self.auto_cleanup {
                self.cleanup_existing_enclave().await.ok();
            }
            
            // Step 2: Run Kurtosis package with coverage directory
            log::info!("Creating new enclave: {}", self.enclave_name);
            self.run_kurtosis_package(&coverage_dir).await?;
        }
        
        // Step 3: Extract service endpoints and return known coverage file paths
        let target_pair = self.extract_target_endpoints(&coverage_dir).await?;
        
        log::info!("✅ Testnet started successfully");
        Ok(target_pair)
    }
    
    async fn cleanup(&self) -> Result<(), ChainDeltaError> {
        log::info!("Cleaning up Kurtosis enclave: {}", self.enclave_name);
        
        // Remove Kurtosis enclave (this also cleans up Docker volumes)
        let cleanup_result = Command::new("kurtosis")
            .args(&["enclave", "rm", &self.enclave_name, "--force"])
            .output().await;
        
        match cleanup_result {
            Ok(output) => {
                if output.status.success() {
                    log::info!("✅ Kurtosis enclave cleaned up successfully");
                } else {
                    log::warn!("⚠️ Kurtosis cleanup returned non-zero exit: {}", 
                             String::from_utf8_lossy(&output.stderr));
                }
            }
            Err(e) => log::warn!("⚠️ Failed to execute Kurtosis cleanup: {}", e),
        }
        
        // Clean up host coverage directory
        let coverage_dir = format!("./chaindelta-ethereum-package/coverage_{}", self.enclave_name);
        let coverage_path = PathBuf::from(&coverage_dir);
        
        if coverage_path.exists() {
            match fs::remove_dir_all(&coverage_path) {
                Ok(()) => log::info!("✅ Host coverage directory cleaned up: {}", coverage_path.display()),
                Err(e) => log::warn!("⚠️ Failed to clean coverage directory {}: {}", coverage_path.display(), e),
            }
        }
        
        Ok(())
    }
}

impl KurtosisManager {
    async fn run_kurtosis_package(&self, coverage_dir: &PathBuf) -> Result<(), ChainDeltaError> {
        // Create temporary config file with coverage directory injected
        let temp_config_path = self.inject_coverage_dir_into_config(coverage_dir)?;
        
        let output = Command::new("kurtosis")
            .args(&[
                "run", "./chaindelta-ethereum-package",
                "--enclave", &self.enclave_name,
                "--args-file", &temp_config_path.to_string_lossy()
            ])
            .output().await
            .map_err(ChainDeltaError::KurtosisCommand)?;
        
        // Clean up temporary config file
        fs::remove_file(&temp_config_path).ok(); // Ignore errors
        
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            log::warn!("Kurtosis command failed, but checking if ChainDelta services are available:");
            log::warn!("STDOUT: {}", stdout);
            log::warn!("STDERR: {}", stderr);
            
            // Don't return error immediately - try to extract endpoints first
            // The execution layer services might be running even if consensus layer failed
        }
        
        Ok(())
    }
    
    async fn extract_target_endpoints(&self, _coverage_dir: &PathBuf) -> Result<TargetPair, ChainDeltaError> {
        let output = Command::new("kurtosis")
            .args(&["enclave", "inspect", &self.enclave_name])
            .output().await
            .map_err(ChainDeltaError::KurtosisCommand)?;

        let services_text = String::from_utf8_lossy(&output.stdout);

        // Parse text output to find ChainDelta service RPC endpoints
        // Look for el-*-geth-* services and extract their RPC ports
        let before_rpc = self.extract_chaindelta_service_rpc_from_text(&services_text, "before")?;
        let after_rpc = self.extract_chaindelta_service_rpc_from_text(&services_text, "after")?;

        // Find the Docker volumes containing coverage files
        // Kurtosis creates separate volumes for each container, so we need to find both
        let before_coverage_volume = self.find_coverage_volume_for_target("before")?;
        let after_coverage_volume = self.find_coverage_volume_for_target("after")?;

        let before_coverage_path = before_coverage_volume.join("before.mmap");
        let after_coverage_path = after_coverage_volume.join("after.mmap");

        log::info!("Coverage files: before={}, after={}",
                   before_coverage_path.display(), after_coverage_path.display());

        Ok(TargetPair {
            before_rpc,
            after_rpc,
            before_coverage_path,
            after_coverage_path,
            session_id: self.enclave_name.clone(),
        })
    }
    
    fn extract_chaindelta_service_rpc_from_text(&self, services_text: &str, target_type: &str) -> Result<String, ChainDeltaError> {
        // First, parse all services with their complete port information
        let all_services = self.parse_all_services_from_text(services_text)?;
        
        // Filter for execution layer geth services
        let mut el_services: Vec<_> = all_services.iter()
            .filter(|service| service.name.starts_with("el-") && service.name.contains("geth"))
            .collect();
        
        el_services.sort_by(|a, b| a.name.cmp(&b.name)); // Sort by service name
        
        let service = match target_type {
            "before" => el_services.get(0).ok_or_else(|| ChainDeltaError::ServiceNotFound("before target service".to_string()))?,
            "after" => el_services.get(1).ok_or_else(|| ChainDeltaError::ServiceNotFound("after target service".to_string()))?,
            _ => return Err(ChainDeltaError::Validation(format!("Invalid target type: {}", target_type))),
        };
        
        // Find the RPC port
        let rpc_port = service.ports.iter()
            .find(|port| port.port_type == "rpc")
            .ok_or_else(|| ChainDeltaError::ServiceNotFound(format!("{} rpc port", service.name)))?
            .host_port;
        
        log::info!("Found ChainDelta {} target: {} -> http://127.0.0.1:{}", target_type, service.name, rpc_port);
        Ok(format!("http://127.0.0.1:{}", rpc_port))
    }
    
    fn parse_all_services_from_text(&self, services_text: &str) -> Result<Vec<KurtosisService>, ChainDeltaError> {
        let mut services = Vec::new();
        let lines: Vec<&str> = services_text.lines().collect();
        
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i].trim();
            
            // Look for service header lines (UUID + Name + potentially ports + status)
            if let Some((uuid, name, status)) = self.parse_service_header_line(line) {
                log::debug!("Found service: {} ({})", name, uuid);
                
                // Collect all ports for this service (can span multiple lines)
                let mut ports = Vec::new();
                let mut j = i;
                
                // Check current line for ports
                if let Some(current_ports) = self.extract_ports_from_line(line) {
                    ports.extend(current_ports);
                }
                
                // Check subsequent lines for additional ports (indented lines)
                j += 1;
                while j < lines.len() {
                    let next_line = lines[j];
                    if next_line.starts_with(' ') || next_line.starts_with('\t') {
                        // This is a continuation line with more ports
                        if let Some(more_ports) = self.extract_ports_from_line(next_line) {
                            ports.extend(more_ports);
                        }
                        j += 1;
                    } else {
                        break;
                    }
                }
                
                services.push(KurtosisService {
                    uuid,
                    name,
                    ports,
                    status,
                });
                
                i = j; // Skip to next service
            } else {
                i += 1;
            }
        }
        
        log::debug!("Parsed {} services total", services.len());
        for service in &services {
            log::debug!("Service {}: {} ports", service.name, service.ports.len());
            for port in &service.ports {
                log::debug!("  {}: {}:{} -> 127.0.0.1:{} ({})", 
                    port.port_type, port.container_port, port.protocol, port.host_port, port.protocol);
            }
        }
        
        Ok(services)
    }
    
    fn parse_service_header_line(&self, line: &str) -> Option<(String, String, String)> {
        // Parse line format: "UUID           Name                                             Ports                                         Status"
        // Example: "d2591f2c84c1   el-1-geth-nimbus                                 engine-rpc: 8551/tcp -> 127.0.0.1:33245       RUNNING"
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[0].len() == 12 {  // UUID is 12 chars
            let uuid = parts[0].to_string();
            let name = parts[1].to_string();
            let status = parts.last().unwrap_or(&"UNKNOWN").to_string();
            Some((uuid, name, status))
        } else {
            None
        }
    }
    
    fn extract_ports_from_line(&self, line: &str) -> Option<Vec<ServicePort>> {
        let mut ports = Vec::new();
        
        // Look for port patterns like "rpc: 8545/tcp -> 127.0.0.1:33243"
        // Order matters! Put longer patterns first to avoid false matches
        let port_patterns = [
            "engine-rpc:", "tcp-discovery:", "udp-discovery:", "metrics:", "rpc:", "ws:", "http:"
        ];
        
        for pattern in &port_patterns {
            if let Some(port_start) = line.find(pattern) {
                // Make sure this is a complete word boundary match
                // Check that the character before the pattern (if any) is whitespace
                let is_word_boundary = if port_start == 0 {
                    true
                } else {
                    let char_before = line.chars().nth(port_start - 1).unwrap_or(' ');
                    char_before.is_whitespace()
                };
                
                if !is_word_boundary {
                    continue; // Skip partial matches like "rpc" inside "engine-rpc"
                }
                
                let port_type = pattern.trim_end_matches(':').to_string();
                let after_pattern = &line[port_start + pattern.len()..];
                
                // Extract container port and protocol: "8545/tcp"
                if let Some(container_part_end) = after_pattern.find(" -> ") {
                    let container_part = after_pattern[..container_part_end].trim();
                    if let Some(slash_pos) = container_part.find('/') {
                        if let Ok(container_port) = container_part[..slash_pos].parse::<u16>() {
                            let protocol = container_part[slash_pos + 1..].to_string();
                            
                            // Extract host port: "127.0.0.1:33243"
                            let host_part = &after_pattern[container_part_end + 4..]; // Skip " -> "
                            if let Some(colon_pos) = host_part.find(':') {
                                let host_port_str = &host_part[colon_pos + 1..];
                                // Handle case where there might be trailing text
                                let host_port_clean = host_port_str.split_whitespace().next().unwrap_or(host_port_str);
                                if let Ok(host_port) = host_port_clean.parse::<u16>() {
                                    ports.push(ServicePort {
                                        port_type,
                                        container_port,
                                        host_port,
                                        protocol,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        
        if ports.is_empty() { None } else { Some(ports) }
    }
    
    
    
    async fn check_enclave_exists(&self) -> Result<bool, ChainDeltaError> {
        let output = Command::new("kurtosis")
            .args(&["enclave", "ls"])
            .output().await
            .map_err(ChainDeltaError::KurtosisCommand)?;
        
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(stdout.contains(&self.enclave_name))
    }
    
    async fn cleanup_existing_enclave(&self) -> Result<(), ChainDeltaError> {
        Command::new("kurtosis")
            .args(&["enclave", "rm", &self.enclave_name, "--force"])
            .output().await.ok();
        Ok(())
    }

    /// Find the Docker volume containing coverage files for a specific target.
    /// This requires the fuzzer to run with sudo to access /var/lib/docker/volumes/
    ///
    /// Kurtosis creates separate volumes for each container mounting the Files artifact,
    /// so we need to find the volume mounted by the container for the specified target.
    ///
    /// Args:
    ///     target_type: "before" or "after" - which target's coverage to find
    ///
    /// Returns:
    ///     The path to the Docker volume's _data directory
    fn find_coverage_volume_for_target(&self, target_type: &str) -> Result<PathBuf, ChainDeltaError> {
        log::info!("Searching for Docker volume containing {} coverage...", target_type);

        // Get the short service name for this target type (from Kurtosis)
        let short_service_name = self.find_chaindelta_service_name(target_type)?;

        // Get the full container name (with UUID suffix) from docker ps
        let full_container_name = self.find_full_container_name(&short_service_name)?;

        // Get mount information for this container
        let mount_output = std::process::Command::new("docker")
            .args(&["inspect", "--format", "{{json .Mounts}}", &full_container_name])
            .output()
            .map_err(|e| ChainDeltaError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("Failed to inspect container {}. Are you running with sudo? Error: {}", full_container_name, e)
            )))?;

        let mount_json = String::from_utf8_lossy(&mount_output.stdout);

        // Parse the mount JSON to find the /tmp/coverage mount
        // docker inspect --format "{{json .Mounts}}" returns an array
        #[derive(serde::Deserialize)]
        struct Mount {
            #[serde(rename = "Source")]
            source: String,
            #[serde(rename = "Destination")]
            destination: String,
        }

        let mounts: Vec<Mount> = serde_json::from_str(&mount_json)
            .map_err(|e| ChainDeltaError::Validation(format!("Failed to parse mount JSON: {}", e)))?;

        for mount in mounts {
            if mount.destination == "/tmp/coverage" {
                // The source is something like: /var/lib/docker/volumes/<volume_name>/_data
                let volume_path = PathBuf::from(&mount.source);
                log::info!("✅ Found {} coverage volume: {}", target_type, volume_path.display());
                return Ok(volume_path);
            }
        }

        Err(ChainDeltaError::Validation(format!(
            "Could not find /tmp/coverage mount in container {}",
            full_container_name
        )))
    }

    /// Find the full Docker container name (with UUID suffix) for a given short service name
    fn find_full_container_name(&self, short_service_name: &str) -> Result<String, ChainDeltaError> {
        // Use docker ps to find the full container name that starts with the short name
        let ps_output = std::process::Command::new("docker")
            .args(&["ps", "--format", "{{.Names}}", "--filter", &format!("name={}", short_service_name)])
            .output()
            .map_err(|e| ChainDeltaError::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("Failed to list containers. Are you running with sudo? Error: {}", e)
            )))?;

        let stdout = String::from_utf8_lossy(&ps_output.stdout);

        // Get the first matching container name
        let full_name = stdout.lines()
            .next()
            .ok_or_else(|| ChainDeltaError::ServiceNotFound(format!("No container found matching {}", short_service_name)))?
            .trim()
            .to_string();

        log::debug!("Found full container name: {} -> {}", short_service_name, full_name);
        Ok(full_name)
    }

    /// Find the ChainDelta service name (el-1-geth-*) for a given target type
    fn find_chaindelta_service_name(&self, target_type: &str) -> Result<String, ChainDeltaError> {
        // Get enclave info
        let output = std::process::Command::new("kurtosis")
            .args(&["enclave", "inspect", &self.enclave_name])
            .output()
            .map_err(ChainDeltaError::KurtosisCommand)?;

        let services_text = String::from_utf8_lossy(&output.stdout);

        // Parse services to find el-*-geth-* services
        let all_services = self.parse_all_services_from_text(&services_text)?;

        // Filter for execution layer geth services
        let mut el_services: Vec<_> = all_services.iter()
            .filter(|service| service.name.starts_with("el-") && service.name.contains("geth"))
            .collect();

        el_services.sort_by(|a, b| a.name.cmp(&b.name)); // Sort by service name

        let service = match target_type {
            "before" => el_services.get(0).ok_or_else(|| ChainDeltaError::ServiceNotFound("before target service".to_string()))?,
            "after" => el_services.get(1).ok_or_else(|| ChainDeltaError::ServiceNotFound("after target service".to_string()))?,
            _ => return Err(ChainDeltaError::Validation(format!("Invalid target type: {}", target_type))),
        };

        Ok(service.name.clone())
    }
}