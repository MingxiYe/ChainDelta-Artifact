use std::collections::HashMap;
use std::path::Path;
use serde::{Deserialize, Serialize};
use anyhow::{Result, Context};

/// Coverage mapping metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageMappingMetadata {
    pub version: String,
    pub strategy: String,
    #[serde(rename = "maxBlockID")]
    pub max_block_id: u32,
    #[serde(rename = "totalBlocks")]
    pub total_blocks: u32,
    #[serde(rename = "totalFunctions")]
    pub total_functions: u32,
    #[serde(rename = "generatedAt")]
    pub generated_at: Option<String>,
    #[serde(rename = "generatedBy")]
    pub generated_by: String,
    pub description: String,
}

/// Single coverage mapping entry (block -> source location)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageMappingEntry {
    #[serde(rename = "blockID")]
    pub block_id: u32,
    #[serde(rename = "filePath")]
    pub file_path: String,
    #[serde(rename = "lineNumber")]
    pub line_number: i32,
    #[serde(rename = "functionName")]
    pub function_name: Option<String>,
    #[serde(rename = "columnNumber")]
    pub column_number: Option<i32>,
}

/// Simple coverage mapping with fast block-to-function lookups
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageMapping {
    pub metadata: CoverageMappingMetadata,
    pub mappings: Vec<CoverageMappingEntry>,
    
    // Fast lookup indices (not serialized)
    #[serde(skip)]
    block_to_function: HashMap<u32, String>,
    #[serde(skip)]
    function_to_blocks: HashMap<String, Vec<u32>>,
}

impl CoverageMapping {
    /// Create a new coverage mapping with empty data
    pub fn new(metadata: CoverageMappingMetadata, mappings: Vec<CoverageMappingEntry>) -> Self {
        let mut mapping = Self {
            metadata,
            mappings,
            block_to_function: HashMap::new(),
            function_to_blocks: HashMap::new(),
        };
        mapping.build_indices();
        mapping
    }
    
    /// Load coverage mapping from JSON file
    pub fn from_file(path: &Path) -> Result<Self> {
        log::info!("Loading coverage mapping from: {:?}", path);
        
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read coverage mapping from {:?}", path))?;
        
        let mut mapping: CoverageMapping = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse coverage mapping from {:?}", path))?;
        
        // Build indices after loading
        mapping.build_indices();
        
        log::info!(
            "Loaded coverage mapping: {} blocks, {} functions",
            mapping.mappings.len(),
            mapping.function_to_blocks.len()
        );
        
        Ok(mapping)
    }
    
    /// Build internal lookup indices for fast access
    pub fn build_indices(&mut self) {
        self.block_to_function.clear();
        self.function_to_blocks.clear();
        
        for entry in &self.mappings {
            if let Some(function_name) = &entry.function_name {
                // Build block -> function mapping
                self.block_to_function.insert(entry.block_id, function_name.clone());
                
                // Build function -> blocks mapping
                self.function_to_blocks
                    .entry(function_name.clone())
                    .or_insert_with(Vec::new)
                    .push(entry.block_id);
            }
        }
        
        // Sort block IDs for each function
        for blocks in self.function_to_blocks.values_mut() {
            blocks.sort_unstable();
            blocks.dedup();
        }
        
        log::debug!(
            "Built mapping indices: {} block->function entries, {} function->blocks entries",
            self.block_to_function.len(),
            self.function_to_blocks.len()
        );
    }
    
    /// Get function name for a specific block ID
    pub fn get_function_for_block(&self, block_id: u32) -> Option<&String> {
        self.block_to_function.get(&block_id)
    }

    /// Get all blocks for a specific function
    pub fn get_blocks_for_function(&self, function_name: &str) -> Vec<u32> {
        self.function_to_blocks
            .get(function_name)
            .cloned()
            .unwrap_or_default()
    }

    /// Get mapping statistics
    pub fn get_stats(&self) -> CoverageMappingStats {
        let total_mappings = self.mappings.len();
        let total_functions = self.function_to_blocks.len();
        let total_blocks = self.block_to_function.len();
        
        // Count mappings with function names
        let mappings_with_functions = self.mappings.iter()
            .filter(|entry| entry.function_name.is_some())
            .count();
        
        // Get mapping coverage (blocks with function names vs total blocks)
        let mapping_coverage = if total_mappings > 0 {
            mappings_with_functions as f64 / total_mappings as f64
        } else {
            0.0
        };
        
        // Calculate average blocks per function
        let avg_blocks_per_function = if total_functions > 0 {
            total_blocks as f64 / total_functions as f64
        } else {
            0.0
        };
        
        CoverageMappingStats {
            total_mappings,
            total_functions,
            total_blocks,
            mappings_with_functions,
            mapping_coverage,
            avg_blocks_per_function,
        }
    }
}

/// Statistics about coverage mapping
#[derive(Debug, Clone)]
pub struct CoverageMappingStats {
    pub total_mappings: usize,
    pub total_functions: usize,
    pub total_blocks: usize,
    pub mappings_with_functions: usize,
    pub mapping_coverage: f64, // Percentage of blocks with function names
    pub avg_blocks_per_function: f64,
}

impl std::fmt::Display for CoverageMappingStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "Coverage Mapping Statistics:\n\
             - Total mappings: {}\n\
             - Functions: {}\n\
             - Blocks with function names: {}\n\
             - Mapping coverage: {:.1}%\n\
             - Avg blocks per function: {:.1}",
            self.total_mappings,
            self.total_functions,
            self.mappings_with_functions,
            self.mapping_coverage * 100.0,
            self.avg_blocks_per_function)
    }
}

impl std::fmt::Display for CoverageMapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "Coverage Mapping ({}):\n\
             - Version: {}\n\
             - Strategy: {}\n\
             - Max Block ID: {}\n\
             - Total Blocks: {}\n\
             - Total Functions: {}\n\
             {}",
            self.metadata.description,
            self.metadata.version,
            self.metadata.strategy,
            self.metadata.max_block_id,
            self.metadata.total_blocks,
            self.metadata.total_functions,
            self.get_stats())
    }
}