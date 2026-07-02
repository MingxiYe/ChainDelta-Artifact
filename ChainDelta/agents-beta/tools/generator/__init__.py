"""Generator agent tools - seed creation and management.

Each tool is a factory that takes ToolContext and returns a @tool-decorated function.
"""

from .save_seed import create_save_seed_tool
from .list_seeds import create_list_seeds_tool


def create_all_generator_tools(ctx):
    """Factory: create all generator tools with shared context.

    Args:
        ctx: ToolContext with before_rpc, after_rpc, chaindelta_interface

    Returns:
        List of all generator tools
    """
    return [
        create_save_seed_tool(ctx),
        create_list_seeds_tool(ctx),
    ]


__all__ = [
    "create_save_seed_tool",
    "create_list_seeds_tool",
    "create_all_generator_tools",
]
