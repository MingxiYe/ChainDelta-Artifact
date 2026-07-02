# ChainDelta Ethereum Package

This is a ChainDelta-enhanced version of the [ethereum-package](https://github.com/ethpandaops/ethereum-package) that adds support for differential fuzzing of instrumented blockchain clients.

## Overview

ChainDelta extends ethereum-package to enable differential fuzzing between "before" and "after" versions of instrumented Ethereum clients. This allows you to:

- **Test patches** against blockchain clients by comparing before/after behavior
- **Find regressions** and behavioral changes introduced by code changes
- **Collect coverage data** from instrumented binaries during fuzzing
- **Leverage battle-tested infrastructure** from ethereum-package

## Prerequisites

1. **Kurtosis**: Install [Kurtosis CLI](https://docs.kurtosis.com/install/) v2.0+
2. **Docker**: Ensure Docker is running with sufficient resources (8GB+ RAM recommended)
3. **ChainDelta Phase 1**: Must have instrumented containers built:
   ```bash
   # From ChainDelta project root
   TARGET_PATCH_URL=https://github.com/ethereum/go-ethereum/pull/YOUR_PR just build_instrumented_targets
   ./scripts/build_instrumented_containers.sh
   ```

## Quick Start

1. **Ensure instrumented containers exist**:
   ```bash
   docker images | grep chaindelta/geth
   # Should show: chaindelta/geth:before and chaindelta/geth:after
   ```

2. **Run simple PoA differential fuzzing**:
   ```bash
   kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
     --args-file examples/poa_simple.yaml
   ```

3. **Run advanced PoS setup with monitoring**:
   ```bash
   kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
     --args-file examples/pos_advanced.yaml
   ```

## Configuration

### ChainDelta-Specific Parameters

```yaml
# Required: GitHub patch URL for instrumentation
patch_url: "https://github.com/ethereum/go-ethereum/pull/12345"

# Consensus mechanism: poa, pos, or pow
consensus_type: "poa"

# Network ID for the testnet
network_id: 1337

# Coverage shared memory size in bytes
coverage_size: 1048576  # 1MB

# Fuzzing parameters
fuzzing_params:
  timeout_ms: 5000
  corpus_dir: "./corpus"
```

### Ethereum Package Parameters

All standard ethereum-package parameters are supported:

```yaml
# Network configuration
network_params:
  network: "kurtosis"
  preset: "minimal"
  seconds_per_slot: 1

# Additional services
additional_services:
  - "prometheus"
  - "grafana"
  - "dora"

# Global settings
global_log_level: "info"
persistent: false
```

## Consensus Mechanisms

### Proof-of-Authority (PoA) - Recommended
- **Fast block times** (1 second) for rapid fuzzing
- **Deterministic** block production
- **Minimal setup** complexity
- **Best for** most differential fuzzing scenarios

```yaml
consensus_type: "poa"
network_params:
  seconds_per_slot: 1  # Fast blocks for fuzzing
```

### Proof-of-Stake (PoS)
- **Realistic** post-merge testing
- **Engine API** integration testing
- **More complex** but comprehensive
- **Best for** testing merge-related changes

```yaml
consensus_type: "pos"
network_params:
  seconds_per_slot: 12  # Standard Ethereum timing
  genesis_delay: 30     # More setup time needed
```

### Proof-of-Work (PoW)
- **Legacy** pre-merge testing
- **Mining-based** consensus
- **Best for** testing historical versions

```yaml
consensus_type: "pow"
# Mining will be enabled automatically
```

## Architecture

### Service Layout

When launched, ChainDelta creates:

1. **Before-patch node**: `chaindelta/geth:before` with coverage collection
2. **After-patch node**: `chaindelta/geth:after` with coverage collection  
3. **Shared coverage volume**: Memory-mapped files for coverage data
4. **Network formation**: Automatic peer discovery and connection
5. **Optional services**: Monitoring, block explorers, etc.

### Coverage Integration

- **Memory mapping**: Coverage data stored in shared volume at `/coverage/`
- **Before target**: `/coverage/before.mmap`
- **After target**: `/coverage/after.mmap`
- **Environment variables**: `COVERAGE_MMAP_FILE` and `COVERAGE_SHM_SIZE`

### Port Mapping

Services are automatically assigned ports by Kurtosis:
- **Before target RPC**: Auto-assigned (typically 48545)
- **After target RPC**: Auto-assigned (typically 48546)
- **Monitoring services**: Standard ethereum-package ports

## Usage Examples

### Basic Differential Fuzzing

```bash
# 1. Create configuration
cat > my_config.yaml << EOF
patch_url: "https://github.com/ethereum/go-ethereum/pull/28930"
consensus_type: "poa"
network_id: 1337
coverage_size: 1048576
EOF

# 2. Launch testnet
kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
  --args-file my_config.yaml

# 3. The output will show RPC endpoints and enclave name
# Use these in your ChainDelta fuzzer configuration
```

### With Monitoring and Debugging

```bash
# Use the advanced example with Prometheus + Grafana
kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
  --args-file examples/pos_advanced.yaml

# Access Grafana dashboard at: http://localhost:3000
# Username: admin, Password: admin
```

### Custom Configuration

```yaml
# my_advanced_config.yaml
patch_url: "https://github.com/ethereum/go-ethereum/pull/YOUR_PR"
consensus_type: "poa"
network_id: 1340
coverage_size: 4194304  # 4MB for complex testing

# Custom network parameters
network_params:
  network: "kurtosis"
  preset: "minimal"
  seconds_per_slot: 3
  genesis_delay: 20

# Enable monitoring
additional_services:
  - "prometheus"
  - "dora"

# Resource allocation
participants:
  - el_min_cpu: 2000
    el_max_cpu: 4000
    el_min_mem: 4096
    el_max_mem: 8192
```

## Integration with ChainDelta

After launching the testnet, you'll see output like:

```
✅ ChainDelta Setup Complete!
📋 Fuzzer Configuration:
   - Target Before RPC: http://127.0.0.1:48545
   - Target After RPC: http://127.0.0.1:48546
   - Coverage Volume: /tmp/kurtosis/chaindelta-1337/coverage
   - Enclave: chaindelta-1337

🔧 Ready for ChainDelta fuzzing! Use:
   cargo run --release -- --config kurtosis --enclave chaindelta-1337
```

Use these values in your ChainDelta configuration:

```toml
# config_kurtosis.toml
[fuzzer]
corpus_dir = "./corpus"
output_dir = "./results"
timeout_ms = 5000

mode = "kurtosis"

[kurtosis]
enclave_name = "chaindelta-1337"
target_before_rpc = "http://127.0.0.1:48545"
target_after_rpc = "http://127.0.0.1:48546"
coverage_volume_path = "/tmp/kurtosis/chaindelta-1337/coverage"
```

## Troubleshooting

### Container Build Issues

```bash
# Check if containers exist
docker images | grep chaindelta

# If missing, ensure Phase 1 is complete
cd /path/to/ChainDelta
TARGET_PATCH_URL=YOUR_URL just build_instrumented_targets
./scripts/build_instrumented_containers.sh
```

### Kurtosis Launch Issues

```bash
# Check Kurtosis status
kurtosis engine status

# Clean up previous enclaves
kurtosis enclave ls
kurtosis enclave rm chaindelta-1337 --force

# Check Docker resources
docker system df
docker system prune  # If needed
```

### Coverage Issues

```bash
# Inspect coverage volume
kurtosis enclave inspect chaindelta-1337

# Check coverage files
ls -la /tmp/kurtosis/chaindelta-1337/coverage/

# Validate container instrumentation
docker run --rm chaindelta/geth:before ls -la /app/covruntime/
```

### Performance Optimization

```yaml
# Increase resource allocation
network_params:
  preset: "minimal"  # Use minimal validator set

# Optimize for fuzzing
consensus_type: "poa"  # Fastest consensus
network_params:
  seconds_per_slot: 1  # Fastest block time

# Disable unnecessary services
additional_services: []  # Minimal services
```

## Advanced Usage

### Custom Participants

While ChainDelta automatically generates participants, you can override them:

```yaml
participants:
  - el_type: geth
    el_image: "chaindelta/geth:before"
    el_extra_env_vars:
      COVERAGE_MMAP_FILE: "/coverage/custom_before.mmap"
    validator_count: 128  # More validators
```

### Multiple Test Scenarios

```bash
# Run different configurations in parallel
kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
  --enclave-id scenario-1 --args-file config1.yaml

kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
  --enclave-id scenario-2 --args-file config2.yaml
```

### Integration with CI/CD

```yaml
# .github/workflows/differential-fuzzing.yml
steps:
  - name: Build instrumented containers
    run: |
      TARGET_PATCH_URL=${{ env.PATCH_URL }} just build_instrumented_targets
      ./scripts/build_instrumented_containers.sh
      
  - name: Run differential fuzzing
    run: |
      kurtosis run github.com/chaindelta/chaindelta-ethereum-package \
        --args-file .github/configs/ci_fuzzing.yaml
        
  - name: Collect results
    run: |
      cp -r /tmp/kurtosis/*/coverage ./fuzzing-results/
```

## Contributing

This package extends ethereum-package with minimal changes. To contribute:

1. **Fork** this repository
2. **Create** feature branch
3. **Test** with various configurations
4. **Submit** pull request

Keep changes focused on ChainDelta-specific functionality and maintain compatibility with upstream ethereum-package updates.

## License

Same as ethereum-package: MIT License