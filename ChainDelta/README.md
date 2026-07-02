# ChainDelta

ChainDelta is a state-of-the-art differential fuzzer for blockchain clients, built on the powerful [LibAFL](https://github.com/AFLplusplus/LibAFL) framework. It performs automated vulnerability discovery by comparing behavior between two versions of blockchain clients (typically before and after a patch).

## ✅ Requirements

* **Rust Toolchain**: `rustup`, `cargo`
* **Just**: Command runner - install with `cargo install just`
* **Python 3.8+**: For LLM-powered pipeline agent
* **Go 1.19+**: For target instrumentation
* **GitHub Token**: Required for accessing patch URLs during instrumentation

## 🚀 Quick Start

ChainDelta supports three operational modes:

### 1. Manual Mode (Default)
For differential testing with custom instrumented targets:

```bash
# Step 1: Build the fuzzer
just build_fuzzer

# Step 2: Instrument targets (requires GitHub token and patch URL)
export GITHUB_TOKEN=your_github_token
TARGET_PATCH_URL=https://github.com/org/repo/pull/123.patch just build_instrumented_targets

# Step 3: Manually build the instrumented binaries
# Navigate to instrumented_target_data/before and instrumented_target_data/after
# Build each using the project's native build system (e.g., go build, make)
# Copy binaries to instrumented_target_binaries/

# Step 4: Update configuration
# Edit results/config.toml with correct binary paths

# Step 5: Run the fuzzer
just run_fuzzer                    # With node initialization
just run_fuzzer no_init=true       # Skip initialization (for --dev mode targets)
```

### 2. Kurtosis Mode
For integration with existing Kurtosis test networks:

```bash
# Step 1: Ensure Kurtosis enclave is running
# Step 2: Update config_kurtosis.toml with your enclave name

# Step 3: Run fuzzer with Kurtosis configuration
just run_fuzzer no_init=true       # Always skip init for Kurtosis mode
```

### 3. Demo Mode
For testing with pre-instrumented examples:

```bash
# Run the demo (includes automatic setup)
just run_fuzzer_demo
```

## 🔧 Configuration

### Standard Configuration (`config.toml`)
```toml
[fuzzer]
corpus_dir = "/path/to/corpus"
output_dir = "/path/to/results"
timeout_ms = 5000
log_dir = "/path/to/logs"

[target1]
exec_path = "/path/to/binary_before"
rpc_addr = "127.0.0.1:48545"
exec_args = ["--datadir", "...", "--http.port", "48545", ...]

[target2]
exec_path = "/path/to/binary_after"  
rpc_addr = "127.0.0.1:48546"
exec_args = ["--datadir", "...", "--http.port", "48546", ...]
```

### Kurtosis Configuration (`config_kurtosis.toml`)
```toml
mode = "kurtosis"
kurtosis_config_path = "./results/chaindelta.yaml"
enclave_name = "your-enclave-name"
auto_cleanup = false  # Preserve enclave between runs

[fuzzer]
corpus_dir = "corpus"
output_dir = "results"
```

## 🤖 Python Agent System

The LLM-powered pipeline agent provides intelligent test case generation:

```bash
# Setup environment
cd agents
pip install -r requirements.txt

# Run pipeline agent
python main.py \
    --before-rpc http://localhost:48545 \
    --after-rpc http://localhost:48546
```

## 📁 Project Structure

```
ChainDelta/
├── src/                           # Rust fuzzing engine
├── agents/                        # Python LLM-powered agent
├── corpus/                        # Fuzzing corpus
│   └── hot_reload/               # Runtime seed injection
├── instrumented_target_data/     # Instrumentation output
├── instrumented_target_binaries/ # Built instrumented targets
└── results/                      # Fuzzing results and logs
```

## 🧹 Cleanup

```bash
just clean_all                    # Clean everything
just clean_fuzzer_build          # Clean Rust build only
just clean_instrumentation_data  # Clean instrumentation output
just clean_fuzzer_run_data       # Clean fuzzing results
```

## 📊 Monitoring

* **Differential findings**: Check `results/logs/differential_*.log`
* **Target crashes**: Review `results/logs/target_*.log`
* **Coverage reports**: Located in `results/coverage/`
* **Hot reload seeds**: Place in `corpus/hot_reload/` (checked every 30s)

## ⚠️ Troubleshooting

* **"Nonce too low" errors**: Reset nonce cache in BlockchainInterface
* **Target crashes**: Check logs, targets auto-restart via executor
* **Hot reload not working**: Ensure valid JSON in `corpus/hot_reload/`
* **Coverage issues**: Verify targets built with go-fuzz-instrumenter

For detailed documentation, see [CLAUDE.md](./CLAUDE.md)
