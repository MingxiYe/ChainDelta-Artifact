//! Simplified coverage analysis for differential fuzzing
//! 
//! This module provides functionality to:
//! - Load call graph data from go-fuzz-instrumenter
//! - Load coverage mappings for block-to-function translation
//! - Analyze coverage bitmaps for differential detection
//! - Target changed functions using call graph intelligence
//! - Support both path-based and coverage-based targeting strategies

pub mod callgraph;
pub mod mapping;
pub mod analyzer;
pub mod instrumentation;

// Re-export key types for easier access
pub use callgraph::{CallGraphData, ChangedFunction, EntryPoint, CallTrace, CallGraphStats};
pub use mapping::{CoverageMapping, CoverageMappingEntry, CoverageMappingMetadata};
pub use analyzer::{CoverageAnalysis, DifferentialResult, DifferentialConfig};
pub use instrumentation::{DifferentialAnalyzer, CoverageDifferentialAnalyzer};

