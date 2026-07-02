"""List seeds in the fuzzer corpus."""

import json
from pathlib import Path
from langchain_core.tools import tool

from ..context import ToolContext


def create_list_seeds_tool(ctx: ToolContext):
    """Factory: create list_seeds tool with shared context."""

    @tool
    def list_seeds(
        method_filter: str = None
    ) -> str:
        """List seeds in the fuzzer hot-reload corpus.

        Shows all seeds stored in the hot-reload directory with their methods and parameters.

        Args:
            method_filter: Optional filter to show only specific method (default: None)

        Returns:
            List of seeds with methods, parameters, and file paths

        Example:
            list_seeds()  # List all seeds in hot_reload
            list_seeds(method_filter="eth_call")  # List only eth_call seeds
        """
        # Get corpus directory
        corpus_path = Path(ctx.corpus_dir) / "hot_reload"

        if not corpus_path.exists():
            return f"❌ Hot-reload corpus directory not found: {corpus_path}"

        # Find all JSON files
        seed_files = list(corpus_path.glob("*.json"))

        if not seed_files:
            return f"📭 Hot-reload corpus is empty\n\nLocation: {corpus_path}"

        # Read and filter seeds
        seeds = []
        for seed_file in seed_files:
            try:
                with open(seed_file) as f:
                    seed = json.load(f)

                method = seed.get("method", "unknown")

                # Apply filter if specified
                if method_filter and method != method_filter:
                    continue

                seeds.append({
                    "file": seed_file.name,
                    "method": method,
                    "params": seed.get("params", []),
                    "id": seed.get("id", 1)
                })
            except Exception:
                # Skip invalid JSON files
                continue

        if not seeds:
            if method_filter:
                return f"📭 No seeds found with method '{method_filter}' in hot-reload corpus"
            return f"📭 No valid seeds found in hot-reload corpus"

        # Format output
        output = f"📂 Hot-reload corpus: {len(seeds)} seeds\n\n"
        output += f"Location: {corpus_path}\n\n"

        # Group by method
        methods = {}
        for seed in seeds:
            method = seed["method"]
            if method not in methods:
                methods[method] = []
            methods[method].append(seed)

        for method, method_seeds in sorted(methods.items()):
            output += f"📋 {method} ({len(method_seeds)} seeds)\n"
            for seed in method_seeds[:3]:  # Show first 3
                params_preview = json.dumps(seed["params"], indent=2)
                if len(params_preview) > 60:
                    params_preview = params_preview[:60] + "..."
                output += f"   - {seed['file']}: {params_preview}\n"

            if len(method_seeds) > 3:
                output += f"   ... and {len(method_seeds) - 3} more\n"

            output += "\n"

        output += f"💡 Fuzzer automatically picks up seeds from hot-reload directory."

        return output

    return list_seeds


__all__ = ["create_list_seeds_tool"]
