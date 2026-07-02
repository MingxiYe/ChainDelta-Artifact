"""Save seeds to the fuzzer corpus for hot reload."""

import json
import hashlib
import uuid
from datetime import datetime
from pathlib import Path
from typing import List, Dict, Any, Annotated
from langchain_core.tools import tool

from ..context import ToolContext


def create_save_seed_tool(ctx: ToolContext):
    """Factory: create save_seed tool with shared context."""

    @tool
    def save_seed(
        method: str,
        params: str = "[]"
    ) -> str:
        """Save a seed to the fuzzer hot-reload corpus.

        Creates a JSON-RPC seed and saves it to the hot-reload directory.
        Fuzzer automatically picks up seeds from hot-reload for testing.

        Performs format validation and duplicate checking before saving.

        Args:
            method: RPC method name (e.g., "eth_call", "debug_traceTransaction")
            params: Parameters for the RPC method as a JSON array string (default: "[]")

        Returns:
            Storage confirmation with seed details and file path

        Example:
            save_seed(
                method="eth_call",
                params='[{"to": "0x742d35Cc6634C0532925a3b844Bc9e7595f0bEb", "data": "0x..."}, "latest"]'
            )
        """
        # Parse params from JSON string
        try:
            parsed_params = json.loads(params)
        except json.JSONDecodeError as e:
            return f"❌ Invalid JSON in params: {params}\nError: {e}"

        # Ensure params is a list
        if not isinstance(parsed_params, list):
            return f"❌ Params must be a JSON array, got: {type(parsed_params).__name__}"

        # Format validation
        validation = _validate_rpc_format(method, parsed_params)
        if not validation["valid"]:
            return f"❌ Invalid RPC format: {validation['error']}"

        # Get corpus directory
        corpus_path = Path(ctx.corpus_dir) / "hot_reload"
        corpus_path.mkdir(parents=True, exist_ok=True)

        # Check for duplicates
        seed_hash = _hash_seed(method, parsed_params)
        existing_file = _find_duplicate(corpus_path, seed_hash)
        if existing_file:
            return f"⚠️ Duplicate seed not saved\n\nMethod: {method}\nAlready exists in: {existing_file.name}"

        # Create seed in JSON-RPC format
        seed = {
            "jsonrpc": "2.0",
            "method": method,
            "params": parsed_params,
            "id": 1
        }

        # Generate unique filename
        seed_id = str(uuid.uuid4())[:8]
        filename = f"{method}_{seed_id}.json"
        file_path = corpus_path / filename

        # Save seed to file
        with open(file_path, 'w') as f:
            json.dump(seed, f, indent=2)

        # Format response
        output = f"✅ Seed saved to corpus\n\n"
        output += f"File: {file_path}\n"
        output += f"Method: {method}\n"
        output += f"Parameters: {json.dumps(parsed_params, indent=2)[:100]}...\n\n"
        output += f"Fuzzer will pick up this seed automatically via hot-reload."

        return output

    def _validate_rpc_format(method: str, params: list) -> dict:
        """Validate RPC format."""
        # Method must be non-empty string
        if not method or not isinstance(method, str):
            return {"valid": False, "error": "Method must be a non-empty string"}

        # Method should follow naming convention (lowercase with underscores)
        # Common prefixes: eth_, debug_, net_, web3_, txpool_, admin_
        valid_prefixes = ("eth_", "debug_", "net_", "web3_", "txpool_", "admin_")
        if not (method.startswith(valid_prefixes) or method in ["evm_snapshot", "evm_revert", "evm_increaseTime", "evm_mine"]):
            # Still allow it, just a warning
            pass

        # Params must be a list
        if not isinstance(params, list):
            return {"valid": False, "error": "Params must be a list"}

        return {"valid": True}

    def _hash_seed(method: str, params: list) -> str:
        """Create hash of seed for deduplication."""
        seed_str = json.dumps({
            "method": method,
            "params": params
        }, sort_keys=True)
        return hashlib.md5(seed_str.encode()).hexdigest()

    def _find_duplicate(corpus_path: Path, seed_hash: str) -> Path | None:
        """Check if seed already exists in corpus."""
        if not corpus_path.exists():
            return None

        for seed_file in corpus_path.glob("*.json"):
            try:
                with open(seed_file) as f:
                    seed = json.load(f)

                existing_hash = _hash_seed(seed.get("method", ""), seed.get("params", []))
                if existing_hash == seed_hash:
                    return seed_file
            except Exception:
                continue

        return None

    return save_seed


__all__ = ["create_save_seed_tool"]
