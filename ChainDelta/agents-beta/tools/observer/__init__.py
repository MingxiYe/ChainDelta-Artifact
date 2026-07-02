"""Observer agent tools - read-only intelligence gathering.

Each tool is a factory that takes ToolContext and returns a @tool-decorated function.
"""

from .cast import create_cast_tool
from .coverage_analysis import create_coverage_analysis_tool
from .solutions_check import create_list_solutions_tool, create_check_solution_tool


def create_all_observer_tools(ctx):
    """Factory: create all observer tools with shared context.

    Args:
        ctx: ToolContext with before_rpc, after_rpc, chaindelta_interface

    Returns:
        List of all observer tools
    """
    return [
        create_cast_tool(ctx),
        create_coverage_analysis_tool(ctx),
        create_list_solutions_tool(ctx),
        create_check_solution_tool(ctx),
    ]


__all__ = [
    "create_cast_tool",
    "create_coverage_analysis_tool",
    "create_list_solutions_tool",
    "create_check_solution_tool",
    "create_all_observer_tools",
]
