use libafl::{
    observers::Observer,
    executors::ExitKind,
    Error,
    inputs::{Input, HasTargetBytes},
};
use libafl_bolts::Named;
use std::borrow::Cow;
use serde::{Serialize, Deserialize};
use serde_json::Value;
use std::marker::PhantomData;
use std::fmt::Debug;
use std::collections::HashSet;

use crate::coverage::{
    instrumentation::DifferentialAnalyzer,
    analyzer::DifferentialConfig,
};
use crate::oracle::ResponseOracle;

/// Simplified observer that delegates differential analysis to DifferentialAnalyzer
#[derive(Debug, Serialize, Deserialize)]
pub struct CoverageDifferentialObserver<I> {
    /// Observer name for LibAFL
    name: String,
    
    /// JSON-RPC responses from both targets
    pub response1: Option<Result<Value, String>>,
    pub response2: Option<Result<Value, String>>,
    
    /// Coverage bitmaps from both targets (populated by executor)
    #[serde(skip)]
    pub coverage1: Vec<u8>,
    #[serde(skip)]
    pub coverage2: Vec<u8>,
    
    /// Cached result of differential analysis (computed in post_exec)
    #[serde(skip)]
    last_result: Option<crate::coverage::analyzer::DifferentialResult>,
    
    /// Pre-computed call trace coverage for current execution
    #[serde(skip)]
    current_call_trace_functions: std::collections::HashSet<String>,
    #[serde(skip)]
    current_call_trace_blocks: std::collections::HashSet<u32>,
    
    /// Differential analyzer for all coverage analysis
    #[serde(skip)]
    analyzer: Option<DifferentialAnalyzer>,
    
    /// Configuration for differential analysis
    #[serde(skip)]
    config: Option<DifferentialConfig>,
    
    /// Oracle for smart response comparison
    #[serde(skip)]
    response_oracle: Option<ResponseOracle>,
    
    /// Phantom data for input type
    phantom: PhantomData<I>,
}

impl<I> CoverageDifferentialObserver<I> 
where
    I: HasTargetBytes,
{
    pub fn new(name: String, analyzer: Option<DifferentialAnalyzer>) -> Self {
        let config = DifferentialConfig::default();
        let response_oracle = Some(ResponseOracle::new(config.oracle()));
        
        Self {
            name,
            response1: None,
            response2: None,
            coverage1: Vec::new(),
            coverage2: Vec::new(),
            last_result: None,
            current_call_trace_functions: std::collections::HashSet::new(),
            current_call_trace_blocks: std::collections::HashSet::new(),
            analyzer,
            config: Some(config),
            response_oracle,
            phantom: PhantomData,
        }
    }
    
    /// Set differential analyzer
    pub fn set_analyzer(&mut self, analyzer: DifferentialAnalyzer) {
        log::debug!("Observer using DifferentialAnalyzer with {} changed functions", 
                   analyzer.get_target_functions().len());
        self.analyzer = Some(analyzer);
    }
    
    /// Set differential configuration
    pub fn set_config(&mut self, config: DifferentialConfig) {
        self.config = Some(config);
    }
    
    /// Update coverage bitmaps (called by executor after execution)
    pub fn update_coverage_bitmaps(&mut self, coverage1: Vec<u8>, coverage2: Vec<u8>) {
        self.coverage1 = coverage1;
        self.coverage2 = coverage2;
    }
    
    /// Update JSON-RPC responses (called by executor after execution)
    pub fn update_responses(&mut self, response1: Result<Value, String>, response2: Result<Value, String>) {
        self.response1 = Some(response1);
        self.response2 = Some(response2);
    }
    
    /// Update execution results with both coverage and response data (convenience method)
    pub fn update_execution_results(
        &mut self, 
        coverage_before: Vec<u8>,
        coverage_after: Vec<u8>,
        response_before: Result<Value, String>,
        response_after: Result<Value, String>
    ) {
        // Update coverage data
        self.update_coverage_bitmaps(coverage_before, coverage_after);
        
        // Update response data
        self.update_responses(response_before, response_after);
        
        log::debug!("Updated differential observer with {} and {} coverage bytes", self.coverage1.len(), self.coverage2.len());
    }
    
    /// Validate that we have meaningful coverage data
    pub fn validate_coverage_data(&self) -> bool {
        // Check that we have non-zero coverage data
        let has_coverage1 = self.coverage1.iter().any(|&b| b > 0);
        let has_coverage2 = self.coverage2.iter().any(|&b| b > 0);
        
        if !has_coverage1 && !has_coverage2 {
            log::warn!("No coverage data detected - may indicate instrumentation issues");
            return false;
        }
        
        true
    }
    
    /// Compute differential result on demand
    fn compute_differential_result(&mut self) -> Option<crate::coverage::analyzer::DifferentialResult> {
        if let Some(ref analyzer) = self.analyzer {
            Some(analyzer.analyze_coverage(&self.coverage1, &self.coverage2, self.config.as_ref()))
        } else {
            None
        }
    }
    
    /// Compute call trace coverage for current execution
    fn compute_current_call_trace_coverage(&mut self) {
        if let Some(ref analyzer) = self.analyzer {
            // Get call trace functions from analyzer
            let call_trace_functions: HashSet<String> = analyzer.get_call_trace_functions().into_iter().collect();
            
            // Use existing CoverageAnalysis to get covered functions and blocks
            let analysis1 = crate::coverage::analyzer::CoverageAnalysis::from_coverage_bitmap(&self.coverage1, &analyzer.before_mapping);
            let analysis2 = crate::coverage::analyzer::CoverageAnalysis::from_coverage_bitmap(&self.coverage2, &analyzer.after_mapping);
            
            // Use existing helper method to get functions in scope (handles Go naming complexity)
            let mut covered_functions = analysis1.get_covered_functions_in_scope(&call_trace_functions);
            covered_functions.extend(analysis2.get_covered_functions_in_scope(&call_trace_functions));
            
            // Use existing helper method to get blocks in scope
            let mut covered_blocks = analysis1.get_covered_blocks_in_scope(&call_trace_functions, &analyzer.before_mapping);
            covered_blocks.extend(analysis2.get_covered_blocks_in_scope(&call_trace_functions, &analyzer.after_mapping));
            
            // Store the results
            self.current_call_trace_functions = covered_functions;
            self.current_call_trace_blocks = covered_blocks;
            
            log::debug!("Computed call trace coverage: {} functions, {} blocks", 
                       self.current_call_trace_functions.len(), 
                       self.current_call_trace_blocks.len());
        } else {
            self.current_call_trace_functions.clear();
            self.current_call_trace_blocks.clear();
        }
    }
    
    /// Check if responses are different
    pub fn has_response_difference(&self, input: &I) -> bool {
        match (&self.response1, &self.response2, &self.response_oracle) {
            (Some(Ok(r1)), Some(Ok(r2)), Some(oracle)) => {
                oracle.responses_differ(input, r1, r2)
            },
            (Some(Ok(r1)), Some(Ok(r2)), None) => {
                // Fallback to simple comparison if oracle not configured
                r1 != r2
            },
            (Some(Ok(_)), Some(Err(_)), _) => true,
            (Some(Err(_)), Some(Ok(_)), _) => true,
            _ => false,
        }
    }
    
    /// Get pre-computed differential result
    pub fn get_differential_result(&self) -> Option<&crate::coverage::analyzer::DifferentialResult> {
        self.last_result.as_ref()
    }
    
    /// Get the analyzer reference (for feedback access)
    pub fn get_analyzer(&self) -> Option<&DifferentialAnalyzer> {
        self.analyzer.as_ref()
    }
    
    /// Get pre-computed call trace function coverage for current execution
    pub fn get_current_call_trace_functions(&self) -> &HashSet<String> {
        &self.current_call_trace_functions
    }
    
    /// Get pre-computed call trace block coverage for current execution
    pub fn get_current_call_trace_blocks(&self) -> &HashSet<u32> {
        &self.current_call_trace_blocks
    }
    
    /// Check if new call trace functions were covered compared to historical set
    pub fn has_new_call_trace_function_coverage(&self, seen_functions: &HashSet<String>) -> (bool, Vec<String>) {
        let new_functions: Vec<String> = self.current_call_trace_functions
            .difference(seen_functions)
            .cloned()
            .collect();
        
        (!new_functions.is_empty(), new_functions)
    }
    
    /// Check if new call trace blocks were covered compared to historical set
    pub fn has_new_call_trace_block_coverage(&self, seen_blocks: &HashSet<u32>) -> (bool, Vec<u32>) {
        let new_blocks: Vec<u32> = self.current_call_trace_blocks
            .difference(seen_blocks)
            .cloned()
            .collect();
        
        (!new_blocks.is_empty(), new_blocks)
    }
}

impl<I> Named for CoverageDifferentialObserver<I> {
    fn name(&self) -> &Cow<'static, str> {
        &Cow::Borrowed("differential")
    }
}

impl<I, S> Observer<I, S> for CoverageDifferentialObserver<I>
where
    I: Input + Debug + HasTargetBytes,
{
    
    fn pre_exec(&mut self, _state: &mut S, _input: &I) -> Result<(), Error> {
        // Clear previous results
        self.response1 = None;
        self.response2 = None;
        self.last_result = None;
        self.current_call_trace_functions.clear();
        self.current_call_trace_blocks.clear();
        
        Ok(())
    }
    
    fn post_exec(&mut self, _state: &mut S, _input: &I, _exit_kind: &ExitKind) -> Result<(), Error> {
        // Pre-compute differential analysis and store result
        self.last_result = self.compute_differential_result();
        
        // Pre-compute call trace coverage for feedback access
        self.compute_current_call_trace_coverage();
        
        log::debug!("Post-exec complete, pre-computed differential result and call trace coverage");
        Ok(())
    }
}

// Implement PartialEq and Eq for serialization compatibility
impl<I> PartialEq for CoverageDifferentialObserver<I> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl<I> Eq for CoverageDifferentialObserver<I> {}