"""Analyze code coverage differences between targets."""

import json
from datetime import datetime
from pathlib import Path
from langchain_core.tools import tool

from ..context import ToolContext


def create_coverage_analysis_tool(ctx: ToolContext):
    """Factory: create coverage_analysis tool with shared context."""

    @tool
    def coverage_analysis() -> str:
        """Analyze code coverage differences between VULNERABLE and PATCHED targets.

        Reads the coverage snapshot file written by the running fuzzer and displays:
        - Overall coverage statistics for both targets
        - Call trace coverage details (per-function, per-block)
        - Differential coverage (differences between targets)

        Returns:
            Formatted coverage analysis results
        """
        snapshot_path = Path(ctx.results_dir) / "coverage_snapshot.json"

        if not snapshot_path.exists():
            return """## Coverage Analysis

**Status**: No coverage snapshot found

The fuzzer has not yet written a coverage snapshot. This could mean:
- Fuzzer is not running
- Fuzzer hasn't reached its first snapshot interval
- Results directory path is incorrect

Once the fuzzer writes a snapshot, this tool will show:
- Overall coverage statistics (functions/blocks covered per target)
- Call trace coverage (which target functions have been hit)
- Differential coverage (where VULNERABLE and PATCHED behave differently)
"""

        try:
            with open(snapshot_path) as f:
                data = json.load(f)
        except json.JSONDecodeError as e:
            return f"**Error**: Failed to parse coverage snapshot: {e}"

        # Format the output
        output = "## Coverage Analysis\n\n"

        # Fuzzer stats
        if "fuzzer_stats" in data:
            stats = data["fuzzer_stats"]
            output += "### Fuzzer Stats\n\n"
            output += f"- Executions: {stats.get('executions', 'N/A'):,}\n"
            output += f"- Corpus Size: {stats.get('corpus_size', 'N/A'):,}\n"
            output += f"- Runtime: {stats.get('runtime_seconds', 'N/A')}s\n\n"

        # Overall coverage
        if "overall_coverage" in data:
            overall = data["overall_coverage"]
            output += "### Overall Coverage\n\n"
            output += "| Target | Functions | Blocks |\n"
            output += "|--------|-----------|--------|\n"

            vuln = overall.get("vulnerable", {})
            patch = overall.get("patched", {})
            output += f"| VULNERABLE | {vuln.get('functions', 0):,} | {vuln.get('blocks', 0):,} |\n"
            output += f"| PATCHED | {patch.get('functions', 0):,} | {patch.get('blocks', 0):,} |\n\n"

        # Call trace coverage (full details)
        if "call_trace" in data:
            ct = data["call_trace"]
            output += "### Call Trace Coverage\n\n"
            output += f"Total functions in trace: {ct.get('total_functions', 0)}\n\n"

            # VULNERABLE coverage
            vuln_funcs = ct.get("covered_vulnerable", [])
            if vuln_funcs:
                output += "**VULNERABLE** ({} covered):\n\n".format(len(vuln_funcs))
                for func in vuln_funcs[:]:  # Show first all
                    name = func.get("function", "unknown")
                    blocks = func.get("blocks_covered", [])
                    pct = func.get("coverage_percent", 0)
                    output += f"- `{name}`: {len(blocks)}/{func.get('total_blocks', '?')} blocks ({pct:.1f}%)\n"
                # if len(vuln_funcs) > 10:
                #     output += f"... and {len(vuln_funcs) - 10} more\n"

            # PATCHED coverage
            patch_funcs = ct.get("covered_patched", [])
            if patch_funcs:
                output += "\n**PATCHED** ({} covered):\n\n".format(len(patch_funcs))
                for func in patch_funcs[:]:
                    name = func.get("function", "unknown")
                    blocks = func.get("blocks_covered", [])
                    pct = func.get("coverage_percent", 0)
                    output += f"- `{name}`: {len(blocks)}/{func.get('total_blocks', '?')} blocks ({pct:.1f}%)\n"
                # if len(patch_funcs) > 10:
                #     output += f"... and {len(patch_funcs) - 10} more\n"

            # Progress summary
            if "progress_percent" in ct:
                output += f"\n**Progress**: {ct['progress_percent']:.1f}% of call trace covered\n\n"

        # Differential coverage
        if "differential" in data:
            diff = data["differential"]
            output += "### Differential Coverage (Differences)\n\n"

            diff_funcs = diff.get("different_functions", [])
            if diff_funcs:
                output += "**Functions with different coverage**:\n"
                for func in diff_funcs[:]:
                    output += f"- `{func}`\n"
                # if len(diff_funcs) > 5:
                #     output += f"... and {len(diff_funcs) - 5} more\n"
            else:
                output += "**Functions with different coverage**: None\n"

            # diff_blocks = diff.get("different_blocks", [])
            # if diff_blocks:
            #     output += f"\n**Blocks with different coverage**: {len(diff_blocks)} blocks\n"
            #     output += f"Block IDs: {diff_blocks[:10]}"
            #     if len(diff_blocks) > 10:
            #         output += f" ... and {len(diff_blocks) - 10} more"

            # if "similarity" in diff:
            #     output += f"\n\n**Coverage Similarity**: {diff['similarity'] * 100:.2f}%\n\n"

        return output

    return coverage_analysis


__all__ = ["create_coverage_analysis_tool"]
