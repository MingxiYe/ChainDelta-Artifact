use std::collections::HashMap;
use std::path::Path;
use serde::{Deserialize, Serialize};
use anyhow::{Result, Context};

/// Complete call graph data from go-fuzz-instrumenter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallGraphData {
    pub metadata: CallGraphMetadata,
    #[serde(rename = "changedFunctions")]
    pub changed_functions: Vec<ChangedFunction>,
    #[serde(rename = "entryPoints")]
    pub entry_points: Vec<EntryPoint>,
    #[serde(rename = "callTraces")]
    pub call_traces: Vec<CallTrace>,
}

/// Metadata about the call graph analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallGraphMetadata {
    #[serde(rename = "generatedAt")]
    pub generated_at: String,
    pub repository: String,
    #[serde(rename = "commitBefore")]
    pub commit_before: String,
    #[serde(rename = "commitAfter")]
    pub commit_after: String,
    #[serde(rename = "analysisType")]
    pub analysis_type: String,
    #[serde(rename = "toolVersion")]
    pub tool_version: String,
}

/// A function that was changed in the patch
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangedFunction {
    pub name: String,
    pub package: String,
    pub file: String,
    #[serde(rename = "startLine")]
    pub start_line: u32,
    #[serde(rename = "endLine")]
    pub end_line: u32,
    #[serde(rename = "changeType")]
    pub change_type: String, // "modified", "added", "deleted"
    pub signature: String,
    #[serde(rename = "receiverType")]
    pub receiver_type: Option<String>,
    #[serde(rename = "oldFile")]
    pub old_file: Option<String>,
}

/// An entry point function detected by go-fuzz-instrumenter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryPoint {
    pub name: String,
    pub package: String,
    pub file: String,
    #[serde(rename = "type")]
    pub entry_type: String,  // "rpc_method", "ethereum_rpc_api", etc.
    pub signature: String,
}

/// A call trace from entry point to target function
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallTrace {
    #[serde(rename = "entryPoint")]
    pub entry_point: String,
    pub target: String,
    pub path: Option<Vec<CallPathEntry>>, // Call path with detailed information
    #[serde(rename = "pathLength")]
    pub path_length: u32,
    #[serde(rename = "isReachable")]
    pub is_reachable: bool,
}

/// A call path entry with caller/callee information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallPathEntry {
    pub caller: String,
    pub callee: String,
    #[serde(rename = "callSite")]
    pub call_site: String,
    #[serde(rename = "callType")]
    pub call_type: String,
}

impl CallGraphData {
    /// Load call graph data from JSON file
    pub fn load_from_file(path: &Path) -> Result<Self> {
        log::info!("Loading call graph data from: {:?}", path);
        
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read call graph file: {:?}", path))?;
        
        let call_graph: CallGraphData = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse call graph JSON from: {:?}", path))?;
        
        log::info!(
            "Loaded call graph: {} changed functions, {} entry points, {} call traces",
            call_graph.changed_functions.len(),
            call_graph.entry_points.len(),
            call_graph.call_traces.len()
        );
        
        Ok(call_graph)
    }
    
    /// Get all changed function names (primary targets for fuzzing)
    pub fn get_changed_function_names(&self) -> Vec<String> {
        self.changed_functions.iter().map(|f| f.name.clone()).collect()
    }
    
    /// Get entry points that can reach a specific target function
    pub fn get_reachable_entry_points(&self, target: &str) -> Vec<&CallTrace> {
        self.call_traces.iter()
            .filter(|trace| trace.target == target && trace.is_reachable)
            .collect()
    }

    /// Get all entry points (for coverage-based fallback)
    pub fn get_all_entry_points(&self) -> &Vec<EntryPoint> {
        &self.entry_points
    }

    /// Check if we have any reachable paths to changed functions
    pub fn has_reachable_paths(&self) -> bool {
        self.changed_functions.iter().any(|func| {
            !self.get_reachable_entry_points(&func.name).is_empty()
        })
    }
    
    /// Get detailed statistics about the call graph
    pub fn get_statistics(&self) -> CallGraphStats {
        let total_entry_points = self.entry_points.len();
        let total_changed_functions = self.changed_functions.len();
        let total_call_traces = self.call_traces.len();
        
        let reachable_traces = self.call_traces.iter().filter(|t| t.is_reachable).count();
        let unreachable_traces = total_call_traces - reachable_traces;
        
        // Count entry points by type
        let mut entry_point_types = HashMap::new();
        for entry_point in &self.entry_points {
            *entry_point_types.entry(entry_point.entry_type.clone()).or_insert(0) += 1;
        }
        
        // Count change types
        let mut change_types = HashMap::new();
        for changed_func in &self.changed_functions {
            *change_types.entry(changed_func.change_type.clone()).or_insert(0) += 1;
        }
        
        // Check coverage of changed functions
        let mut covered_changed_functions = 0;
        for changed_func in &self.changed_functions {
            if !self.get_reachable_entry_points(&changed_func.name).is_empty() {
                covered_changed_functions += 1;
            }
        }
        
        CallGraphStats {
            total_entry_points,
            total_changed_functions,
            total_call_traces,
            reachable_traces,
            unreachable_traces,
            covered_changed_functions,
            entry_point_types,
            change_types,
        }
    }

    /// Get functions from call traces targeting specific changed functions
    pub fn get_call_trace_functions_for_targets(&self, target_functions: &[String]) -> std::collections::HashSet<String> {
        let mut functions = std::collections::HashSet::new();
        
        for target in target_functions {
            for trace in &self.call_traces {
                if trace.target == *target && trace.is_reachable {
                    // Add entry point
                    functions.insert(trace.entry_point.clone());
                    
                    // Add target
                    functions.insert(trace.target.clone());
                    
                    // Add functions in the path
                    if let Some(ref path) = trace.path {
                        for path_entry in path {
                            functions.insert(path_entry.caller.clone());
                            functions.insert(path_entry.callee.clone());
                        }
                    }
                }
            }
        }
        
        log::debug!("Extracted {} functions from call traces to {} targets", functions.len(), target_functions.len());
        functions
    }
}

/// Statistics about the call graph data
#[derive(Debug, Clone)]
pub struct CallGraphStats {
    pub total_entry_points: usize,
    pub total_changed_functions: usize,
    pub total_call_traces: usize,
    pub reachable_traces: usize,
    pub unreachable_traces: usize,
    pub covered_changed_functions: usize, // Changed functions with at least one reachable entry point
    pub entry_point_types: HashMap<String, usize>,
    pub change_types: HashMap<String, usize>,
}

impl std::fmt::Display for CallGraphStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "Call Graph Statistics:\n\
             - Entry points: {}\n\
             - Changed functions: {}\n\
             - Call traces: {} (reachable: {}, unreachable: {})\n\
             - Changed functions with reachable paths: {}/{}\n\
             - Entry point types: {:?}\n\
             - Change types: {:?}",
            self.total_entry_points,
            self.total_changed_functions,
            self.total_call_traces,
            self.reachable_traces,
            self.unreachable_traces,
            self.covered_changed_functions,
            self.total_changed_functions,
            self.entry_point_types,
            self.change_types)
    }
}

impl std::fmt::Display for ChangedFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "{}::{} ({}:{}-{}) [{}]",
            self.package,
            self.name,
            self.file,
            self.start_line,
            self.end_line,
            self.change_type)
    }
}

impl std::fmt::Display for EntryPoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f,
            "{}::{} [{}] in {}",
            self.package,
            self.name,
            self.entry_type,
            self.file)
    }
}

impl std::fmt::Display for CallTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path_str = match &self.path {
            Some(path) if !path.is_empty() => {
                let path_funcs: Vec<String> = path.iter()
                    .map(|entry| format!("{}→{}", entry.caller, entry.callee))
                    .collect();
                format!(" via {}", path_funcs.join(" -> "))
            },
            _ => String::new(),
        };
        
        write!(f,
            "{} -> {} (reachable: {}, length: {}){}",
            self.entry_point,
            self.target,
            self.is_reachable,
            self.path_length,
            path_str)
    }
}