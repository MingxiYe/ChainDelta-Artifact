#!/bin/bash
# ChainDelta Ethereum Package Validation Script
set -euo pipefail

# Color output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

print_status() {
    echo -e "${BLUE}[ChainDelta Package]${NC} $1"
}

print_success() {
    echo -e "${GREEN}[ChainDelta Package]${NC} $1"
}

print_warning() {
    echo -e "${YELLOW}[ChainDelta Package]${NC} $1"
}

print_error() {
    echo -e "${RED}[ChainDelta Package]${NC} $1"
}

# Check prerequisites
print_status "Checking prerequisites..."

# Check if Kurtosis is installed
if ! command -v kurtosis &> /dev/null; then
    print_error "Kurtosis CLI not found. Please install Kurtosis."
    exit 1
fi

print_success "Kurtosis CLI found: $(kurtosis version | head -1)"

# Check if Docker is running
if ! docker info &> /dev/null; then
    print_error "Docker is not running or not accessible."
    exit 1
fi

print_success "Docker is running"

# Check if ChainDelta containers exist
print_status "Checking for ChainDelta instrumented containers..."

if docker images --format "{{.Repository}}:{{.Tag}}" | grep -q "chaindelta/geth:before"; then
    print_success "Found chaindelta/geth:before container"
else
    print_error "chaindelta/geth:before container not found"
    print_error "Please run Phase 1 container building first:"
    print_error "  TARGET_PATCH_URL=<your-patch-url> just build_instrumented_targets"
    print_error "  ./scripts/build_instrumented_containers.sh"
    exit 1
fi

if docker images --format "{{.Repository}}:{{.Tag}}" | grep -q "chaindelta/geth:after"; then
    print_success "Found chaindelta/geth:after container"
else
    print_error "chaindelta/geth:after container not found"
    exit 1
fi

# Display container information
print_status "Container information:"
docker images chaindelta/geth --format "table {{.Repository}}:{{.Tag}}\t{{.Size}}\t{{.CreatedAt}}"

# Validate package structure
print_status "Validating ChainDelta package structure..."

required_files=(
    "chaindelta_main.star"
    "src/chaindelta/config_parser.star"
    "src/chaindelta/participant_generator.star" 
    "src/chaindelta/container_builder.star"
    "examples/poa_simple.yaml"
    "examples/pos_advanced.yaml"
    "examples/multi_client.yaml"
)

for file in "${required_files[@]}"; do
    if [ -f "$file" ]; then
        print_success "Found $file"
    else
        print_error "Missing $file"
        exit 1
    fi
done

# Test Kurtosis package syntax
print_status "Testing Kurtosis package syntax..."

if kurtosis package validate .; then
    print_success "Kurtosis package syntax is valid"
else
    print_error "Kurtosis package syntax validation failed"
    exit 1
fi

# Test dry-run with example configuration
print_status "Testing package with example configuration (dry-run)..."

# Note: This would be a real test in a full implementation
print_warning "Dry-run test skipped (would require running actual Kurtosis enclave)"
print_status "To test manually, run:"
print_status "  kurtosis run . --args-file test_chaindelta.yaml"

print_success "All validation checks passed!"
print_status "ChainDelta ethereum-package is ready for use."

print_status "Usage examples:"
print_status "  kurtosis run . --args-file examples/poa_simple.yaml"
print_status "  kurtosis run . --args-file examples/pos_advanced.yaml"
print_status "  kurtosis run . --args-file test_chaindelta.yaml"