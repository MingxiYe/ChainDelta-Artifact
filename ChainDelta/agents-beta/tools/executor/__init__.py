"""Executor agent tools - state manipulation via cast.

Each tool is a factory that takes ToolContext and returns a @tool-decorated function.
"""

from .cast import create_cast_tool
from .get_accounts import create_get_accounts_tool
from .get_contract_templates import create_get_contract_templates_tool
from .compile_contract import create_compile_contract_tool
from .flood_rpc import create_flood_rpc_tool


def create_all_executor_tools(ctx):
    """Factory: create all executor tools with shared context.

    Args:
        ctx: ToolContext with before_rpc, after_rpc, chaindelta_interface

    Returns:
        List of all executor tools
    """
    return [
        create_cast_tool(ctx),
        create_get_accounts_tool(ctx),
        create_get_contract_templates_tool(ctx),
        create_compile_contract_tool(ctx),
        create_flood_rpc_tool(ctx),
    ]


__all__ = [
    "create_cast_tool",
    "create_get_accounts_tool",
    "create_get_contract_templates_tool",
    "create_compile_contract_tool",
    "create_flood_rpc_tool",
    "create_all_executor_tools",
]
