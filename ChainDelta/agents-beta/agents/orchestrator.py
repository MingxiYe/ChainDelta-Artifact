"""
Main Orchestrator using deepagents framework.

Creates a main agent with three subagents:
- Observer Agent: Intelligence gathering
- Executor Agent: State manipulation
- Generator Agent: Seed creation
"""

import asyncio
import logging
import os
from pathlib import Path
from typing import Optional

from langchain.chat_models import init_chat_model
from deepagents import create_deep_agent
from deepagents.backends import FilesystemBackend

# Add parent directory to path to import prompts
import sys
sys.path.insert(0, str(Path(__file__).parent.parent))

from prompts.main_agent_prompt import MAIN_AGENT_PROMPT
from prompts.observer_agent_prompt import OBSERVER_AGENT_PROMPT
from prompts.executor_agent_prompt import get_executor_agent_prompt
from prompts.generator_agent_prompt import GENERATOR_AGENT_PROMPT

from tools.context import ToolContext
from tools.observer import create_all_observer_tools
from tools.executor import create_all_executor_tools
from tools.generator import create_all_generator_tools

from utils.github_helpers import (
    fetch_and_save_vulnerable_code,
    cleanup_vulnerable_code,
)
from utils.trajectory_logger import ChainDeltaTrajectoryLogger
from middleware.trajectory_capture import ChainDeltaTrajectoryCaptureMiddleware

logger = logging.getLogger(__name__)

class ChainDeltaSettings:
    """Configuration settings for ChainDelta agent."""

    @staticmethod
    def _get_project_root() -> Path:
        """
        Find ChainDelta project root directory.

        Searches upward from this file until finding a directory containing
        the fuzzer's Cargo.toml.

        Returns:
            Path to ChainDelta project root
        """
        current = Path(__file__).resolve().parent
        while current != current.parent:
            if (current / "Cargo.toml").exists():
                return current
            current = current.parent

        # Fallback: assume we're in agents-beta, go up two levels to reach project root
        return Path(__file__).resolve().parent.parent.parent


    def __init__(
        self,
        llm_model: str = "gemini-2.5-pro",
        llm_temperature: float = 0.1,
        logging_path: str = "./results/logs",
        corpus_dir: str = "./corpus",
    ):
        """Initialize settings with resolved absolute paths.

        Args:
            llm_model: LLM model to use (e.g., "gemini-2.5-pro", "gpt-4o")
            llm_temperature: Temperature for LLM
            logging_path: Directory for analysis logs (relative to project root, default: ./logs)
            corpus_dir: Corpus directory for fuzzer seeds (relative to project root, default: ./corpus)
            vulnerable_code_dir: Directory for vulnerable code (default: <logging_path>/vulnerable_code)
        """
        self.llm_model = llm_model
        self.llm_temperature = llm_temperature

        # Resolve all paths relative to project root
        project_root = self._get_project_root()

        # Resolve logging_path
        log_path = Path(logging_path)
        if not log_path.is_absolute():
            log_path = project_root / log_path
        self.logging_path = log_path

        # Resolve corpus_dir
        corpus_path = Path(corpus_dir)
        if not corpus_path.is_absolute():
            corpus_path = project_root / corpus_path
        self.corpus_dir = corpus_path

        # Resolve vulnerable_code_dir (default to logging_path/vulnerable_code)
        self.vulnerable_code_dir = log_path / "vulnerable_code"


def create_chain_delta_agent(
    before_rpc: str = None,
    after_rpc: str = None,
    pr_url: str = None,
    settings: Optional[ChainDeltaSettings] = None,
    trajectory_logger: Optional[ChainDeltaTrajectoryLogger] = None,
) -> tuple:
    """
    Create ChainDelta main agent with DeepAgents.

    The main agent can spawn three subagents:
    - observer_agent: Intelligence gathering (4 tools)
    - executor_agent: State manipulation (5 tools)
    - generator_agent: Seed creation (2 tools)

    Args:
        before_rpc: VULNERABLE RPC endpoint URL (pre-patch version, required)
        after_rpc: PATCHED RPC endpoint URL (post-patch version, required)
        pr_url: GitHub PR URL for patch details (required)
        settings: Configuration settings (paths, model, etc.)
        trajectory_logger: Optional trajectory logger (if None, one will be created)

    Returns:
        Tuple of (agent, trajectory_logger, cleanup_func)
        - agent: Configured DeepAgent ready for invocation
        - trajectory_logger: The trajectory logger instance (call .finalize() after execution)
        - cleanup_func: Call this to cleanup vulnerable code directory
    """
    if settings is None:
        settings = ChainDeltaSettings()

    if not before_rpc or not after_rpc:
        raise ValueError("before_rpc and after_rpc are required")

    if not pr_url:
        raise ValueError("pr_url is required")

    # Create logging directory
    settings.logging_path.mkdir(parents=True, exist_ok=True)

    logger.info("="*70)
    logger.info("Creating ChainDelta Environment Fuzzing Agent")
    logger.info("="*70)
    logger.info(f"Model: {settings.llm_model}")
    logger.info(f"Temperature: {settings.llm_temperature}")
    logger.info(f"Logging to: {settings.logging_path}")
    logger.info(f"Vulnerable code: {settings.vulnerable_code_dir}")
    logger.info(f"Corpus directory: {settings.corpus_dir}")
    logger.info(f"Hot reload directory: {settings.corpus_dir / 'hot_reload'}")
    logger.info(f"Vulnerable RPC (pre-patch): {before_rpc}")
    logger.info(f"Patched RPC (post-patch): {after_rpc}")
    logger.info(f"PR URL: {pr_url}")
    logger.info("="*70)

    # Step 1: Fetch vulnerable code
    logger.info("Fetching vulnerable code...")
    code_result = asyncio.run(fetch_and_save_vulnerable_code(pr_url, settings.vulnerable_code_dir))
    logger.info(f"Fetched repository at commit {code_result['commit_sha'][:8]}")

    # Step 2: Create shared ToolContext
    tool_context = ToolContext(
        before_rpc=before_rpc,
        after_rpc=after_rpc,
        corpus_dir=str(settings.corpus_dir),
        results_dir=str(settings.logging_path.parent),  # Parent of logs/ = results/
    )

    # Step 3: Initialize model
    # Determine model provider based on model name
    model_provider = None
    model_kwargs = {}

    if settings.llm_model.startswith("gemini") or settings.llm_model.startswith("models/"):
        # Use Google Generative AI (not Vertex AI) for gemini models
        model_provider = "google-genai"
    elif settings.llm_model.startswith("gpt"):
        model_provider = "openai"
    elif settings.llm_model.startswith("claude"):
        model_provider = "anthropic"
    elif settings.llm_model.startswith("glm") or settings.llm_model.startswith("zhipu"):
        # Zhipu AI GLM models (GLM-4, GLM-4-Plus, GLM-4.7, etc.)
        # Use OpenAI-compatible API with custom base_url
        model_provider = "openai"
        model_kwargs = {
            "base_url": "http://localhost:12580/tingly/openai/v1",
            "api_key": os.getenv("ZHIPUAI_API_KEY", ""),
        }
    elif settings.llm_model.startswith("deepseek"):
        model_provider = "deepseek"

    model = init_chat_model(
        model=settings.llm_model,
        temperature=settings.llm_temperature,
        model_provider=model_provider,
        **model_kwargs,
    )

    # Step 5: Use system prompt directly
    system_prompt = MAIN_AGENT_PROMPT

    # Step 6: Create tools for each sub-agent
    observer_tools = create_all_observer_tools(tool_context)
    executor_tools = create_all_executor_tools(tool_context)
    generator_tools = create_all_generator_tools(tool_context)

    # Step 7: Define subagents with their tools
    subagents = [
        {
            "name": "observer_agent",
            "description": "Gather intelligence about blockchain state",
            "system_prompt": OBSERVER_AGENT_PROMPT,
            "tools": observer_tools,
        },
        {
            "name": "executor_agent",
            "description": "Manipulate blockchain state via transactions",
            "system_prompt": get_executor_agent_prompt(tool_context.before_rpc),
            "tools": executor_tools,
        },
        {
            "name": "generator_agent",
            "description": "Generate seeds for the fuzzer",
            "system_prompt": GENERATOR_AGENT_PROMPT,
            "tools": generator_tools,
        },
    ]

    logger.info("Subagents configured:")
    for subagent in subagents:
        logger.info(f"  - {subagent['name']}: {subagent['description']} ({len(subagent['tools'])} tools)")

    # Step 8: Create trajectory capture middleware (optional)
    middleware = []
    if trajectory_logger is not None:
        # Main agent middleware
        trajectory_middleware = ChainDeltaTrajectoryCaptureMiddleware(
            trajectory_logger=trajectory_logger,
            agent_name=None,  # Main agent
            model_name=settings.llm_model,  # Pass model name for handler selection
        )
        middleware.append(trajectory_middleware)

        # Add middleware to each subagent
        for subagent in subagents:
            subagent_middleware = ChainDeltaTrajectoryCaptureMiddleware(
                trajectory_logger=trajectory_logger,
                agent_name=subagent["name"],  # Subagent name
                model_name=settings.llm_model,  # Pass model name for handler selection
            )
            subagent["middleware"] = [subagent_middleware]

        logger.info("Trajectory capture middleware enabled for main agent and all subagents")

    # Step 9: Create agent with filesystem backend restricted to vulnerable code
    # This restricts the main agent's filesystem access to only the vulnerable code directory
    filesystem_backend = FilesystemBackend(
        root_dir=settings.vulnerable_code_dir,
        virtual_mode=True,  # Enables security sandboxing, prevents path traversal
    )

    agent = create_deep_agent(
        model=model,
        system_prompt=system_prompt,
        middleware=middleware,  # Include trajectory capture if enabled
        backend=filesystem_backend,  # Restrict filesystem access to vulnerable code dir
        subagents=subagents,
    )

    logger.info("="*70)
    logger.info("Tools Configuration:")
    logger.info(f"  - Observer tools: {len(observer_tools)} (blockchain state intelligence)")
    logger.info(f"  - Executor tools: {len(executor_tools)} (state manipulation via transactions)")
    logger.info(f"  - Generator tools: {len(generator_tools)} (seed generation)")
    logger.info(f"  - Main agent: Filesystem tools (ls, read_file, glob, grep) sandboxed to vulnerable code directory")
    logger.info("="*70)
    logger.info("ChainDelta Agent created successfully!")

    return agent


__all__ = ["create_chain_delta_agent", "ChainDeltaSettings"]
