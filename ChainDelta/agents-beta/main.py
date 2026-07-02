#!/usr/bin/env python3
"""
ChainDelta Environment Fuzzing Agent - Main Entry Point

Uses deepagents framework to orchestrate:
- Observer Agent: Intelligence gathering
- Executor Agent: State manipulation
- Generator Agent: Seed creation
"""

import argparse
import asyncio
import logging
import os
import signal
import sys
import threading
import time
from pathlib import Path

# Load environment variables from .env file (in agents-beta/)
try:
    from dotenv import load_dotenv
    load_dotenv(override=True)
except ImportError:
    print("Warning: python-dotenv not installed. Install with: pip install python-dotenv")

# Add parent directory to path for imports
sys.path.insert(0, str(Path(__file__).parent))

from agents.orchestrator import create_chain_delta_agent, ChainDeltaSettings
from agents.iteration_controller import IterationController
from utils.github_helpers import cleanup_vulnerable_code
from utils.trajectory_logger import ChainDeltaTrajectoryLogger
from utils.github_helpers import fetch_pr_diff


# Global shutdown event for graceful termination
_shutdown_event = threading.Event()
_shutdown_requested = False


def _signal_handler(signum, frame):
    """Handle SIGTERM and SIGINT for graceful shutdown."""
    global _shutdown_requested
    _shutdown_requested = True
    _shutdown_event.set()
    logger = logging.getLogger(__name__)
    logger.info(f"Received signal {signum}, initiating graceful shutdown...")


# Register signal handlers for graceful shutdown
signal.signal(signal.SIGTERM, _signal_handler)
signal.signal(signal.SIGINT, _signal_handler)


async def get_patch_details(pr_url: str) -> str:
    """
    Fetch patch details from GitHub PR.

    Args:
        pr_url: GitHub PR URL (required)

    Returns:
        Patch diff text for user message
    """
    try:
        diff_patch = await fetch_pr_diff(pr_url)
        return f"""**Diff Patch**:

```diff
{diff_patch}
```"""
    except Exception as e:
        logger.error(f"Failed to fetch PR details: {e}")
        raise ValueError(f"Failed to fetch patch details from {pr_url}: {str(e)}")

def setup_logging(verbose: bool = False) -> None:
    """Configure logging."""
    level = logging.DEBUG if verbose else logging.INFO

    # Check for NO_COLOR or ANSI_COLORS_DISABLED environment variable
    no_color = os.getenv('NO_COLOR', '1').lower() in ('1', 'true', 'yes')

    # Use plain format if colors disabled, otherwise allow default
    if no_color:
        logging.basicConfig(
            level=level,
            format='%(asctime)s - %(name)s - %(levelname)s - %(message)s',
            datefmt='%H:%M:%S',
            force=True
        )
    else:
        logging.basicConfig(
            level=level,
            format='%(asctime)s - %(name)s - %(levelname)s - %(message)s',
            datefmt='%H:%M:%S'
        )


def main():
    """Main entry point."""
    parser = argparse.ArgumentParser(
        description="ChainDelta Environment Fuzzing Agent",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="""
Examples:
  # Run with default Gemini model
  python main.py --before-rpc http://localhost:48545 --after-rpc http://localhost:48546 \\
      --pr-url https://github.com/ethereum/go-ethereum/pull/29623

  # Run with trajectory logging enabled
  python main.py --before-rpc http://localhost:48545 --after-rpc http://localhost:48546 \\
      --pr-url https://github.com/ethereum/go-ethereum/pull/29623 --enable-trajectory

  # Run with OpenAI model
  python main.py --model gpt-4o --before-rpc http://localhost:48545 \\
      --after-rpc http://localhost:48546 --pr-url https://github.com/ethereum/go-ethereum/pull/29623

  # Run with verbose output
  python main.py --before-rpc http://localhost:48545 --after-rpc http://localhost:48546 \\
      --pr-url https://github.com/ethereum/go-ethereum/pull/29623 -v
        """
    )

    parser.add_argument(
        "--model", "-m",
        default="gemini-2.5-pro",
        help="""LLM model to use (default: gemini-2.5-pro)

Supported models:
  - Gemini: gemini-2.5-pro, gemini-2.0-flash, models/gemini-2.5-pro
  - GPT: gpt-4o, gpt-4o-mini, gpt-4-turbo
  - Claude: claude-sonnet-4-5-20250929, claude-opus-4-5-20250929
  - GLM: glm-4-plus, glm-4-air, glm-4-flash, glm-4.7

Example:
  --model glm-4-plus
"""
    )
    parser.add_argument(
        "--temperature", "-t",
        type=float,
        default=0.1,
        help="Model temperature (default: 0.1)"
    )
    parser.add_argument(
        "--before-rpc",
        required=True,
        help="Before RPC endpoint URL"
    )
    parser.add_argument(
        "--after-rpc",
        required=True,
        help="After RPC endpoint URL"
    )
    parser.add_argument(
        "--pr-url",
        required=True,
        help="GitHub PR URL for patch details"
    )
    parser.add_argument(
        "--log-path",
        default="./results/logs",
        help="Directory for logs (default: ./results/logs)"
    )
    parser.add_argument(
        "--enable-trajectory",
        action="store_true",
        help="Enable trajectory logging for detailed execution tracking"
    )
    parser.add_argument(
        "--verbose", "-v",
        action="store_true",
        help="Enable verbose logging"
    )

    args = parser.parse_args()

    # Setup logging
    setup_logging(args.verbose)
    logger = logging.getLogger(__name__)

    logger.info("Starting ChainDelta Environment Fuzzing Agent")
    logger.info(f"Model: {args.model}")
    logger.info(f"Before RPC: {args.before_rpc}")
    logger.info(f"After RPC: {args.after_rpc}")
    logger.info(f"Trajectory logging: {'enabled' if args.enable_trajectory else 'disabled'}")

    settings = None  # Track settings for cleanup

    try:
        # Create settings
        settings = ChainDeltaSettings(
            llm_model=args.model,
            llm_temperature=args.temperature,
            logging_path=args.log_path,
        )

        # Create trajectory logger if enabled
        trajectory_logger = None
        if args.enable_trajectory:
            analysis_id = f"chaindelta_{int(time.time())}"
            target_info = {
                "pr_url": args.pr_url,
                "model": args.model,
            }
            trajectory_logger = ChainDeltaTrajectoryLogger(
                analysis_id=analysis_id,
                log_dir=settings.logging_path,  # Use resolved path from settings
                target_info=target_info,
                console_verbose=True,
            )
            logger.info(f"Trajectory logger created: {analysis_id}")
            logger.info(f"Logs will be saved to: {settings.logging_path}")

        # Fetch patch details
        logger.info("Fetching patch details from GitHub...")
        patch_details = asyncio.run(get_patch_details(args.pr_url))

        # Create agent
        agent = create_chain_delta_agent(
            before_rpc=args.before_rpc,
            after_rpc=args.after_rpc,
            pr_url=args.pr_url,
            settings=settings,
            trajectory_logger=trajectory_logger,
        )

        logger.info("Agent created successfully")
        logger.info("="*70)

        # Create user task with patch details
        task_message = f"""Analyze this Ethereum PR patch and generate intelligent fuzzer test cases.

{patch_details}

Your task is to:
1. Analyze the vulnerability shown in the PR patch
2. Use observer_agent to gather blockchain state intelligence
3. Use executor_agent to manipulate blockchain state and test edge cases
4. Use generator_agent to create targeted fuzzer seeds that expose differential behavior

Focus on generating seeds that trigger different responses between the before and after versions.
"""

        # Log user step if trajectory enabled
        if trajectory_logger:
            trajectory_logger.start_user_step(task_message)

        # Run the agent with continuous iteration
        print("\n" + "="*70)
        print("ChainDelta Environment Fuzzing Agent")
        print("="*70)
        print(f"\nPR: {args.pr_url}")
        print("="*70)
        print(f"\nAnalyzing patch and generating test cases...")
        print("Running in continuous iteration mode (press Ctrl+C to stop)\n")

        # Create iteration controller
        controller = IterationController(
            agent=agent,
            trajectory_logger=trajectory_logger,
            shutdown_event=_shutdown_event
        )

        # Reset shutdown event for this run
        _shutdown_event.clear()
        global _shutdown_requested
        _shutdown_requested = False

        # Run continuous loop (user sets timeout externally if needed)
        try:
            iteration_stats = controller.run_iterations(
                initial_task=task_message,
                max_iterations=None,  # Unlimited iterations
                max_time_seconds=3600  # Unlimited time (use external timeout)
            )

            # Log completion
            logger.info(f"Iteration loop complete: {iteration_stats['iterations']} iterations")
            logger.info(f"Total duration: {iteration_stats['duration_seconds']:.2f}s")

        except KeyboardInterrupt:
            logger.info(f"\nInterrupted by user after {controller.iteration} iterations")

    except KeyboardInterrupt:
        logger.info("Interrupted by user")
    except Exception as e:
        logger.error(f"Error: {e}", exc_info=True)
    finally:
        # Finalize trajectory if enabled (run even on interrupt/error)
        if trajectory_logger:
            trajectory_logger.finalize(
                final_result=f"Completed {controller.iteration if controller else 0} iterations",
                model_name=args.model
            )

        # Cleanup on exit (normal, interrupt, or error)
        if settings:
            logger.info("Performing cleanup...")

            # Clean vulnerable code directory
            if settings.vulnerable_code_dir.exists():
                cleanup_vulnerable_code(settings.vulnerable_code_dir)
                logger.info("Cleaned up vulnerable code directory")

            # # Clean hot-reload directory
            # hot_reload_dir = settings.corpus_dir / "hot_reload"
            # if hot_reload_dir.exists():
            #     cleaned_count = 0
            #     for seed_file in hot_reload_dir.glob("*.json"):
            #         try:
            #             seed_file.unlink()
            #             cleaned_count += 1
            #         except Exception as e:
            #             logger.warning(f"Failed to delete seed {seed_file}: {e}")

            #     if cleaned_count > 0:
            #         logger.info(f"Cleaned up {cleaned_count} seeds from hot-reload directory")

            logger.info("Cleanup completed")


if __name__ == "__main__":
    main()
