use std::path::Path;
use anyhow::Result;

use crate::coverage::{
    mapping::CoverageMapping,
    callgraph::CallGraphData,
    analyzer::{CoverageAnalysis, DifferentialResult, DifferentialConfig},
};

/// Complete differential analyzer with call graph integration
#[derive(Debug, Clone)]
pub struct DifferentialAnalyzer {
    pub call_graph: CallGraphData,
    pub before_mapping: CoverageMapping,
    pub after_mapping: CoverageMapping,
}

impl DifferentialAnalyzer {
    /// Load differential analyzer from directories and call graph
    pub fn load(
        before_mapping: &Path,
        after_mapping: &Path,
        callgraph: &Path,
    ) -> Result<Self> {
        Ok(Self {
            call_graph: CallGraphData::load_from_file(callgraph)?,
            before_mapping: CoverageMapping::from_file(before_mapping)?,
            after_mapping: CoverageMapping::from_file(after_mapping)?,
        })
    }
    
    /// Get primary target functions (changed functions from patch)
    pub fn get_target_functions(&self) -> Vec<String> {
        self.call_graph.get_changed_function_names()
    }
    
    /// Get all call trace functions for feedback access
    pub fn get_call_trace_functions(&self) -> Vec<String> {
        let target_functions = self.get_target_functions();
        self.call_graph.get_call_trace_functions_for_targets(&target_functions)
            .into_iter()
            .collect()
    }
    
    /// Get coverage mapping for feedback access
    pub fn get_coverage_mapping(&self) -> &CoverageMapping {
        &self.after_mapping
    }


    /// Enhanced differential analysis - global scope (all functions + blocks)
    pub fn find_differential_coverage(
        &self,
        analysis1: &CoverageAnalysis, 
        analysis2: &CoverageAnalysis,
        config: Option<&DifferentialConfig>,
    ) -> DifferentialResult {
        // 1. Function-level analysis (global scope)
        let mut different_functions = Vec::new();
        for func in &analysis1.covered_functions {
            if !analysis2.covered_functions.contains(func) {
                different_functions.push(func.clone());
            }
        }
        for func in &analysis2.covered_functions {
            if !analysis1.covered_functions.contains(func) {
                different_functions.push(func.clone());
            }
        }
        
        let function_similarity = {
            let total = analysis1.covered_functions.len() + analysis2.covered_functions.len();
            if total == 0 {
                1.0
            } else {
                let common = analysis1.covered_functions.intersection(&analysis2.covered_functions).count();
                (common * 2) as f64 / total as f64
            }
        };
        
        // 2. Block-level analysis (global scope)
        let mut different_blocks = Vec::new();
        for &block_id in &analysis1.covered_blocks {
            if !analysis2.covered_blocks.contains(&block_id) {
                different_blocks.push(block_id);
            }
        }
        for &block_id in &analysis2.covered_blocks {
            if !analysis1.covered_blocks.contains(&block_id) {
                different_blocks.push(block_id);
            }
        }
        
        // 3. Calculate combined similarity using weights
        let coverage_similarity = if let Some(config) = config {
            let block_similarity = {
                let total = analysis1.covered_blocks.len() + analysis2.covered_blocks.len();
                if total == 0 {
                    1.0
                } else {
                    let common = analysis1.covered_blocks.intersection(&analysis2.covered_blocks).count();
                    (common * 2) as f64 / total as f64
                }
            };
            
            // Weighted combination of function and block similarity
            config.function_weight * function_similarity + config.block_weight * block_similarity
        } else {
            function_similarity // Fallback to function-only similarity
        };
        
        log::debug!(
            "Global differential analysis: {} different functions, {} different blocks (similarity: {:.2})",
            different_functions.len(),
            different_blocks.len(),
            coverage_similarity
        );
        
        DifferentialResult {
            different_functions,
            coverage_similarity,
            different_blocks,
        }
    }

    /// Enhanced differential analysis - call trace scope (functions + blocks within call traces only)
    pub fn find_differential_coverage_scoped(
        &self,
        analysis1: &CoverageAnalysis, 
        analysis2: &CoverageAnalysis,
        config: Option<&DifferentialConfig>,
    ) -> DifferentialResult {
        let target_functions = self.get_target_functions();
        let call_trace_functions = self.call_graph.get_call_trace_functions_for_targets(&target_functions);
        
        // 1. Function-level analysis (scoped to call traces)
        let scoped_covered1 = analysis1.get_covered_functions_in_scope(&call_trace_functions);
        let scoped_covered2 = analysis2.get_covered_functions_in_scope(&call_trace_functions);
        
        let mut different_functions = Vec::new();
        for func in &scoped_covered1 {
            if !scoped_covered2.contains(func) {
                different_functions.push(func.clone());
            }
        }
        for func in &scoped_covered2 {
            if !scoped_covered1.contains(func) {
                different_functions.push(func.clone());
            }
        }
        
        let function_similarity = {
            let total = scoped_covered1.len() + scoped_covered2.len();
            if total == 0 {
                1.0
            } else {
                let common = scoped_covered1.intersection(&scoped_covered2).count();
                (common * 2) as f64 / total as f64
            }
        };
        
        // 2. Block-level analysis (scoped to call trace functions)
        let trace_blocks1 = analysis1.get_covered_blocks_in_scope(&call_trace_functions, &self.after_mapping);
        let trace_blocks2 = analysis2.get_covered_blocks_in_scope(&call_trace_functions, &self.after_mapping);
        
        let mut different_blocks = Vec::new();
        for &block_id in &trace_blocks1 {
            if !trace_blocks2.contains(&block_id) {
                different_blocks.push(block_id);
            }
        }
        for &block_id in &trace_blocks2 {
            if !trace_blocks1.contains(&block_id) {
                different_blocks.push(block_id);
            }
        }
        
        // 3. Calculate combined similarity using weights
        let coverage_similarity = if let Some(config) = config {
            let block_similarity = {
                let total = trace_blocks1.len() + trace_blocks2.len();
                if total == 0 {
                    1.0
                } else {
                    let common = trace_blocks1.intersection(&trace_blocks2).count();
                    (common * 2) as f64 / total as f64
                }
            };
            
            // Weighted combination of function and block similarity
            config.function_weight * function_similarity + config.block_weight * block_similarity
        } else {
            function_similarity // Fallback to function-only similarity
        };
        
        log::debug!(
            "Scoped differential analysis: {} different functions, {} different blocks (similarity: {:.2})",
            different_functions.len(),
            different_blocks.len(),
            coverage_similarity
        );
        
        DifferentialResult {
            different_functions,
            coverage_similarity,
            different_blocks,
        }
    }

    /// Convenience method: Analyze differential coverage from raw bitmaps
    pub fn analyze_coverage(
        &self,
        cov1: &[u8], 
        cov2: &[u8],
        config: Option<&DifferentialConfig>,
    ) -> DifferentialResult {
        let analysis1 = CoverageAnalysis::from_coverage_bitmap(cov1, &self.before_mapping);
        let analysis2 = CoverageAnalysis::from_coverage_bitmap(cov2, &self.after_mapping);
        
        // Use scoped analysis if we have call traces, otherwise global analysis
        if !self.call_graph.call_traces.is_empty() {
            self.find_differential_coverage_scoped(&analysis1, &analysis2, config)
        } else {
            self.find_differential_coverage(&analysis1, &analysis2, config)
        }
    }

    
    /// Create empty analyzer for fallback when data is unavailable
    pub fn empty() -> Self {
        use crate::coverage::mapping::{CoverageMappingMetadata, CoverageMapping};
        use crate::coverage::callgraph::{CallGraphData, CallGraphMetadata};
        
        log::warn!("Creating empty differential analyzer - fuzzing will use basic differential mode");
        
        // Create minimal empty metadata and mappings
        let empty_metadata = CoverageMappingMetadata {
            version: "empty".to_string(),
            strategy: "fallback".to_string(),
            max_block_id: 0,
            total_blocks: 0,
            total_functions: 0,
            generated_at: None,
            generated_by: "chaindelta-fallback".to_string(),
            description: "Empty coverage mapping for fallback".to_string(),
        };
        
        let empty_coverage_mapping = CoverageMapping::new(empty_metadata.clone(), Vec::new());
        
        let empty_call_graph_metadata = CallGraphMetadata {
            generated_at: "unknown".to_string(),
            repository: "unknown".to_string(),
            commit_before: "unknown".to_string(),
            commit_after: "unknown".to_string(),
            analysis_type: "fallback".to_string(),
            tool_version: "0.0.0".to_string(),
        };
        
        let empty_call_graph = CallGraphData {
            metadata: empty_call_graph_metadata,
            changed_functions: Vec::new(),
            entry_points: Vec::new(),
            call_traces: Vec::new(),
        };
        
        Self {
            call_graph: empty_call_graph,
            before_mapping: empty_coverage_mapping.clone(),
            after_mapping: empty_coverage_mapping,
        }
    }
}

/// Legacy struct name for backward compatibility
pub use DifferentialAnalyzer as CoverageDifferentialAnalyzer;