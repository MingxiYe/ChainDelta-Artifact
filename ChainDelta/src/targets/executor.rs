use libafl::{
    events::EventFirer,
    executors::{Executor, ExitKind, HasObservers},
    inputs::{HasTargetBytes, Input},
    observers::{ObserversTuple, HitcountsMapObserver, StdMapObserver},
    state::HasExecutions,
    Error, HasNamedMetadata,
};
use libafl_bolts::{tuples::RefIndexable, AsSlice};
use reqwest;
use serde_json::Value;
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, create_dir_all},
    io::Write,
    marker::PhantomData,
    path::PathBuf,
    time::Duration,
};

use crate::config::FuzzerConfig;
use crate::observers::differential::CoverageDifferentialObserver;
use crate::oracle::ResponseOracle;

// --- Constants ---
pub const SHMEM_SIZE: usize = 65536;

/// New simplified TargetExecutor for unified interface
pub struct TargetExecutor {
    rpc_addr: String,
    target_id: String,
    coverage_file_path: Option<PathBuf>,
}

impl TargetExecutor {
    /// Create a new TargetExecutor with exact coverage file path
    pub fn new_with_coverage_path(rpc_addr: String, target_id: String, coverage_file_path: PathBuf) -> Self {
        Self { 
            rpc_addr, 
            target_id, 
            coverage_file_path: Some(coverage_file_path) 
        }
    }
    
    /// Create a new TargetExecutor without coverage (for compatibility)
    pub fn new(rpc_addr: String, target_id: String, _deprecated_volume_path: Option<String>) -> Self {
        log::warn!("Using deprecated TargetExecutor::new - consider using new_with_coverage_path");
        Self { 
            rpc_addr, 
            target_id, 
            coverage_file_path: None 
        }
    }
    
    pub fn get_rpc_addr(&self) -> &str { &self.rpc_addr }
    pub fn get_coverage_file_path(&self) -> Option<&PathBuf> { self.coverage_file_path.as_ref() }
}

/// A detailed report for a solution found by the fuzzer.
#[derive(Serialize, Deserialize, Debug, Clone)]
struct SolutionReport<I> {
    timestamp: u128,
    input: I,
    response_before: Result<Value, String>,
    response_after: Result<Value, String>,
}

/// New HttpExecutor that works with the unified target management system
pub struct HttpExecutor<I, S, OT>
where
    OT: ObserversTuple<I, S>,
    I: HasTargetBytes,
{
    observers: OT,
    before_target: TargetExecutor,
    after_target: TargetExecutor,
    client: reqwest::blocking::Client,
    phantom: PhantomData<(I, S)>,
    first_run: bool,
    config: FuzzerConfig,
    response_oracle: ResponseOracle,
}

impl<I, S, OT> HttpExecutor<I, S, OT>
where
    I: Input + HasTargetBytes,
    S: HasNamedMetadata,
    OT: ObserversTuple<I, S>,
{
    pub fn new(
        observers: OT,
        before_target: TargetExecutor,
        after_target: TargetExecutor,
        timeout: Duration,
        config: FuzzerConfig,
    ) -> Result<Self, Error> {
        let client = reqwest::blocking::Client::builder()
            .timeout(timeout)
            .build()
            .expect("Failed to build reqwest client");

        let differential_config = config.get_differential_config();

        let response_oracle = ResponseOracle::new(differential_config.oracle());
        
        Ok(Self {
            observers,
            before_target,
            after_target,
            client,
            phantom: std::marker::PhantomData,
            first_run: true,
            config,
            response_oracle,
        })
    }

    fn send_and_parse_rpc(
        client: &reqwest::blocking::Client,
        url: &str,
        input_body: &[u8],
    ) -> Result<serde_json::Value, String> {
        match client
            .post(url)
            .header("Content-Type", "application/json")
            .body(input_body.to_vec())
            .send()
        {
            Ok(response) => {
                if response.status().is_success() {
                    response.json::<serde_json::Value>().map_err(|e| format!("JSON parse error: {}", e))
                } else {
                    Err(format!("HTTP error status: {}", response.status()))
                }
            }
            Err(e) => Err(format!("Request failed: {}", e)),
        }
    }

    /// Read coverage data from before target LibAFL observer
    fn read_coverage_before(&self) -> Result<Vec<u8>, Error> {
        let observer = self.observers
            .match_name::<HitcountsMapObserver<StdMapObserver<u8, false>>>("coverage_before")
            .ok_or_else(|| Error::key_not_found("coverage_before observer not found"))?;
        
        Ok(observer.as_slice().to_vec())
    }

    /// Read coverage data from after target LibAFL observer  
    fn read_coverage_after(&self) -> Result<Vec<u8>, Error> {
        let observer = self.observers
            .match_name::<HitcountsMapObserver<StdMapObserver<u8, false>>>("coverage_after")
            .ok_or_else(|| Error::key_not_found("coverage_after observer not found"))?;
        
        Ok(observer.as_slice().to_vec())
    }

    /// Helper function to save a simple solution report
    fn save_solution_report(&mut self, input: &I, res_before: &Result<Value, String>, res_after: &Result<Value, String>) -> Result<(), Error> 
    where
        I: Input + Clone + Serialize
    {
        log::info!("🎉 Found a differential solution! Saving report...");
        
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        
        let report = SolutionReport {
            timestamp,
            input: input.clone(),
            response_before: res_before.clone(),
            response_after: res_after.clone(),
        };

        let solutions_dir = self.config.get_output_dir().join("solutions");
        create_dir_all(&solutions_dir)?;
        
        let report_json = serde_json::to_string_pretty(&report)
            .map_err(|e| Error::illegal_state(format!("Failed to serialize solution report: {}", e)))?;
        
        let report_path = solutions_dir.join(format!("solution_{}.json", timestamp));
        let mut file = File::create(&report_path)?;
        file.write_all(report_json.as_bytes())?;
        
        log::info!("✅ Saved solution report to {}", report_path.display());
        Ok(())
    }
}

impl<I, S, OT> HasObservers for HttpExecutor<I, S, OT>
where
    I: HasTargetBytes,
    OT: ObserversTuple<I, S>,
{
    type Observers = OT;
    fn observers(&self) -> RefIndexable<&OT, OT> {
        RefIndexable::from(&self.observers)
    }
    fn observers_mut(&mut self) -> RefIndexable<&mut OT, OT> {
        RefIndexable::from(&mut self.observers)
    }
}

impl<EM, I, S, Z, OT> Executor<EM, I, S, Z> for HttpExecutor<I, S, OT>
where
    I: Input + HasTargetBytes,
    EM: EventFirer<I, S>,
    S: HasNamedMetadata + HasExecutions,
    OT: ObserversTuple<I, S>,
{
    fn run_target(
        &mut self,
        _fuzzer: &mut Z,
        state: &mut S,
        _mgr: &mut EM,
        input: &I,
    ) -> Result<ExitKind, Error> {
        // --- Send RPC Calls to Both Targets ---
        let before_rpc_url = format!("{}", self.before_target.get_rpc_addr());
        let after_rpc_url = format!("{}", self.after_target.get_rpc_addr());
        let input_bytes = input.target_bytes();

        let response_before_result = Self::send_and_parse_rpc(&self.client, &before_rpc_url, input_bytes.as_slice());
        let response_after_result = Self::send_and_parse_rpc(&self.client, &after_rpc_url, input_bytes.as_slice());

        log::debug!("[Execution Response]\nBefore:\n{:#?}\n\nAfter:\n{:#?}\n", response_before_result, response_after_result);

        // Read REAL coverage data from LibAFL observers
        let coverage_before = self.read_coverage_before()
            .map_err(|e| {
                log::error!("Failed to read coverage from before target: {}", e);
                e
            })?;
        let coverage_after = self.read_coverage_after()
            .map_err(|e| {
                log::error!("Failed to read coverage from after target: {}", e);
                e
            })?;
        
        // Update differential observer with actual data
        if let Some(diff_observer) = self.observers.match_name_mut::<CoverageDifferentialObserver<I>>("differential") {
            diff_observer.update_execution_results(
                coverage_before,
                coverage_after, 
                response_before_result.clone(),
                response_after_result.clone()
            );
            
            // Validate that we're getting real coverage data
            if !diff_observer.validate_coverage_data() {
                log::warn!("Coverage validation failed - check instrumentation setup");
            }
        } else {
            log::error!("Differential observer not found - this should not happen");
        }

        // --- Determine Execution Result ---
        let exit_kind = match (&response_before_result, &response_after_result) {
            (Ok(json_resp_before), Ok(json_resp_after)) => {
                if self.response_oracle.responses_differ(input, json_resp_before, json_resp_after) {
                    log::info!("[Differential Bug] JSON responses differ between targets (after filtering)");
                    self.save_solution_report(input, &response_before_result, &response_after_result)?;
                    ExitKind::Crash
                } else {
                    log::debug!("[Oracle] Response differences filtered out as benign");
                    ExitKind::Ok
                }
            }
            (Ok(_), Err(e_after)) => {
                log::info!("[Differential Bug] After target failed while Before target succeeded. Error: {}", e_after);
                self.save_solution_report(input, &response_before_result, &response_after_result)?;
                ExitKind::Crash
            }
            (Err(e_before), Ok(_)) => {
                log::info!("[Differential Bug] Before target failed while After target succeeded. Error: {}", e_before);
                self.save_solution_report(input, &response_before_result, &response_after_result)?;
                ExitKind::Crash
            }
            (Err(e_before), Err(e_after)) => {
                log::info!("[Execution Error] Both targets failed. Before: {}, After: {}", e_before, e_after);
                ExitKind::Ok
            }
        };

        if !self.first_run {
            *state.executions_mut() += 1;
        }

        self.first_run = false;
        Ok(exit_kind)
    }
}
