"""Forkable SubAgent Middleware - supports context inheritance from parent agent.

Extends DeepAgents' SubAgentMiddleware to support "fork mode" where sub-agents
can inherit the parent agent's full message history instead of starting fresh.
"""

from typing import Any, Callable, Sequence

from langchain.agents.middleware.types import AgentMiddleware
from langchain_core.language_models.chat_models import BaseChatModel
from langchain_core.tools import BaseTool, StructuredTool
from langchain_core.messages import HumanMessage
from langchain.agents.middleware.human_in_the_loop import InterruptOnConfig
from langgraph.prebuilt.tool_node import ToolRuntime
from langgraph.types import Command
from langchain_core.messages.tool import ToolMessage

from deepagents.middleware.subagents import (
    SubAgent,
    CompiledSubAgent,
    TASK_SYSTEM_PROMPT,
    TASK_TOOL_DESCRIPTION,
    DEFAULT_GENERAL_PURPOSE_DESCRIPTION,
    DEFAULT_SUBAGENT_PROMPT,
)
from deepagents import create_agent
from langchain_core.runnables import Runnable


# State keys to exclude when copying parent state to subagent
_EXCLUDED_STATE_KEYS = {'messages', 'structured_response', 'todos'}


class ForkableSubAgent(SubAgent):
    """Extended SubAgent with fork mode support.

    All standard SubAgent fields plus:
    - fork_mode (bool): If True, inherit parent's message history
    """
    fork_mode: bool = False  # New field


def _get_subagents(
    *,
    default_model: str | BaseChatModel,
    default_tools: Sequence[BaseTool | Callable | dict[str, Any]],
    default_middleware: list[AgentMiddleware] | None,
    default_interrupt_on: dict[str, bool | InterruptOnConfig] | None,
    subagents: list[ForkableSubAgent | CompiledSubAgent],
    general_purpose_agent: bool,
) -> tuple[dict[str, Runnable], list[str]]:
    """Compile subagents with fork mode awareness.

    Returns:
        (subagent_graphs, subagent_descriptions)
    """
    subagent_graphs = {}
    subagent_descriptions = []

    # Add general-purpose agent if enabled
    if general_purpose_agent:
        general_purpose = create_agent(
            model=default_model,
            tools=default_tools,
            middleware=default_middleware or [],
            system_prompt=DEFAULT_SUBAGENT_PROMPT,
            interrupt_on=default_interrupt_on,
        )
        subagent_graphs["general_purpose"] = general_purpose
        subagent_descriptions.append(f"- **general_purpose**: {DEFAULT_GENERAL_PURPOSE_DESCRIPTION}")

    # Compile custom subagents
    for subagent_spec in subagents:
        if isinstance(subagent_spec, dict):
            name = subagent_spec["name"]
            description = subagent_spec.get("description", "")
            system_prompt = subagent_spec.get("system_prompt") or subagent_spec.get("prompt")
            tools = subagent_spec.get("tools", default_tools)
            middleware = subagent_spec.get("middleware", default_middleware or [])
            model = subagent_spec.get("model", default_model)
            interrupt_on = subagent_spec.get("interrupt_on", default_interrupt_on)

            # Store fork mode flag in subagent metadata
            fork_mode = subagent_spec.get("fork_mode", False)

            # Create subagent graph
            subagent_graph = create_agent(
                model=model,
                tools=tools,
                middleware=middleware,
                system_prompt=system_prompt,
                interrupt_on=interrupt_on,
            )

            # Store fork mode as graph attribute
            subagent_graph._fork_mode = fork_mode  # type: ignore

            subagent_graphs[name] = subagent_graph
            subagent_descriptions.append(f"- **{name}**: {description}")
        else:
            # Already compiled subagent
            subagent_graphs[subagent_spec.name] = subagent_spec.graph
            subagent_descriptions.append(f"- **{subagent_spec.name}**: {subagent_spec.description}")

    return subagent_graphs, subagent_descriptions


def _create_forkable_task_tool(
    *,
    default_model: str | BaseChatModel,
    default_tools: Sequence[BaseTool | Callable | dict[str, Any]],
    default_middleware: list[AgentMiddleware] | None,
    default_interrupt_on: dict[str, bool | InterruptOnConfig] | None,
    subagents: list[ForkableSubAgent | CompiledSubAgent],
    general_purpose_agent: bool,
    task_description: str | None = None,
) -> BaseTool:
    """Create a task tool with fork mode support.

    Fork mode behavior:
    - If subagent has fork_mode=True, prepend parent's message history
    - Otherwise, use isolated mode (only new query as HumanMessage)
    """
    subagent_graphs, subagent_descriptions = _get_subagents(
        default_model=default_model,
        default_tools=default_tools,
        default_middleware=default_middleware,
        default_interrupt_on=default_interrupt_on,
        subagents=subagents,
        general_purpose_agent=general_purpose_agent,
    )
    subagent_description_str = "\n".join(subagent_descriptions)

    def _return_command_with_state_update(result: dict, tool_call_id: str) -> Command:
        state_update = {k: v for k, v in result.items() if k not in _EXCLUDED_STATE_KEYS}
        message_text = result["messages"][-1].text.rstrip() if result["messages"][-1].text else ""
        return Command(
            update={
                **state_update,
                "messages": [ToolMessage(message_text, tool_call_id=tool_call_id)],
            }
        )

    def _validate_and_prepare_state(subagent_type: str, description: str, runtime: ToolRuntime) -> tuple[Runnable, dict]:
        """Prepare state for invocation - with fork mode support."""
        subagent = subagent_graphs[subagent_type]

        # Create a new state dict to avoid mutating the original
        subagent_state = {k: v for k, v in runtime.state.items() if k not in _EXCLUDED_STATE_KEYS}

        # Check if this subagent has fork mode enabled
        fork_mode = getattr(subagent, '_fork_mode', False)

        if fork_mode:
            # FORK MODE: Inherit parent's full message history + new query
            parent_messages = runtime.state.get("messages", [])
            subagent_state["messages"] = parent_messages + [HumanMessage(content=description)]
        else:
            # ISOLATED MODE: Only new query (default DeepAgents behavior)
            subagent_state["messages"] = [HumanMessage(content=description)]

        return subagent, subagent_state

    # Use custom description if provided
    if task_description is None:
        task_description = TASK_TOOL_DESCRIPTION.format(available_agents=subagent_description_str)
    elif "{available_agents}" in task_description:
        task_description = task_description.format(available_agents=subagent_description_str)

    def task(
        description: str,
        subagent_type: str,
        runtime: ToolRuntime,
    ) -> str | Command:
        if subagent_type not in subagent_graphs:
            allowed_types = ", ".join([f"`{k}`" for k in subagent_graphs])
            return f"We cannot invoke subagent {subagent_type} because it does not exist, the only allowed types are {allowed_types}"
        subagent, subagent_state = _validate_and_prepare_state(subagent_type, description, runtime)
        result = subagent.invoke(subagent_state, runtime.config)
        if not runtime.tool_call_id:
            raise ValueError("Tool call ID is required for subagent invocation")
        return _return_command_with_state_update(result, runtime.tool_call_id)

    async def atask(
        description: str,
        subagent_type: str,
        runtime: ToolRuntime,
    ) -> str | Command:
        if subagent_type not in subagent_graphs:
            allowed_types = ", ".join([f"`{k}`" for k in subagent_graphs])
            return f"We cannot invoke subagent {subagent_type} because it does not exist, the only allowed types are {allowed_types}"
        subagent, subagent_state = _validate_and_prepare_state(subagent_type, description, runtime)
        result = await subagent.ainvoke(subagent_state, runtime.config)
        if not runtime.tool_call_id:
            raise ValueError("Tool call ID is required for subagent invocation")
        return _return_command_with_state_update(result, runtime.tool_call_id)

    return StructuredTool.from_function(
        name="task",
        func=task,
        coroutine=atask,
        description=task_description,
    )


class ForkableSubAgentMiddleware(AgentMiddleware):
    """Middleware that adds forkable subagent support.

    Subagents can be configured with fork_mode=True to inherit
    the parent agent's full conversation history.
    """

    def __init__(
        self,
        *,
        default_model: str | BaseChatModel,
        default_tools: Sequence[BaseTool | Callable | dict[str, Any]] | None = None,
        default_middleware: list[AgentMiddleware] | None = None,
        default_interrupt_on: dict[str, bool | InterruptOnConfig] | None = None,
        subagents: list[ForkableSubAgent | CompiledSubAgent] | None = None,
        system_prompt: str | None = TASK_SYSTEM_PROMPT,
        general_purpose_agent: bool = True,
        task_description: str | None = None,
    ) -> None:
        """Initialize the ForkableSubAgentMiddleware."""
        super().__init__()
        self.system_prompt = system_prompt
        task_tool = _create_forkable_task_tool(
            default_model=default_model,
            default_tools=default_tools or [],
            default_middleware=default_middleware,
            default_interrupt_on=default_interrupt_on,
            subagents=subagents or [],
            general_purpose_agent=general_purpose_agent,
            task_description=task_description,
        )
        self.tools = [task_tool]

    @property
    def name(self) -> str:
        return "ForkableSubAgentMiddleware"
