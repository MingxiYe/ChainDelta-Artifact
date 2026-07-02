# ChainDelta Artifact

ChainDelta is a coverage-guided differential fuzzer built using the [LibAFL](https://github.com/AFLplusplus/LibAFL) framework, designed specifically for testing blockchain RPC implementations. This repository contains the artifact for evaluating ChainDelta, including benchmark suites, automation scripts, and reproduction tools.

## 📋 Table of Contents

- [Overview](#overview)
- [Quick Start](#quick-start)
- [Repository Structure](#repository-structure)
- [Benchmark Suite](#benchmark-suite)
- [Installation & Setup](#installation--setup)
- [Running Benchmarks](#running-benchmarks)
- [Analyzing Results](#analyzing-results)
- [Reproducing Bugs](#reproducing-bugs)
- [Advanced Usage](#advanced-usage)

## Overview

ChainDelta employs differential testing to identify semantic bugs in blockchain clients by:
- **Coverage-guided fuzzing**: Using instrumented binaries to maximize code coverage
- **Differential analysis**: Comparing responses between patched and unpatched versions
- **Smart filtering**: Reducing false positives through intelligent response comparison
- **Dual modes**: Supporting both manual binary execution and containerized deployment via Kurtosis

### Key Features

- 🎯 **Targeted fuzzing** based on patch analysis and bug patterns
- 🤖 **AI-powered agent** for intelligent test case generation
- 📊 **Comprehensive benchmarks** from 10 real Geth patches
- 🐳 **Container support** via Kurtosis for reproducible testing
- 📈 **Coverage instrumentation** using go-fuzz-instrumenter
- 🔄 **Automated workflows** for benchmark execution and analysis

## Quick Start

### Prerequisites

- **Rust toolchain** (`rustup`, `cargo`)
- **Go toolchain** (for building Geth)
- **Docker** (for Kurtosis mode)
- **Python 3.7+** (for automation scripts)
- **GitHub token** (for patch downloads)

### Basic Setup

```bash
# Clone the repository
git clone https://github.com/your-org/ChainDelta-Artifact.git
cd ChainDelta-Artifact

# Install Just command runner
cargo install just

# Build the fuzzer
cd ChainDelta && cargo build --release && cd ..

# Install Python dependencies (if needed)
pip install -r requirements.txt  # If requirements.txt exists
```

## Repository Structure

```
ChainDelta-Artifact/
├── ChainDelta/                 # Main fuzzer implementation
│   ├── src/                    # Rust source code
│   ├── agents/                 # Python AI agent for intelligent fuzzing
│   ├── chaindelta-ethereum-package/  # Kurtosis deployment package
│   ├── Justfile               # Build automation
│   └── Cargo.toml             # Rust dependencies
├── reproducer/                 # Bug reproduction tool
│   ├── src/                    # Rust source for reproducer
│   └── Cargo.toml             
├── benchmark/                  # 10 real-world test cases
│   ├── geth-29238/            # Each case contains:
│   │   ├── binary_before      #   - Unpatched binary
│   │   ├── binary_after       #   - Patched binary
│   │   ├── config.toml        #   - Fuzzer configuration
│   │   ├── genesis.json       #   - Blockchain genesis
│   │   └── solutions/         #   - Discovered bugs
│   └── ...                    # (geth-29343, geth-29623, etc.)
├── run_chaindelta_benchmark.py         # Manual mode benchmark runner
├── run_chaindelta_kurtosis_benchmark.py  # Kurtosis mode benchmark runner
├── run_unified_benchmark.py            # Combined fuzzer + agent runner
├── run_agent_benchmark.py              # AI agent benchmark runner
├── setup_benchmark_kurtosis.py         # One-time Kurtosis setup
├── analyze_benchmark_results.py        # Result analysis tool
└── benchmark_summary.py                # Generate summary reports
```

## Benchmark Suite

The artifact includes 10 benchmark cases from real Geth patches:

| Case | PR | Bug Type | Description | Solutions Found |
|------|-----|----------|-------------|-----------------|
| geth-29238 | #29238 | Tracer Error | debug_traceBlock slice error handling | ✓ |
| geth-29343 | #29343 | Race Condition | txlookup lock for concurrent access | ✓ |
| geth-29623 | #29623 | Tracer Bug | flatCallTracer Stop() method fix | 442 (FP) |
| geth-29644 | #29644 | DoS Protection | Query limit for FeeHistory against DDoS | 174,072 |
| geth-29703 | #29703 | Null Pointer | Blob handling in gas estimation | 0 |
| geth-29738 | #29738 | Gas Limit | eth_estimateGas cap at block limit | ✓ |
| geth-29811 | #29811 | Race Condition | Tracer concurrency issue fix | 8,272 |
| geth-29824 | #29824 | Error Handling | Pre-homestead transaction errors | 0 |
| geth-30318 | #30318 | RPC Timeout | Client.Unsubscribe timeout addition | 0 |
| geth-30474 | #30474 | Gas Configuration | Gas pool for simulated calls | 8,503 |

**Legend:** ✓ = True positives found | Number = Solution count | (FP) = False positives | 0 = No solutions found

### Fuzzer Effectiveness

ChainDelta demonstrated varying effectiveness across different bug types:

**High Detection Rate:**
- **DoS/Resource bugs**: Excellent detection (e.g., geth-29644 with 174K solutions)
- **Gas-related bugs**: Strong performance on gas limit and configuration issues
- **Tracer bugs**: Good detection of tracer-related errors and race conditions

**Limited Detection:**
- **Null pointer dereferences**: Requires specific transaction types (blobs)
- **Error handling edge cases**: Needs pre-homestead blockchain states
- **RPC subscription issues**: Requires specific subscription scenarios

## Installation & Setup

### For Manual Mode (Direct Binary Execution)

No additional setup required - use pre-built binaries in `benchmark/` directories.

### For Kurtosis Mode (Containerized)

```bash
# Install Docker (if not already installed)
curl -fsSL https://get.docker.com -o get-docker.sh
sh get-docker.sh

# Install Kurtosis
echo "deb [trusted=yes] https://apt.fury.io/kurtosis-tech/ /" | sudo tee /etc/apt/sources.list.d/kurtosis.list
sudo apt update
sudo apt install kurtosis-cli

# One-time setup for all benchmark cases
python3 setup_benchmark_kurtosis.py
```

### For Development (Building from Source)

```bash
# Set up GitHub token for instrumentation
export GITHUB_TOKEN="your_github_token"

# Build and instrument a target
cd ChainDelta
just instrument_target token=$GITHUB_TOKEN patch_url=https://github.com/ethereum/go-ethereum/pull/29238
just build_instrumented_targets  # Follow prompts to build binaries
cd ..
```

## Running Benchmarks

### Option 1: ChainDelta Fuzzer Only (Manual Mode)

```bash
# Run all 10 benchmark cases (60 minutes each)
python3 run_chaindelta_benchmark.py

# Results will be archived with timestamps in:
# results_archive-YYYYMMDD-duration/
```

### Option 2: ChainDelta Fuzzer (Kurtosis Mode)

```bash
# Requires one-time setup first (see above)
python3 run_chaindelta_kurtosis_benchmark.py

# Results archived in:
# results_archive-YYYYMMDD-duration-kurtosis/
```

### Option 3: Unified Mode (Fuzzer + AI Agent)

```bash
# Run both fuzzer and AI agent in parallel
python3 run_unified_benchmark.py

# Combined results in:
# unified_results_archive-YYYYMMDD-duration/
```

### Option 4: AI Agent Only

```bash
# Run the intelligent fuzzing agent
python3 run_agent_benchmark.py

# Agent results in:
# agent_results_archive-YYYYMMDD/
```

### Customizing Run Duration

All benchmark scripts support custom durations via command-line argument:

```bash
# Run for 5 minutes per case (default is 60 minutes)
python3 run_chaindelta_benchmark.py --duration 5

# Run for 2 hours per case
python3 run_unified_benchmark.py --duration 120
```

## Analyzing Results

### Generate Analysis Report

```bash
# Analyze discovered bugs and classify true/false positives
python3 analyze_benchmark_results.py

# Output:
# - unified_results_archive/benchmark_analysis_results.json
# - unified_results_archive/benchmark_analysis_summary.txt
```

### Generate Summary Report

```bash
# Create comprehensive benchmark summary
python3 benchmark_summary.py

# Generates formatted summary with:
# - Bug detection rates
# - False positive analysis
# - Per-case breakdowns
```

### Understanding Solution Files

Each discovered bug is saved as a JSON file:

```json
{
  "timestamp": 1755571451115,
  "input": {
    "json_string": "{\"jsonrpc\":\"2.0\",\"method\":\"eth_getBalance\",\"params\":[\"0x123...\"],\"id\":1}"
  },
  "response_node_1": {
    "Ok": "{\"jsonrpc\":\"2.0\",\"result\":\"0x0\",\"id\":1}"
  },
  "response_node_2": {
    "Ok": "{\"jsonrpc\":\"2.0\",\"result\":\"0x1\",\"id\":1}"
  }
}
```

## Reproducing Bugs

Use the reproducer tool to verify discovered bugs:

```bash
# Build the reproducer
cd reproducer
cargo build --release

# Reproduce a specific bug
./target/release/reproducer \
  --config ../benchmark/geth-29238/config.toml \
  --solution-file ../benchmark/geth-29238/solutions/solution_*.json

# The reproducer will:
# 1. Start both node versions
# 2. Establish peer connections
# 3. Send the exact RPC request
# 4. Compare responses
# 5. Report differential behavior
```

## Advanced Usage

### Running Individual Cases

```bash
# Run fuzzer on a specific case
cd ChainDelta
./target/release/chaindelta --config ../benchmark/geth-29238/config.toml

# Run AI agent on specific case
cd agents
python main.py --benchmark-case geth-29238 --duration 60
```

### Creating Custom Test Cases

1. **Instrument new targets**:
```bash
cd ChainDelta
just instrument_target token=$GITHUB_TOKEN patch_url=https://github.com/ethereum/go-ethereum/pull/YOUR_PR
```

2. **Configure fuzzing parameters**:
```toml
# config.toml
mode = "manual"

[target1]
exec_path = "/path/to/binary_before"
rpc_addr = "127.0.0.1:48545"
exec_args = ["--dev", "--http", "--http.port", "48545"]

[target2]
exec_path = "/path/to/binary_after"
rpc_addr = "127.0.0.1:48546"
exec_args = ["--dev", "--http", "--http.port", "48546"]

[fuzzer]
corpus_dir = "corpus"
output_dir = "results"
timeout_ms = 5000
```

3. **Run the fuzzer**:
```bash
./target/release/chaindelta --config config.toml
```

### Monitoring Progress

- **Fuzzer logs**: `ChainDelta/results/logs/`
- **Coverage data**: `ChainDelta/results/coverage/`
- **Discovered bugs**: `ChainDelta/results/solutions/`
- **Agent logs**: Check stderr/stdout files in archive directories

## Troubleshooting

### Common Issues

1. **"Working directory" error**: Always run fuzzer commands from `ChainDelta/` directory
2. **GitHub token issues**: Ensure `GITHUB_TOKEN` is set for instrumentation
3. **Kurtosis failures**: Check Docker is running and Kurtosis is installed
4. **Port conflicts**: Ensure ports 48545-48546 and 40303-40304 are available

### Getting Help

- Check `CLAUDE.md` for detailed implementation notes
- Review logs in result archive directories
- Examine benchmark case configurations for examples

## Performance Notes

- Each benchmark case runs for 60 minutes by default
- Full benchmark suite takes ~10 hours to complete
- Kurtosis mode has additional container overhead
- AI agent adds intelligent test generation but requires more resources
