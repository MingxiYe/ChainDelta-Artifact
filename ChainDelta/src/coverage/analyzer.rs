use std::collections::{HashMap, HashSet};
use crate::coverage::mapping::CoverageMapping;
use crate::oracle::config::OracleConfig;

/// Simplified coverage analysis focused on differential detection
#[derive(Debug, Clone)]
pub struct CoverageAnalysis {
    /// Functions that were covered during execution
    pub covered_functions: HashSet<String>,
    /// Blocks that were hit during execution  
    pub covered_blocks: HashSet<u32>,
    /// Hit count for each covered block
    pub block_hit_counts: HashMap<u32, u32>,
}

/// Result of differential analysis between two coverage executions
#[derive(Debug, Clone)]
pub struct DifferentialResult {
    /// Functions that executed differently between targets
    pub different_functions: Vec<String>,
    /// NEW: Blocks covered differently within call traces
    pub different_blocks: Vec<u32>,
    /// Coverage similarity score (0.0 = completely different, 1.0 = identical)
    pub coverage_similarity: f64,
}

/// Simple configuration for function vs block weights
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct DifferentialConfig {
    pub function_weight: f64,  // Weight for function-level similarity (default: 0.7)
    pub block_weight: f64,     // Weight for block-level similarity (default: 0.3)
}

impl Default for DifferentialConfig {
    fn default() -> Self {
        Self {
            function_weight: 0.7,   // Functions more important
            block_weight: 0.3,      // Blocks supplementary
        }
    }
}

impl DifferentialConfig {
    /// Get the oracle configuration (always uses defaults)
    pub fn oracle(&self) -> OracleConfig {
        OracleConfig::default()
    }
}

impl CoverageAnalysis {
    /// Create coverage analysis from coverage bitmap
    pub fn from_coverage_bitmap(bitmap: &[u8], mapping: &CoverageMapping) -> Self {
        let mut covered_blocks = HashSet::new();
        let mut covered_functions = HashSet::new();
        let mut block_hit_counts = HashMap::new();
        
        // Parse coverage bitmap to find covered blocks
        for (block_id, &hit_count) in bitmap.iter().enumerate() {
            if hit_count > 0 {
                let block_id = block_id as u32;
                covered_blocks.insert(block_id);
                block_hit_counts.insert(block_id, hit_count as u32);
                
                // Map block to function if mapping exists
                if let Some(function_name) = mapping.get_function_for_block(block_id) {
                    covered_functions.insert(function_name.clone());
                }
            }
        }
        
        Self {
            covered_functions,
            covered_blocks,
            block_hit_counts,
        }
    }

    /// Get covered functions that exist within the specified scope
    /// Handles Go method naming where call graph has "FeeHistory" but coverage has "(Oracle).FeeHistory"
    pub fn get_covered_functions_in_scope(&self, scope_functions: &HashSet<String>) -> HashSet<String> {
        let mut scoped_functions = HashSet::new();
        
        for scope_func in scope_functions {
            // First try exact match
            if self.covered_functions.contains(scope_func) {
                scoped_functions.insert(scope_func.clone());
                continue;
            }
            
            // Try matching Go method pattern: scope_func matches "(Type).method_name" 
            for covered_func in &self.covered_functions {
                if Self::function_names_match(scope_func, covered_func) {
                    scoped_functions.insert(covered_func.clone());
                }
            }
        }
        
        scoped_functions
    }
    
    /// Get covered blocks that exist within the specified scope of functions
    /// Uses mapping to determine which blocks belong to which functions
    pub fn get_covered_blocks_in_scope(&self, scope_functions: &HashSet<String>, mapping: &CoverageMapping) -> HashSet<u32> {
        let mut scoped_blocks = HashSet::new();
        
        for &block_id in &self.covered_blocks {
            if let Some(function_name) = mapping.get_function_for_block(block_id) {
                // Check if this function is in our scope (handle Go naming)
                let is_in_scope = scope_functions.contains(function_name) ||
                    scope_functions.iter().any(|scoped_func| {
                        Self::function_names_match(scoped_func, function_name)
                    });
                    
                if is_in_scope {
                    scoped_blocks.insert(block_id);
                }
            }
        }
        
        scoped_blocks
    }
    
    /// Check if two function names refer to the same function, handling Go naming conventions
    /// Examples: "FeeHistory" matches "(Oracle).FeeHistory"
    pub fn function_names_match(scope_func: &str, covered_func: &str) -> bool {
        // Exact match
        if scope_func == covered_func {
            return true;
        }
        
        // Check if covered_func is a Go method and scope_func is the bare method name
        if covered_func.starts_with('(') && covered_func.contains(").") {
            if let Some(method_start) = covered_func.find(").") {
                let method_name = &covered_func[method_start + 2..];
                if scope_func == method_name {
                    return true;
                }
            }
        }
        
        // Check reverse: scope_func is Go method format, covered_func is bare name
        if scope_func.starts_with('(') && scope_func.contains(").") {
            if let Some(method_start) = scope_func.find(").") {
                let method_name = &scope_func[method_start + 2..];
                if covered_func == method_name {
                    return true;
                }
            }
        }
        
        false
    }
}


impl std::fmt::Display for CoverageAnalysis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "Coverage Analysis:\n\
             - Functions: {} covered\n\
             - Blocks: {} covered\n\
             Top functions: {}",
            self.covered_functions.len(),
            self.covered_blocks.len(),
            self.covered_functions.iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "))
    }
}

impl std::fmt::Display for DifferentialResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let function_display = if self.different_functions.is_empty() {
            "none".to_string()
        } else {
            self.different_functions.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
        };
        
        let block_display = if self.different_blocks.is_empty() {
            "none".to_string()
        } else {
            self.different_blocks.iter().take(10).map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
        };
        
        write!(f,
            "Differential Analysis Result:\n\
             - Function differences: {} ({})\n\
             - Block differences: {} ({})\n\
             - Overall similarity: {:.2}%",
            self.different_functions.len(),
            function_display,
            self.different_blocks.len(),
            block_display,
            self.coverage_similarity * 100.0)
    }
}