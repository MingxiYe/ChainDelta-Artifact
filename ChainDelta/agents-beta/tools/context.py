"""Shared context for tools - initialized once, shared across all tools."""

from dataclasses import dataclass


@dataclass
class ToolContext:
    """Shared configuration for all ChainDelta tools.

    Tools are created with this context, so RPC endpoints and corpus path are set once
    and shared across all tools - no need for LLM to provide them.

    Attributes:
        before_rpc: VULNERABLE endpoint URL (pre-patch version)
        after_rpc: PATCHED endpoint URL (post-patch version)
        corpus_dir: Path to fuzzer corpus directory for seed storage
        results_dir: Path to results directory for coverage snapshots
    """

    before_rpc: str
    after_rpc: str
    corpus_dir: str
    results_dir: str


__all__ = ["ToolContext"]
