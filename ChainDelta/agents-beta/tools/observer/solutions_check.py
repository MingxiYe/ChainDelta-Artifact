"""Solutions tools for observer agent.

Two tools:
1. list_solutions - Overview of all solutions found by fuzzer
2. check_solution - Detailed inspection of a specific solution
"""

import json
import logging
from pathlib import Path
from typing import Optional

from langchain_core.tools import tool

from tools.context import ToolContext

logger = logging.getLogger(__name__)


def create_list_solutions_tool(ctx: ToolContext):
    """Factory: create list_solutions tool.

    Args:
        ctx: ToolContext with results_dir

    Returns:
        @tool-decorated function
    """

    @tool
    def list_solutions() -> str:
        """List all solutions (bugs) found by the differential fuzzer.

        Returns:
            Overview of solutions including:
            - Total count of solutions
            - Which RPC methods triggered bugs
            - Solution file names and timestamps
            - Latest solution summary
        """
        solutions_dir = Path(ctx.results_dir) / "solutions"

        if not solutions_dir.exists():
            return f"""❌ No solutions directory found at: {solutions_dir}

The fuzzer has not yet found any bugs, or the results directory path is incorrect.
"""

        # Find all solution files
        solution_files = sorted(solutions_dir.glob("solution_*.json"), key=lambda p: p.stat().st_mtime, reverse=True)

        if not solution_files:
            return f"""✅ Solutions directory exists but is empty: {solutions_dir}

The fuzzer is running but hasn't found any bugs yet.
"""

        # Parse solutions to get statistics
        solutions = []
        method_counts = {}
        latest_timestamp = None

        for sol_file in solution_files:
            try:
                with open(sol_file, 'r') as f:
                    sol_data = json.load(f)
                    solutions.append({
                        'file': sol_file.name,
                        'timestamp': sol_data.get('timestamp', 0),
                        'method': sol_data.get('input', {}).get('method', 'unknown'),
                    })

                    # Count by method
                    method = sol_data.get('input', {}).get('method', 'unknown')
                    method_counts[method] = method_counts.get(method, 0) + 1

                    if not latest_timestamp or sol_data.get('timestamp', 0) > latest_timestamp:
                        latest_timestamp = sol_data.get('timestamp', 0)

            except Exception as e:
                logger.warning(f"Failed to parse solution file {sol_file}: {e}")

        total_solutions = len(solutions)

        # Build summary
        summary_lines = [
            f"📊 Solutions Overview",
            f"{'='*70}",
            f"",
            f"Total solutions found: {total_solutions}",
            f"",
        ]

        # Methods that found bugs
        if method_counts:
            summary_lines.extend([
                f"🎯 Methods that triggered bugs:",
            ])
            for method, count in sorted(method_counts.items(), key=lambda x: -x[1]):
                summary_lines.append(f"  - {method}: {count} solution(s)")
            summary_lines.append("")

        # Recent solutions
        summary_lines.extend([
            f"🕁 Recent solutions (most recent first):",
        ])

        for sol in solutions[:10]:  # Show first 10
            summary_lines.append(
                f"  - {sol['file']}: {sol['method']}"
            )

        if len(solutions) > 10:
            summary_lines.append(f"  ... and {len(solutions) - 10} more")

        summary_lines.extend([
            f"",
            f"{'='*70}",
            f"",
            f"💡 Use check_solution(file_name) to inspect a specific solution in detail.",
            f"",
        ])

        if total_solutions > 0:
            summary_lines.extend([
                f"✅ SUCCESS: The fuzzer has found bugs!",
                f"",
                f"Next steps:",
                f"1. Use check_solution() to inspect examples",
                f"2. Analyze which patterns triggered bugs",
                f"3. Generate more seeds targeting successful methods/parameters",
            ])
        else:
            summary_lines.extend([
                f"⏳ No bugs found yet.",
                f"",
                f"Consider:",
                f"1. Checking if seeds are being generated (ls corpus/hot_reload/)",
                f"2. Testing seeds manually with cast tool",
                f"3. Adjusting seed generation strategy",
            ])

        return "\n".join(summary_lines)

    return list_solutions


def create_check_solution_tool(ctx: ToolContext):
    """Factory: create check_solution tool.

    Args:
        ctx: ToolContext with results_dir

    Returns:
        @tool-decorated function
    """

    @tool
    def check_solution(file_name: str) -> str:
        """Inspect a specific solution file in detail.

        Shows the complete input that triggered the bug and the differential
        responses between vulnerable and patched versions.

        Args:
            file_name: Solution file name (e.g., "solution_1767016280138.json")
                      Use "latest" for the most recent solution

        Returns:
            Detailed information about the solution including:
            - Full RPC request that triggered the bug
            - Vulnerable version response
            - Patched version response
            - Analysis of the difference
        """
        solutions_dir = Path(ctx.results_dir) / "solutions"

        if not solutions_dir.exists():
            return f"❌ Solutions directory not found: {solutions_dir}"

        # Find the requested file
        if file_name == "latest":
            # Get most recent solution
            solution_files = sorted(solutions_dir.glob("solution_*.json"),
                                   key=lambda p: p.stat().st_mtime, reverse=True)
            if not solution_files:
                return "❌ No solution files found"
            sol_file = solution_files[0]
        else:
            # Use specified file name
            sol_file = solutions_dir / file_name
            if not sol_file.exists():
                # Try adding .json if missing
                sol_file = solutions_dir / f"{file_name}.json"
                if not sol_file.exists():
                    return f"❌ Solution file not found: {file_name}"

        # Parse solution
        try:
            with open(sol_file, 'r') as f:
                sol_data = json.load(f)
        except Exception as e:
            return f"❌ Failed to parse solution file: {e}"

        input_data = sol_data.get('input', {})
        response_before = sol_data.get('response_before', {})
        response_after = sol_data.get('response_after', {})
        timestamp = sol_data.get('timestamp', 0)

        # Build detailed output
        details_lines = [
            f"🔍 Solution Details: {sol_file.name}",
            f"{'='*70}",
            f"",
            f"Timestamp: {timestamp}",
            f"",
            f"📤 RPC Request (triggered the bug):",
            f"{'-'*70}",
            f"",
            f"Method: {input_data.get('method', 'unknown')}",
            f"",
        ]

        # Parameters
        params = input_data.get('params', [])
        if params:
            details_lines.append("Parameters:")
            for i, param in enumerate(params, 1):
                details_lines.append(f"  {i}. {json.dumps(param, indent=4)}")

        details_lines.extend([
            f"",
            f"",
            f"📥 Differential Responses:",
            f"{'='*70}",
            f"",
        ])

        # Vulnerable response
        details_lines.extend([
            f"Vulnerable Version (before patch):",
            f"{'-'*70}",
            f"{json.dumps(response_before, indent=2)}",
            f"",
        ])

        # Patched response
        details_lines.extend([
            f"Patched Version (after patch):",
            f"{'-'*70}",
            f"{json.dumps(response_after, indent=2)}",
            f"",
        ])

        # Analysis
        details_lines.extend([
            f"{'='*70}",
            f"📊 Analysis:",
            f"",
        ])

        # Check if responses are different
        if response_before != response_after:
            details_lines.append("✅ DIFFERENT: The vulnerability was successfully triggered!")
            details_lines.append("")
            details_lines.append("The fuzzer detected differential behavior between versions.")

            # Check for specific patterns
            before_str = json.dumps(response_before)
            after_str = json.dumps(response_after)

            if "error" in before_str.lower() or "error" in after_str.lower():
                details_lines.append("")
                details_lines.append("Error pattern detected - one version returned an error.")

            # Check for transaction not found vs indexing in progress pattern
            if "transaction not found" in before_str and "indexing" in after_str.lower():
                details_lines.append("")
                details_lines.append("Pattern: Pre-patch returns 'not found', post-patch returns 'indexing in progress'.")
                details_lines.append("This indicates a race condition or async behavior difference.")

        else:
            details_lines.append("⚠️ SAME: Both versions returned the same response.")
            details_lines.append("")
            details_lines.append("This might indicate a false positive or the responses are")

        details_lines.extend([
            f"",
            f"{'='*70}",
            f"",
            f"💡 Next steps:",
            f"1. Analyze the input parameters that triggered this bug",
            f"2. Generate MORE seeds with similar parameters",
            f"3. Vary parameters around the successful input (boundary values)",
            f"4. Test related methods that might have the same vulnerability",
        ])

        return "\n".join(details_lines)

    return check_solution
