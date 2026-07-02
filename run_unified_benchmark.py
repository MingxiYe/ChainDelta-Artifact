#!/usr/bin/env python3
"""
Unified ChainDelta Benchmark Script - Fuzzer + Agent

This script runs both the ChainDelta fuzzer and AI agent in parallel for each benchmark case.
The fuzzer creates and manages the Kurtosis enclave, while the agent connects to it.

Prerequisites:
1. Run setup_benchmark_kurtosis.py first to build Docker images
2. Ensure Docker and Kurtosis are installed and running
3. Install agent dependencies: pip install -r ChainDelta/agents-beta/requirements.txt

Usage:
    python3 run_unified_benchmark.py [--timeout 3600] [--cases case1,case2]
"""

import os
import shutil
import subprocess
import json
import yaml
import time
import logging
import signal
import sys
import re
import threading
import queue
import argparse
from pathlib import Path
from datetime import datetime, timedelta
from typing import Dict, List, Optional, Tuple
import asyncio
import aiohttp

# Base paths
BASE_DIR = Path(__file__).parent.resolve()
CHAINDELTA_DIR = BASE_DIR / "ChainDelta"
BENCHMARK_DIR = BASE_DIR / "benchmark-v2"
UNIFIED_RESULTS_DIR = BASE_DIR / "unified_results_archive"
AGENTS_BETA_DIR = CHAINDELTA_DIR / "agents-beta"

# Default benchmark cases (23 cases total)
BENCHMARK_CASES = [
    "geth-29238", "geth-29343", "geth-29623", "geth-29644", "geth-29703", "geth-29738",
    "geth-29811", "geth-29824", "geth-30264", "geth-30318", "geth-30474",
    "geth-31049", "geth-31246", "geth-31336", "geth-31752", "geth-31934",
    "geth-32183", "geth-32461", "geth-32594", "geth-32794", "geth-32889", "geth-32894",
    "op-geth-543", 
    "geth-30729", "geth-30981",
]

# Global variables for cleanup
current_processes = {}
fuzzer_process = None
agent_process = None
original_cwd = None
shutdown_event = threading.Event()
# Agent configuration (can be overridden via CLI args)
AGENT_MODEL = "glm-4.7"
AGENT_ENABLE_TRAJECTORY = True


def setup_logging():
    """Configure detailed logging to both file and console"""
    timestamp = datetime.now().strftime("%Y%m%d_%H%M%S")
    log_file = BASE_DIR / f"unified_benchmark_{timestamp}.log"
    
    detailed_formatter = logging.Formatter(
        '%(asctime)s - %(levelname)s - [%(threadName)s] %(message)s',
        datefmt='%Y-%m-%d %H:%M:%S'
    )
    
    file_handler = logging.FileHandler(log_file)
    file_handler.setLevel(logging.DEBUG)
    file_handler.setFormatter(detailed_formatter)
    
    console_handler = logging.StreamHandler()
    console_handler.setLevel(logging.INFO)
    console_handler.setFormatter(logging.Formatter('%(levelname)s: %(message)s'))
    
    logging.basicConfig(
        level=logging.DEBUG,
        handlers=[file_handler, console_handler]
    )
    
    logging.info(f"Logging configured. Detailed log: {log_file}")
    return log_file


def signal_handler(signum, frame):
    """Handle interruption signals gracefully"""
    global fuzzer_process, agent_process
    
    logging.info(f"Received signal {signum}. Initiating graceful shutdown...")
    shutdown_event.set()
    
    # Terminate running processes
    for name, process in [("fuzzer", fuzzer_process), ("agent", agent_process)]:
        if process and process.poll() is None:
            logging.info(f"Terminating {name} process...")
            try:
                if os.name != 'nt':
                    os.killpg(os.getpgid(process.pid), signal.SIGTERM)
                else:
                    process.terminate()
                process.wait(timeout=10)
            except:
                process.kill()
                process.wait()
    
    # Restore original working directory
    if original_cwd:
        os.chdir(original_cwd)
    
    sys.exit(1)


def validate_environment():
    """Validate all prerequisites are met"""
    issues = []
    
    # Check directories
    if not CHAINDELTA_DIR.exists():
        issues.append(f"ChainDelta directory not found: {CHAINDELTA_DIR}")
    if not BENCHMARK_DIR.exists():
        issues.append(f"Benchmark directory not found: {BENCHMARK_DIR}")
    
    # Check Docker
    try:
        result = subprocess.run(["docker", "version"], capture_output=True, text=True)
        if result.returncode != 0:
            issues.append("Docker is not running")
    except FileNotFoundError:
        issues.append("Docker is not installed")
    
    # Check Kurtosis
    try:
        result = subprocess.run(["kurtosis", "version"], capture_output=True, text=True)
        if result.returncode != 0:
            issues.append("Kurtosis is not properly installed")
    except FileNotFoundError:
        issues.append("Kurtosis is not installed")

    # Check Python dependencies for agent
    try:
        import langchain
        import langchain_google_genai
        import pydantic
    except ImportError as e:
        issues.append(f"Missing Python dependency: {e}. Run: pip install -r ChainDelta/agents-beta/requirements.txt")
    
    if issues:
        logging.error("Environment validation failed:")
        for issue in issues:
            logging.error(f"  - {issue}")
        sys.exit(1)
    
    logging.info("Environment validation passed")


def build_chaindelta():
    """Build the ChainDelta fuzzer"""
    logging.info("Building ChainDelta fuzzer...")
    
    try:
        result = subprocess.run(
            ["just", "build_fuzzer"],
            capture_output=True,
            text=True,
            cwd=CHAINDELTA_DIR,
            check=True
        )
        logging.info("Fuzzer build successful")
        
        # Verify executable exists
        fuzzer_exe = CHAINDELTA_DIR / "target" / "release" / "chaindelta"
        if not fuzzer_exe.exists():
            raise RuntimeError(f"Fuzzer executable not found at {fuzzer_exe}")
        
    except subprocess.CalledProcessError as e:
        logging.error(f"Build failed: {e}")
        raise


def validate_docker_images_for_cases(cases_to_run: List[str]) -> bool:
    """Validate that Docker images exist for the specific cases to be run"""
    logging.info("Validating Docker images for benchmark cases...")
    missing_images = []

    for case_name in cases_to_run:
        yaml_path = BENCHMARK_DIR / case_name / "chaindelta.yaml"
        if not yaml_path.exists():
            missing_images.append(f"{case_name}: chaindelta.yaml not found")
            continue

        try:
            with open(yaml_path, 'r') as f:
                config = yaml.safe_load(f)

            participants = config.get('participants', [])
            for participant in participants:
                el_image = participant.get('el_image', '')
                if el_image:
                    result = subprocess.run(
                        ["docker", "images", "-q", el_image],
                        capture_output=True,
                        text=True
                    )
                    if not result.stdout.strip():
                        missing_images.append(f"{case_name}: {el_image}")

        except Exception as e:
            missing_images.append(f"{case_name}: error reading yaml - {e}")

    if missing_images:
        logging.error("Missing Docker images:")
        for img in missing_images:
            logging.error(f"  - {img}")
        logging.error("Run setup_benchmark_kurtosis.py to build missing images")
        return False

    logging.info(f"✅ All {len(cases_to_run)} cases have required Docker images")
    return True


def extract_pr_url(case_name: str) -> str:
    """Extract PR URL from context.yaml"""
    context_path = BENCHMARK_DIR / case_name / "context.yaml"

    if not context_path.exists():
        # Fallback to default pattern
        pr_number = case_name.split("-")[-1] if "-" in case_name else case_name
        return f"https://github.com/ethereum/go-ethereum/pull/{pr_number}"

    try:
        with open(context_path, 'r') as f:
            config = yaml.safe_load(f)

        pr_url = config.get('patch_info', {}).get('patch_url')
        if pr_url:
            logging.info(f"Extracted PR URL for {case_name}: {pr_url}")
            return pr_url
    except Exception as e:
        logging.warning(f"Failed to read context.yaml for {case_name}: {e}")

    # Fallback to default pattern
    pr_number = case_name.split("-")[-1] if "-" in case_name else case_name
    return f"https://github.com/ethereum/go-ethereum/pull/{pr_number}"


def extract_enclave_name(case_name: str) -> str:
    """Extract enclave name from chaindelta.yaml"""
    yaml_path = BENCHMARK_DIR / case_name / "chaindelta.yaml"
    
    if not yaml_path.exists():
        raise RuntimeError(f"Missing chaindelta.yaml for {case_name}")
    
    with open(yaml_path, 'r') as f:
        config = yaml.safe_load(f)
    
    enclave_name = config.get('chaindelta_params', {}).get('enclave_name')
    if not enclave_name:
        # Fallback to default pattern
        enclave_name = f"chaindelta-{case_name}"
    
    logging.info(f"Extracted enclave name for {case_name}: {enclave_name}")
    return enclave_name


def wait_for_enclave(enclave_name: str, max_wait: int = 120) -> bool:
    """Wait for Kurtosis enclave to be ready"""
    logging.info(f"Waiting for enclave {enclave_name} to be ready...")
    
    start_time = time.time()
    while time.time() - start_time < max_wait:
        if shutdown_event.is_set():
            return False
            
        try:
            result = subprocess.run(
                ["kurtosis", "enclave", "inspect", enclave_name],
                capture_output=True,
                text=True,
                timeout=10
            )
            
            if result.returncode == 0 and "el-1-geth" in result.stdout and "el-2-geth" in result.stdout:
                logging.info(f"Enclave {enclave_name} is ready")
                return True
                
        except Exception as e:
            logging.debug(f"Enclave check failed: {e}")
        
        time.sleep(5)
    
    logging.error(f"Enclave {enclave_name} not ready after {max_wait} seconds")
    return False


def extract_rpc_endpoints(enclave_name: str) -> Dict[str, str]:
    """Extract RPC endpoints from running enclave"""
    try:
        result = subprocess.run(
            ["kurtosis", "enclave", "inspect", enclave_name],
            capture_output=True,
            text=True,
            timeout=30
        )
        
        if result.returncode != 0:
            logging.error(f"Failed to inspect enclave {enclave_name}")
            return {}
        
        endpoints = {}
        lines = result.stdout.split('\n')
        
        for i, line in enumerate(lines):
            # Look for el-1-geth (before node) - works with any CL client
            if 'el-1-geth' in line:
                for j in range(i, min(i+10, len(lines))):
                    if 'rpc:' in lines[j] and 'engine-rpc:' not in lines[j] and '->' in lines[j]:
                        match = re.search(r'(?<!engine-)rpc:\s*\d+/tcp\s*->\s*([\d.:]+)', lines[j])
                        if match:
                            endpoints['before'] = f"http://{match.group(1)}"
                            logging.debug(f"Found el-1 RPC endpoint: {endpoints['before']}")
                            break

            # Look for el-2-geth (after node) - works with any CL client
            elif 'el-2-geth' in line:
                for j in range(i, min(i+10, len(lines))):
                    if 'rpc:' in lines[j] and 'engine-rpc:' not in lines[j] and '->' in lines[j]:
                        match = re.search(r'(?<!engine-)rpc:\s*\d+/tcp\s*->\s*([\d.:]+)', lines[j])
                        if match:
                            endpoints['after'] = f"http://{match.group(1)}"
                            logging.debug(f"Found el-2 RPC endpoint: {endpoints['after']}")
                            break
        
        if endpoints.get('before') and endpoints.get('after'):
            logging.info(f"Successfully extracted RPC endpoints from {enclave_name}")
            return endpoints
        else:
            logging.warning(f"Could not extract all endpoints from {enclave_name}")
            return endpoints
            
    except Exception as e:
        logging.error(f"Error extracting endpoints: {e}")
        return {}


async def verify_endpoints(endpoints: Dict[str, str]) -> bool:
    """Verify that RPC endpoints are accessible"""
    async def check_endpoint(url: str, name: str) -> bool:
        for attempt in range(10):
            try:
                payload = {"jsonrpc": "2.0", "method": "eth_blockNumber", "params": [], "id": 1}
                async with aiohttp.ClientSession() as session:
                    async with session.post(url, json=payload, timeout=aiohttp.ClientTimeout(total=5)) as response:
                        if response.status == 200:
                            data = await response.json()
                            if "result" in data:
                                logging.info(f"Endpoint {name} ({url}) is accessible")
                                return True
            except Exception as e:
                if attempt == 0:
                    logging.debug(f"Endpoint {name} not ready yet: {e}")
            
            await asyncio.sleep(2)
        
        logging.error(f"Endpoint {name} ({url}) failed verification")
        return False
    
    results = await asyncio.gather(
        check_endpoint(endpoints.get('before', ''), 'before'),
        check_endpoint(endpoints.get('after', ''), 'after')
    )
    
    return all(results)


def setup_case_files(case_name: str, output_dir: Path):
    """Setup files for both fuzzer and agent"""
    logging.info(f"Setting up files for {case_name}")
    
    benchmark_case_dir = BENCHMARK_DIR / case_name
    
    # Create subdirectories
    fuzzer_dir = output_dir / "fuzzer"
    agent_dir = output_dir / "agent"
    fuzzer_dir.mkdir(parents=True, exist_ok=True)
    agent_dir.mkdir(parents=True, exist_ok=True)
    
    # Setup for fuzzer (in ChainDelta directory structure)
    instrumented_dir = CHAINDELTA_DIR / "instrumented_target_data"
    results_dir = CHAINDELTA_DIR / "results"
    
    instrumented_dir.mkdir(parents=True, exist_ok=True)
    results_dir.mkdir(parents=True, exist_ok=True)
    (results_dir / "logs").mkdir(parents=True, exist_ok=True)
    
    # Copy configuration files
    files_to_copy = [
        ("chaindelta.yaml", results_dir),
        ("config.toml", results_dir),
        ("genesis.json", results_dir),
        ("coverage_mapping_before.json", instrumented_dir),
        ("coverage_mapping_after.json", instrumented_dir),
        ("callgraph_report.json", instrumented_dir)
    ]
    
    for file_name, dest_dir in files_to_copy:
        src_file = benchmark_case_dir / file_name
        if src_file.exists():
            shutil.copy2(src_file, dest_dir / file_name)
    
    logging.info(f"Files set up for {case_name}")


def run_fuzzer_with_timeout(case_name: str, timeout: int, output_dir: Path) -> Dict:
    """Run the ChainDelta fuzzer"""
    global fuzzer_process, original_cwd

    logging.info(f"Starting fuzzer for {case_name} (timeout: {timeout}s)")

    # Save and change to ChainDelta directory
    if not original_cwd:
        original_cwd = os.getcwd()

    try:
        os.chdir(CHAINDELTA_DIR)
        logging.info(f"Changed to working directory: {CHAINDELTA_DIR}")

        fuzzer_cmd = [
            "sudo", "./target/release/chaindelta",
            "--config-path", "results/config.toml"
        ]

        stdout_log = output_dir / "fuzzer" / "stdout.log"
        stderr_log = output_dir / "fuzzer" / "stderr.log"

        with open(stdout_log, 'w') as out, open(stderr_log, 'w') as err:
            fuzzer_process = subprocess.Popen(
                fuzzer_cmd,
                stdout=out,
                stderr=err,
                stdin=subprocess.DEVNULL,
                cwd=CHAINDELTA_DIR,
                preexec_fn=os.setsid if os.name != 'nt' else None
            )

            start_time = time.time()

            # Monitor process with timeout
            while time.time() - start_time < timeout:
                if shutdown_event.is_set():
                    break

                if fuzzer_process.poll() is not None:
                    # Process ended early
                    break

                time.sleep(1)

            # Timeout or shutdown - terminate fuzzer
            if fuzzer_process.poll() is None:
                logging.info("Terminating fuzzer due to timeout/shutdown")
                if os.name != 'nt':
                    os.killpg(os.getpgid(fuzzer_process.pid), signal.SIGTERM)
                else:
                    fuzzer_process.terminate()

                try:
                    fuzzer_process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    fuzzer_process.kill()
                    fuzzer_process.wait()

            execution_time = time.time() - start_time
            return_code = fuzzer_process.returncode

            # Copy fuzzer results to output directory
            fuzzer_results = CHAINDELTA_DIR / "results"
            if fuzzer_results.exists():
                shutil.copytree(fuzzer_results, output_dir / "fuzzer" / "results", dirs_exist_ok=True)

            return {
                'success': return_code == 0 or execution_time >= timeout - 10,
                'execution_time': execution_time,
                'return_code': return_code,
                'timeout': execution_time >= timeout - 10
            }

    except Exception as e:
        logging.error(f"Error running fuzzer: {e}")
        return {'success': False, 'error': str(e)}
    finally:
        fuzzer_process = None
        os.chdir(original_cwd)


def run_agent_with_timeout(case_name: str, endpoints: Dict[str, str], pr_url: str, timeout: int, output_dir: Path, model: str = "glm-4.7", enable_trajectory: bool = True) -> Dict:
    """Run the ChainDelta agent-beta"""
    global agent_process

    logging.info(f"Starting agent-beta for {case_name} with endpoints: {endpoints}")

    # Find virtual environment Python
    python_exec = CHAINDELTA_DIR / ".venv" / "bin" / "python3"
    if not python_exec.exists():
        python_exec = "python3"
    else:
        python_exec = str(python_exec)

    # Change to agents-beta directory
    agents_beta_main = AGENTS_BETA_DIR / "main.py"
    if not agents_beta_main.exists():
        logging.error(f"Agent-beta main.py not found at {agents_beta_main}")
        return {'success': False, 'error': 'Agent-beta main.py not found'}

    cmd = [
        python_exec, "main.py",
        "--before-rpc", endpoints['before'],
        "--after-rpc", endpoints['after'],
        "--pr-url", pr_url,
        "--model", model,
    ]

    if enable_trajectory:
        cmd.append("--enable-trajectory")

    stdout_log = output_dir / "agent" / "stdout.log"
    stderr_log = output_dir / "agent" / "stderr.log"

    try:
        env = os.environ.copy()
        # Disable ANSI colors in logs
        env['NO_COLOR'] = '1'
        env['ANSI_COLORS_DISABLED'] = '1'
        env['TERM'] = 'dumb'
        # Disable Rich library colors
        env['RICH_FORCE_TERMINAL'] = 'false'
        # Force LangChain to plain text output
        env['LANGCHAIN_DISABLE_COLORS'] = 'true'

        with open(stdout_log, 'w') as out, open(stderr_log, 'w') as err:
            agent_process = subprocess.Popen(
                cmd,
                stdout=out,
                stderr=err,
                cwd=AGENTS_BETA_DIR,
                env=env,
                preexec_fn=os.setsid if os.name != 'nt' else None
            )

            start_time = time.time()

            # Monitor process with timeout
            while time.time() - start_time < timeout:
                if shutdown_event.is_set():
                    break

                if agent_process.poll() is not None:
                    break

                time.sleep(1)

            # Terminate if still running
            if agent_process.poll() is None:
                logging.info("Terminating agent due to timeout/shutdown")
                agent_process.terminate()

                # Give agent more time for graceful shutdown (finalize trajectory, cleanup)
                try:
                    agent_process.wait(timeout=60)
                    logging.info("Agent terminated gracefully")
                except subprocess.TimeoutExpired:
                    logging.warning("Agent did not terminate gracefully, force killing")
                    agent_process.kill()
                    agent_process.wait()

            execution_time = time.time() - start_time
            return_code = agent_process.returncode

            # Collect agent corpus (hot_reload seeds)
            corpus_dir = CHAINDELTA_DIR / "corpus" / "hot_reload"
            if corpus_dir.exists():
                agent_corpus_dir = output_dir / "agent" / "corpus"
                agent_corpus_dir.mkdir(parents=True, exist_ok=True)

                seed_count = 0
                for json_file in corpus_dir.glob("*.json"):
                    shutil.copy2(json_file, agent_corpus_dir)
                    json_file.unlink()  # Clean up for next run
                    seed_count += 1

                logging.info(f"Copied {seed_count} seeds from hot_reload to output")

            # Note: Agent logs are already copied by run_fuzzer_with_timeout via results folder

            return {
                'success': return_code == 0 or execution_time >= timeout - 10,
                'execution_time': execution_time,
                'return_code': return_code,
                'timeout': execution_time >= timeout - 10
            }

    except Exception as e:
        logging.error(f"Error running agent: {e}")
        return {'success': False, 'error': str(e)}
    finally:
        agent_process = None


def cleanup_kurtosis_enclave(enclave_name: str):
    """Clean up Kurtosis enclave"""
    try:
        subprocess.run(
            ["kurtosis", "enclave", "rm", enclave_name, "--force"],
            capture_output=True,
            text=True,
            timeout=30
        )
        logging.info(f"Cleaned up enclave: {enclave_name}")
    except:
        pass


def cleanup_between_runs():
    """Clean up working directories between runs"""
    directories_to_clean = [
        CHAINDELTA_DIR / "results",
        CHAINDELTA_DIR / "instrumented_target_data",
        CHAINDELTA_DIR / "corpus" / "hot_reload",
    ]

    for directory in directories_to_clean:
        if directory.exists():
            # Try regular removal first
            try:
                shutil.rmtree(directory)
            except PermissionError:
                # If that fails, try with sudo (files may be owned by root)
                try:
                    subprocess.run(
                        ["sudo", "rm", "-rf", str(directory)],
                        capture_output=True,
                        timeout=30
                    )
                    logging.debug(f"Used sudo to clean {directory}")
                except Exception as e:
                    logging.warning(f"Failed to clean {directory} even with sudo: {e}")
        # Recreate directory
        directory.mkdir(parents=True, exist_ok=True)

    # Recreate subdirectories
    (CHAINDELTA_DIR / "results" / "logs").mkdir(parents=True, exist_ok=True)
    (CHAINDELTA_DIR / "corpus" / "hot_reload").mkdir(parents=True, exist_ok=True)


def run_case(case_name: str, timeout: int) -> Dict:
    """Run both fuzzer and agent for a single case"""
    logging.info(f"{'='*60}")
    logging.info(f"Starting case: {case_name}")
    logging.info(f"{'='*60}")
    
    timestamp = datetime.now().strftime("%Y%m%d_%H%M%S")
    output_dir = UNIFIED_RESULTS_DIR / f"{case_name}_{timestamp}"
    output_dir.mkdir(parents=True, exist_ok=True)
    
    case_start = time.time()
    
    result = {
        'case_name': case_name,
        'timestamp': timestamp,
        'output_dir': str(output_dir),
        'fuzzer': None,
        'agent': None,
        'status': 'pending'
    }
    
    try:
        # Extract enclave name
        enclave_name = extract_enclave_name(case_name)
        
        # Clean up any existing enclave
        cleanup_kurtosis_enclave(enclave_name)
        
        # Setup files
        setup_case_files(case_name, output_dir)
        
        # Start fuzzer in thread
        fuzzer_result = {'status': 'starting'}
        agent_result = {'status': 'pending'}
        
        def run_fuzzer_thread():
            nonlocal fuzzer_result
            try:
                fuzzer_result = run_fuzzer_with_timeout(case_name, timeout, output_dir)
                logging.info(f"Fuzzer completed for {case_name}")
            except Exception as e:
                logging.error(f"Fuzzer thread error: {e}")
                fuzzer_result = {'success': False, 'error': str(e)}
        
        def run_agent_thread():
            nonlocal agent_result
            try:
                # Extract PR URL for this case
                pr_url = extract_pr_url(case_name)

                # Wait for enclave to be ready
                if wait_for_enclave(enclave_name, max_wait=120):
                    # Extract endpoints
                    endpoints = extract_rpc_endpoints(enclave_name)

                    if endpoints.get('before') and endpoints.get('after'):
                        # Verify endpoints are accessible
                        if asyncio.run(verify_endpoints(endpoints)):
                            # Run agent with PR URL, model, and trajectory enabled
                            agent_result = run_agent_with_timeout(
                                case_name, endpoints, pr_url, timeout, output_dir,
                                model=AGENT_MODEL, enable_trajectory=AGENT_ENABLE_TRAJECTORY
                            )
                            logging.info(f"Agent completed for {case_name}")
                        else:
                            agent_result = {'success': False, 'error': 'Endpoints not accessible'}
                    else:
                        agent_result = {'success': False, 'error': 'Could not extract endpoints'}
                else:
                    agent_result = {'success': False, 'error': 'Enclave not ready'}

            except Exception as e:
                logging.error(f"Agent thread error: {e}")
                agent_result = {'success': False, 'error': str(e)}
        
        # Start fuzzer thread
        fuzzer_thread = threading.Thread(target=run_fuzzer_thread, name=f"Fuzzer-{case_name}")
        fuzzer_thread.start()
        
        # Start agent thread (with delay to let fuzzer create enclave)
        time.sleep(30)  # Give fuzzer time to start enclave
        agent_thread = threading.Thread(target=run_agent_thread, name=f"Agent-{case_name}")
        agent_thread.start()
        
        # Wait for both threads
        fuzzer_thread.join()
        agent_thread.join()
        
        result['fuzzer'] = fuzzer_result
        result['agent'] = agent_result
        result['status'] = 'completed'
        
    except Exception as e:
        logging.error(f"Error in case {case_name}: {e}")
        result['status'] = 'failed'
        result['error'] = str(e)
        
    finally:
        # Cleanup
        cleanup_kurtosis_enclave(enclave_name)
        cleanup_between_runs()
        
        result['duration'] = time.time() - case_start
        logging.info(f"Case {case_name} completed in {result['duration']:.1f}s")
    
    return result


def generate_report(results: List[Dict], log_file: Path):
    """Generate final report"""
    timestamp = datetime.now().strftime("%Y%m%d_%H%M%S")
    
    # JSON report
    json_report = UNIFIED_RESULTS_DIR / f"unified_report_{timestamp}.json"
    with open(json_report, 'w') as f:
        json.dump(results, f, indent=2, default=str)
    
    # Console summary
    print("\n" + "="*80)
    print("UNIFIED BENCHMARK RESULTS")
    print("="*80)
    
    completed = [r for r in results if r['status'] == 'completed']
    failed = [r for r in results if r['status'] == 'failed']
    
    print(f"Total cases: {len(results)}")
    print(f"Completed: {len(completed)}")
    print(f"Failed: {len(failed)}")
    print()
    
    # Results table
    print(f"{'Case':<15} {'Status':<10} {'Fuzzer':<15} {'Agent':<15} {'Duration':<10}")
    print("-"*70)
    
    for result in results:
        case = result['case_name']
        status = result['status'].upper()[:10]
        
        fuzzer_status = "N/A"
        agent_status = "N/A"
        
        if result.get('fuzzer'):
            fuzzer_status = "PASS" if result['fuzzer'].get('success') else "FAIL"
        if result.get('agent'):
            agent_status = "PASS" if result['agent'].get('success') else "FAIL"
        
        duration = f"{result.get('duration', 0):.1f}s"
        
        print(f"{case:<15} {status:<10} {fuzzer_status:<15} {agent_status:<15} {duration:<10}")
    
    print("-"*70)
    print()
    print(f"Results saved to: {UNIFIED_RESULTS_DIR}")
    print(f"JSON report: {json_report}")
    print(f"Log file: {log_file}")
    print("="*80)


def main():
    """Main execution function"""
    global original_cwd, AGENT_MODEL, AGENT_ENABLE_TRAJECTORY

    parser = argparse.ArgumentParser(
        description="Run unified ChainDelta fuzzer + agent benchmark",
        formatter_class=argparse.RawDescriptionHelpFormatter
    )

    parser.add_argument(
        '--timeout',
        type=int,
        default=3600,
        help='Timeout per case in seconds (default: 3600)'
    )
    parser.add_argument(
        '--cases',
        type=str,
        help='Comma-separated list of cases to run (default: all)'
    )
    parser.add_argument(
        '--model',
        type=str,
        default='glm-4.7',
        help='LLM model for agent (default: glm-4.7). Options: glm-4.7, glm-4-plus, gemini-2.5-pro, gpt-4o, etc.'
    )
    parser.add_argument(
        '--no-trajectory',
        action='store_true',
        help='Disable trajectory logging for agent (enabled by default)'
    )

    args = parser.parse_args()

    # Update global agent configuration from CLI args
    AGENT_MODEL = args.model
    AGENT_ENABLE_TRAJECTORY = not args.no_trajectory

    # Setup
    signal.signal(signal.SIGINT, signal_handler)
    signal.signal(signal.SIGTERM, signal_handler)

    original_cwd = os.getcwd()
    log_file = setup_logging()

    try:
        logging.info("Starting unified ChainDelta benchmark")
        logging.info(f"Timeout per case: {args.timeout} seconds")
        logging.info(f"Agent model: {AGENT_MODEL}")
        logging.info(f"Agent trajectory: {'enabled' if AGENT_ENABLE_TRAJECTORY else 'disabled'}")
        
        # Validate environment
        validate_environment()
        
        # Build fuzzer
        build_chaindelta()
        
        # Create output directory
        UNIFIED_RESULTS_DIR.mkdir(parents=True, exist_ok=True)
        
        # Determine cases to run
        if args.cases:
            cases_to_run = [c.strip() for c in args.cases.split(',')]
        else:
            cases_to_run = BENCHMARK_CASES
        
        # Check cases exist
        for case in cases_to_run:
            if not (BENCHMARK_DIR / case).exists():
                logging.error(f"Case {case} does not exist")
                sys.exit(1)
        
        logging.info(f"Will run {len(cases_to_run)} cases: {cases_to_run}")

        # Validate Docker images for specific cases
        if not validate_docker_images_for_cases(cases_to_run):
            sys.exit(1)

        # Run cases
        results = []
        start_time = datetime.now()
        
        for i, case_name in enumerate(cases_to_run, 1):
            if shutdown_event.is_set():
                break
                
            logging.info(f"\nProgress: {i}/{len(cases_to_run)} cases")
            
            result = run_case(case_name, args.timeout)
            results.append(result)
            
            # Show ETA
            if i < len(cases_to_run):
                elapsed = (datetime.now() - start_time).total_seconds()
                avg_time = elapsed / i
                remaining = len(cases_to_run) - i
                eta_seconds = remaining * avg_time
                eta = datetime.now() + timedelta(seconds=eta_seconds)
                logging.info(f"ETA: {eta.strftime('%H:%M:%S')}")
        
        # Generate report
        generate_report(results, log_file)
        
        total_duration = datetime.now() - start_time
        logging.info(f"Total execution time: {total_duration}")
        
    except KeyboardInterrupt:
        logging.info("Benchmark interrupted by user")
    except Exception as e:
        logging.error(f"Fatal error: {e}", exc_info=True)
    finally:
        if original_cwd:
            os.chdir(original_cwd)


if __name__ == "__main__":
    main()