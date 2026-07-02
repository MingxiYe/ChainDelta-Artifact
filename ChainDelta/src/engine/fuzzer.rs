use crate::{
    config::{CliOptions, FuzzerConfig},
    error::Error,
    engine::runner::Runner,
    targets::{TargetManager, KurtosisManager, ManualManager, TargetPair},
};
use clap::Parser;

pub struct Fuzzer {
    config: FuzzerConfig,
}

impl Fuzzer {
    pub fn new() -> Result<Self, Error> {
        // Parse CLI options to get the config file path
        let cli_options = CliOptions::parse();
        // Load the full configuration from the specified file
        let config = FuzzerConfig::load_from_path(&cli_options.config_path)?;
        Ok(Self { config })
    }

    /// The main fuzzing entry point.
    pub async fn fuzz(&self) -> Result<(), Error> {        
        // Initialize targets async
        let target_pair = self.initialize_targets().await?;
        
        // Clone config for the thread
        let config = self.config.clone();
        
        // Run fuzzer in a separate thread to completely isolate from async runtime
        let handle = std::thread::spawn(move || {
            let mut runner = Runner::new(&config);
            runner.run_fuzzer(target_pair)
        });
        
        // Wait for the fuzzer thread to complete
        match handle.join() {
            Ok(fuzzer_result) => fuzzer_result.map_err(Error::LibAFL),
            Err(join_error) => Err(Error::Validation(format!("Fuzzer thread panicked: {:?}", join_error))),
        }
    }

    async fn initialize_targets(&self) -> Result<TargetPair, Error> {
        match &self.config {
            FuzzerConfig::Manual { target1, target2, .. } => {
                let mut manager = ManualManager::new(target1.clone(), target2.clone());
                manager.start_targets().await
                    .map_err(|e| Error::Validation(format!("Failed to start manual targets: {}", e)))
            }
            
            FuzzerConfig::Kurtosis { kurtosis_config_path, enclave_name, auto_cleanup, .. } => {
                let mut manager = KurtosisManager::new(
                    enclave_name.clone(), kurtosis_config_path.clone(), *auto_cleanup);
                manager.start_targets().await
                    .map_err(|e| Error::Validation(format!("Failed to start Kurtosis targets: {}", e)))
            }
        }
    }

}