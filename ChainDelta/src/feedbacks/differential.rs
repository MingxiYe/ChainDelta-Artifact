use libafl::{
    feedbacks::{Feedback, StateInitializer},
    observers::ObserversTuple,
    events::EventFirer,
    inputs::{Input, HasTargetBytes},
    executors::ExitKind,
    Error,
    corpus::{Testcase, Corpus},
    HasMetadata,
    state::HasCorpus,
    state::HasExecutions,
};
use libafl_bolts::{Named, AsSlice};
use std::borrow::Cow;
use serde::{Serialize, Deserialize};
use libafl_bolts::SerdeAny;
use std::marker::PhantomData;
use std::fmt::Debug;
use std::time::{Duration, Instant};
use std::path::PathBuf;
use std::cell::RefCell;

use crate::observers::differential::CoverageDifferentialObserver;
use crate::inputs::rpc_input::JsonRpcInput;

/// Metadata stored in testcases for differential analysis
#[derive(Debug, Clone, Serialize, Deserialize, SerdeAny)]
pub struct DifferentialMetadata {
    /// Functions that executed differently
    pub changed_functions: Vec<String>,
    /// Call traces from entry points to differential functions
    pub call_traces: Vec<Vec<String>>,
    /// The original RPC method that triggered the difference (e.g., "eth_feeHistory")
    pub rpc_method: Option<String>,
    /// The mapped Go function name (e.g., "FeeHistory")
    pub go_function: Option<String>,
    /// Whether responses differed
    pub response_diff: bool,
    /// Whether coverage differed
    pub coverage_diff: bool,
    /// Whether we hit target functions (even without differential behavior)
    pub target_coverage: bool,
    /// Whether we hit call trace functions (progress toward targets)
    pub call_trace_coverage: bool,
    /// Functions from call traces that were executed
    pub hit_call_trace_functions: Vec<String>,
    /// Whether the mapped RPC function was executed
    pub rpc_function_coverage: bool,
    /// Progress through call traces (0.0 to 1.0)
    pub call_trace_progress: f64,
}

/// Coverage snapshot state for periodic coverage reporting
#[derive(Debug)]
struct SnapshotState {
    last_snapshot: Instant,
    snapshot_path: PathBuf,
    snapshot_interval: Duration,
    start_time: Instant,
}

impl SnapshotState {
    fn new(output_dir: &str) -> Self {
        let snapshot_path = PathBuf::from(output_dir).join("coverage_snapshot.json");

        Self {
            last_snapshot: Instant::now(),
            snapshot_path,
            snapshot_interval: Duration::from_secs(60), // Write snapshot every 60 seconds
            start_time: Instant::now(),
        }
    }
}

/// Coverage snapshot data structure for JSON serialization
#[derive(Debug, Serialize, Deserialize)]
struct CoverageSnapshotData {
    timestamp: String,
    fuzzer_stats: FuzzerStatsSnapshot,
    overall_coverage: OverallCoverageSnapshot,
    call_trace: CallTraceSnapshot,
    differential: DifferentialSnapshot,
}

#[derive(Debug, Serialize, Deserialize)]
struct FuzzerStatsSnapshot {
    executions: u64,
    corpus_size: usize,
    runtime_seconds: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct OverallCoverageSnapshot {
    vulnerable: TargetCoverageSnapshot,
    patched: TargetCoverageSnapshot,
}

#[derive(Debug, Serialize, Deserialize)]
struct TargetCoverageSnapshot {
    functions: usize,
    blocks: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct CallTraceSnapshot {
    total_functions: usize,
    covered_vulnerable: Vec<FunctionCoverageSnapshot>,
    covered_patched: Vec<FunctionCoverageSnapshot>,
    progress_percent: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct FunctionCoverageSnapshot {
    function: String,
    blocks_covered: Vec<u32>,
    total_blocks: usize,
    coverage_percent: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct DifferentialSnapshot {
    different_functions: Vec<String>,
    different_blocks: Vec<u32>,
    similarity: f64,
}

/// Feedback that determines if an input is interesting based on differential coverage
#[derive(Debug, Serialize, Deserialize)]
pub struct CoverageGuidedDifferentialFeedback<I> {
    /// Name of the differential observer to use
    observer_name: String,
    /// Call trace functions we've already covered (for incremental discovery)
    #[serde(skip)]
    covered_call_trace_functions: std::collections::HashSet<String>,
    /// Historical tracking for call trace blocks
    #[serde(skip)]
    covered_call_trace_blocks: std::collections::HashSet<u32>,
    /// Historical tracking for differential coverage patterns with execution context
    #[serde(skip)]
    covered_differential_contexts: std::collections::HashSet<String>,
    /// Historical tracking for response difference patterns (method + error types)
    #[serde(skip)]
    covered_response_patterns: std::collections::HashSet<String>,
    /// Snapshot state for periodic coverage reporting
    #[serde(skip)]
    snapshot_state: RefCell<Option<SnapshotState>>,
    /// Phantom data for input type
    phantom: PhantomData<I>,
}

impl<I> CoverageGuidedDifferentialFeedback<I> {
    pub fn new(observer_name: String) -> Self {
        Self {
            observer_name,
            covered_call_trace_functions: std::collections::HashSet::new(),
            covered_call_trace_blocks: std::collections::HashSet::new(),
            covered_differential_contexts: std::collections::HashSet::new(),
            covered_response_patterns: std::collections::HashSet::new(),
            snapshot_state: RefCell::new(None),
            phantom: PhantomData,
        }
    }

    /// Initialize coverage snapshot with output directory
    pub fn init_snapshot(&self, output_dir: &str) {
        let mut state = self.snapshot_state.borrow_mut();
        *state = Some(SnapshotState::new(output_dir));
        log::info!("Coverage snapshot initialized for: {}/coverage_snapshot.json", output_dir);
    }

    /// Write coverage snapshot to disk
    fn write_coverage_snapshot<S>(&self, state: &S, observer: &CoverageDifferentialObserver<I>) -> Result<(), Error>
    where
        S: HasCorpus<I> + HasExecutions,
        I: HasTargetBytes,
    {
        let (snapshot_path, runtime_seconds) = {
            if let Ok(mut snap_state) = self.snapshot_state.try_borrow_mut() {
                if let Some(ref mut snap) = snap_state.as_mut() {
                    snap.last_snapshot = Instant::now();
                    (snap.snapshot_path.clone(), snap.start_time.elapsed().as_secs())
                } else {
                    return Ok(()); // Not initialized
                }
            } else {
                return Ok(());
            }
        };

        // Get analyzer for mapping data
        let analyzer = match observer.get_analyzer() {
            Some(a) => a,
            None => return Ok(()), // No analyzer, can't compute detailed stats
        };

        // Get differential result
        let diff_result = observer.get_differential_result();

        // Compute overall coverage stats
        let analysis1 = crate::coverage::analyzer::CoverageAnalysis::from_coverage_bitmap(
            &observer.coverage1,
            &analyzer.before_mapping
        );
        let analysis2 = crate::coverage::analyzer::CoverageAnalysis::from_coverage_bitmap(
            &observer.coverage2,
            &analyzer.after_mapping
        );

        // Get call trace functions from analyzer
        let call_trace_funcs: std::collections::BTreeSet<String> = analyzer.get_call_trace_functions()
            .into_iter()
            .collect();

        // Build call trace coverage details
        let call_trace_funcs_set: std::collections::HashSet<String> = call_trace_funcs.iter().cloned().collect();

        let vuln_scoped = analysis1.get_covered_functions_in_scope(&call_trace_funcs_set);
        let patch_scoped = analysis2.get_covered_functions_in_scope(&call_trace_funcs_set);

        let mut covered_vulnerable = Vec::new();
        for func in &vuln_scoped {
            let blocks = analysis1.get_covered_blocks_in_scope(
                &std::collections::HashSet::from([func.clone()]),
                &analyzer.before_mapping
            );
            let total_blocks = analyzer.before_mapping.get_blocks_for_function(func).len();
            covered_vulnerable.push(FunctionCoverageSnapshot {
                function: func.clone(),
                blocks_covered: blocks.iter().cloned().collect(),
                total_blocks,
                coverage_percent: if total_blocks > 0 {
                    (blocks.len() as f64 / total_blocks as f64) * 100.0
                } else {
                    0.0
                },
            });
        }

        let mut covered_patched = Vec::new();
        for func in &patch_scoped {
            let blocks = analysis2.get_covered_blocks_in_scope(
                &std::collections::HashSet::from([func.clone()]),
                &analyzer.after_mapping
            );
            let total_blocks = analyzer.after_mapping.get_blocks_for_function(func).len();
            covered_patched.push(FunctionCoverageSnapshot {
                function: func.clone(),
                blocks_covered: blocks.iter().cloned().collect(),
                total_blocks,
                coverage_percent: if total_blocks > 0 {
                    (blocks.len() as f64 / total_blocks as f64) * 100.0
                } else {
                    0.0
                },
            });
        }

        // Build differential data
        let (diff_funcs, diff_blocks, similarity) = if let Some(ref dr) = diff_result {
            (
                dr.different_functions.clone(),
                dr.different_blocks.clone(),
                dr.coverage_similarity,
            )
        } else {
            (Vec::new(), Vec::new(), 1.0)
        };

        // Calculate progress
        let progress_percent = if call_trace_funcs.is_empty() {
            0.0
        } else {
            (vuln_scoped.len() as f64 / call_trace_funcs.len() as f64) * 100.0
        };

        // Build snapshot data
        let snapshot = CoverageSnapshotData {
            timestamp: chrono::Utc::now().to_rfc3339(),
            fuzzer_stats: FuzzerStatsSnapshot {
                executions: *state.executions(),
                corpus_size: state.corpus().count(),
                runtime_seconds,
            },
            overall_coverage: OverallCoverageSnapshot {
                vulnerable: TargetCoverageSnapshot {
                    functions: analysis1.covered_functions.len(),
                    blocks: analysis1.covered_blocks.len(),
                },
                patched: TargetCoverageSnapshot {
                    functions: analysis2.covered_functions.len(),
                    blocks: analysis2.covered_blocks.len(),
                },
            },
            call_trace: CallTraceSnapshot {
                total_functions: call_trace_funcs.len(),
                covered_vulnerable,
                covered_patched,
                progress_percent,
            },
            differential: DifferentialSnapshot {
                different_functions: diff_funcs,
                different_blocks: diff_blocks,
                similarity,
            },
        };

        // Write to file
        if let Ok(json) = serde_json::to_string_pretty(&snapshot) {
            if std::fs::write(&snapshot_path, json).is_ok() {
                log::debug!("Coverage snapshot written to {}", snapshot_path.display());
            }
        }

        Ok(())
    }

    /// Generate context-aware hash for differential pattern
    fn generate_context_hash(&self, observer: &CoverageDifferentialObserver<I>) -> Option<String>
    where
        I: HasTargetBytes,
    {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        
        let result = observer.get_differential_result()?;

        // Get analyzer to access current coverage (only needed for coverage data access)
        let _analyzer = observer.get_analyzer()?;
        
        // Use targeted call trace coverage as context (more focused than full coverage intersection)
        let call_trace_functions: std::collections::BTreeSet<String> = observer.get_current_call_trace_functions()
            .iter()
            .cloned()
            .collect();
        
        let call_trace_blocks: std::collections::BTreeSet<u32> = observer.get_current_call_trace_blocks()
            .iter()
            .cloned()
            .collect();
        
        // Calculate coverage size bucket based on call trace coverage
        let total_coverage_size = call_trace_functions.len() + call_trace_blocks.len();
        let size_bucket = match total_coverage_size {
            0..=10 => "small",
            11..=50 => "medium", 
            51..=200 => "large",
            _ => "huge",
        };
        
        // Create hash input combining differential pattern + execution context
        let mut hasher = DefaultHasher::new();
        
        // Hash differential pattern
        let mut diff_functions = result.different_functions.clone();
        diff_functions.sort();
        diff_functions.hash(&mut hasher);
        
        let mut diff_blocks = result.different_blocks.clone();
        diff_blocks.sort();
        diff_blocks.hash(&mut hasher);
        
        // Hash execution context (call trace coverage)
        call_trace_functions.hash(&mut hasher);
        call_trace_blocks.hash(&mut hasher);
        
        // Hash coverage size bucket
        size_bucket.hash(&mut hasher);
        
        Some(format!("{:x}", hasher.finish()))
    }

    /// Generate hash for response difference pattern (method + error codes + messages)
    fn generate_response_pattern_hash(&self, observer: &CoverageDifferentialObserver<I>, input: &I) -> Option<String>
    where
        I: HasTargetBytes,
    {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        use serde_json::Value;

        // Extract RPC method from input
        let input_bytes = input.target_bytes();
        let input_str = match std::str::from_utf8(input_bytes.as_slice()) {
            Ok(s) => s,
            Err(_) => return None,
        };

        let json_val: Value = match serde_json::from_str(input_str) {
            Ok(v) => v,
            Err(_) => return None,
        };

        let method = json_val.get("method")?.as_str()?;

        // Get responses (fields are public)
        let response1 = observer.response1.as_ref()?.as_ref().ok()?;
        let response2 = observer.response2.as_ref()?.as_ref().ok()?;

        // Extract error code + message from response
        let extract_error_info = |resp: &serde_json::Value| -> String {
            if let Some(error) = resp.get("error") {
                let code = error.get("code")
                    .and_then(|c| c.as_i64())
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "none".to_string());

                let msg = error.get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("none");

                format!("error_{}_{}",code, msg)
            } else {
                "success".to_string()
            }
        };

        let info1 = extract_error_info(response1);
        let info2 = extract_error_info(response2);

        // Hash: method + response1_info + response2_info
        let mut hasher = DefaultHasher::new();
        method.hash(&mut hasher);
        info1.hash(&mut hasher);
        info2.hash(&mut hasher);

        Some(format!("{:x}", hasher.finish()))
    }

    /// Check if this differential pattern in this context is new
    fn is_differential_pattern_new(&mut self, observer: &CoverageDifferentialObserver<I>) -> bool
    where
        I: HasTargetBytes,
    {
        if let Some(context_hash) = self.generate_context_hash(observer) {
            if self.covered_differential_contexts.contains(&context_hash) {
                return false; // Already seen this pattern in this context
            }
            
            // New pattern, add to tracking
            self.covered_differential_contexts.insert(context_hash);
            return true;
        }

        // If we can't generate hash, treat as new to be safe
        true
    }
    
    /// Check if this response difference pattern is new
    fn is_response_pattern_new(&mut self, observer: &CoverageDifferentialObserver<I>, input: &I) -> bool
    where
        I: HasTargetBytes,
    {
        if let Some(response_hash) = self.generate_response_pattern_hash(observer, input) {
            log::info!("Response pattern hash: {}, already seen: {}",
                      response_hash,
                      self.covered_response_patterns.contains(&response_hash));

            if self.covered_response_patterns.contains(&response_hash) {
                return false; // Already seen this response pattern
            }

            // New pattern, add to tracking
            self.covered_response_patterns.insert(response_hash.clone());
            log::info!("New response pattern added. Total patterns: {}",
                      self.covered_response_patterns.len());
            return true;
        }

        log::warn!("Failed to generate response pattern hash, treating as new");
        // If we can't generate hash, treat as new to be safe
        true
    }
    
}

impl<I> Named for CoverageGuidedDifferentialFeedback<I> {
    fn name(&self) -> &Cow<'static, str> {
        &Cow::Borrowed("differential_feedback")
    }
}

impl<I, S> StateInitializer<S> for CoverageGuidedDifferentialFeedback<I> {
    fn init_state(&mut self, _state: &mut S) -> Result<(), Error> {
        Ok(())
    }
}

impl<I, S, EM, OT> Feedback<EM, I, OT, S> for CoverageGuidedDifferentialFeedback<I>
where
    I: Input + Debug + HasTargetBytes + From<JsonRpcInput>,
    S: HasCorpus<I> + HasExecutions,
    EM: EventFirer<I, S>,
    OT: ObserversTuple<I, S>,
{
    fn is_interesting(
        &mut self,
        state: &mut S,
        _manager: &mut EM,
        input: &I,
        observers: &OT,
        _exit_kind: &ExitKind,
    ) -> Result<bool, Error> {
        // Check for coverage snapshot periodically (rate-limited)
        let should_write_snapshot = {
            if let Ok(snap_state) = self.snapshot_state.try_borrow_mut() {
                if let Some(ref state) = snap_state.as_ref() {
                    state.last_snapshot.elapsed() > state.snapshot_interval
                } else {
                    false
                }
            } else {
                false
            }
        };

        if should_write_snapshot {
            // Get observer for snapshot (need to clone pattern since we need observer ref)
            let observer = observers
                .match_name::<CoverageDifferentialObserver<I>>(&self.observer_name)
                .ok_or_else(|| Error::key_not_found(format!("Observer {} not found", self.observer_name)))?;
            self.write_coverage_snapshot(state, observer)?;
        }

        // Get the differential observer
        let observer = observers
            .match_name::<CoverageDifferentialObserver<I>>(&self.observer_name)
            .ok_or_else(|| Error::key_not_found(format!("Observer {} not found", self.observer_name)))?;

        // 1. Check if responses differ and if it's a new response pattern
        if observer.has_response_difference(input) {
            if self.is_response_pattern_new(observer, input) {
                log::info!("Found interesting input! New response difference pattern detected");
                return Ok(true);
            } else {
                log::debug!("Skipping duplicate response difference pattern");
                // Don't add to corpus even if coverage is new - response pattern is what matters
                return Ok(false);
            }
        }

        // 2. Check if differential coverage exists and is in a new context
        if let Some(result) = observer.get_differential_result() {
            if !result.different_functions.is_empty() || !result.different_blocks.is_empty() {
                if self.is_differential_pattern_new(observer) {
                    log::info!(
                        "Found interesting input! Coverage differences: {} functions, {} blocks", 
                        result.different_functions.len(),
                        result.different_blocks.len()
                    );
                    return Ok(true);
                } else {
                    log::debug!(
                        "Skipping duplicate differential pattern: {} functions, {} blocks",
                        result.different_functions.len(),
                        result.different_blocks.len()
                    );
                }
            }
        }
        
        // 3. Check for new call trace function coverage (pre-computed)
        let (has_new_functions, new_functions) = observer.has_new_call_trace_function_coverage(&self.covered_call_trace_functions);
        
        // 4. Check for new call trace block coverage (pre-computed)
        let (has_new_blocks, new_blocks) = observer.has_new_call_trace_block_coverage(&self.covered_call_trace_blocks);
        
        // Update historical tracking if we found new coverage
        if has_new_functions {
            log::info!("Found interesting input! New call trace functions: {:?}", 
                      &new_functions[..new_functions.len().min(5)]);
            for function in new_functions {
                self.covered_call_trace_functions.insert(function);
            }
        }
        
        if has_new_blocks {
            log::info!("Found interesting input! New call trace blocks: {} blocks", new_blocks.len());
            for block in new_blocks {
                self.covered_call_trace_blocks.insert(block);
            }
        }
        
        Ok(has_new_functions || has_new_blocks)
    }
    
    fn append_metadata(
        &mut self,
        _state: &mut S,
        _manager: &mut EM,
        observers: &OT,
        testcase: &mut Testcase<I>,
    ) -> Result<(), Error> {
        // Get the differential observer
        let observer = observers
            .match_name::<CoverageDifferentialObserver<I>>(&self.observer_name)
            .ok_or_else(|| Error::key_not_found(format!("Observer {} not found", self.observer_name)))?;
        
        // Get pre-computed results
        let has_response_diff = match testcase.input() {
            Some(input) => observer.has_response_difference(input),
            None => false, // No input means no response difference
        };
        let result = observer.get_differential_result();
        let has_coverage_diff = result.map(|r| !r.different_functions.is_empty() || !r.different_blocks.is_empty()).unwrap_or(false);
        
        // Check for call trace coverage
        let current_call_trace_functions = observer.get_current_call_trace_functions();
        let has_call_trace_coverage = !current_call_trace_functions.is_empty();
        
        // Only add metadata if this input was interesting
        if has_response_diff || has_coverage_diff || has_call_trace_coverage {
            let metadata = DifferentialMetadata {
                changed_functions: result.map(|r| r.different_functions.clone()).unwrap_or_default(),
                call_traces: Vec::new(), // Could be enhanced later
                rpc_method: None, // Could be enhanced later  
                go_function: None, // Could be enhanced later
                response_diff: has_response_diff,
                coverage_diff: has_coverage_diff,
                target_coverage: false, // Could be enhanced to check if target functions were hit
                call_trace_coverage: has_call_trace_coverage,
                hit_call_trace_functions: current_call_trace_functions.iter().cloned().collect(),
                rpc_function_coverage: false, // Could be enhanced later
                call_trace_progress: 0.0, // Removed as per plan
            };
            
            testcase.add_metadata(metadata);
        }
        
        Ok(())
    }
}