use anyhow::Result;
use chaindelta::Fuzzer;

#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    env_logger::init();

    // Create and run the fuzzer
    log::info!("Starting ChainDelta fuzzer...");
    Fuzzer::new()?.fuzz().await?;
    log::info!("ChainDelta fuzzer finished.");

    Ok(())
}