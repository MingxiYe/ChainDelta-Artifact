"""Trajectory capture middleware for ChainDelta agent.

Captures all model calls and tool executions for comprehensive trajectory tracking.
Adapted from Vulcan-Beta for ChainDelta's DeepAgents framework.
"""

import time
from typing import Any, Callable, Dict, Protocol, List, runtime_checkable
from collections.abc import Awaitable

from langchain.agents.middleware.types import (
    AgentMiddleware,
    ModelRequest,
    ModelResponse,
)

import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent.parent))

from utils.trajectory_logger import ChainDeltaTrajectoryLogger


@runtime_checkable
class LLMResponseHandler(Protocol):
    """Protocol for LLM-specific response handlers."""

    def extract_reasoning(self, response: ModelResponse) -> str:
        """Extract reasoning text from response."""
        ...

    def extract_token_usage(self, response: ModelResponse) -> Dict[str, int]:
        """Extract token usage from response."""
        ...


class GoogleHandler:
    """Handler for Google Gemini responses."""

    def extract_reasoning(self, response: ModelResponse) -> str:
        """Extract reasoning from Gemini response.

        Gemini returns content as list of dicts with 'type', 'text', and optional 'extras'.
        """
        if hasattr(response, 'result') and isinstance(response.result, list):
            reasoning_parts = []
            for message in response.result:
                if hasattr(message, 'content') and message.content:
                    content = message.content
                    if isinstance(content, list):
                        for block in content:
                            if isinstance(block, dict) and 'text' in block:
                                reasoning_parts.append(block['text'])
                    elif isinstance(content, str):
                        reasoning_parts.append(content)
            return "\n".join(reasoning_parts) if reasoning_parts else ""
        return ""

    def extract_token_usage(self, response: ModelResponse) -> Dict[str, int]:
        """Extract token usage from Gemini response."""
        if hasattr(response, 'result') and isinstance(response.result, list) and len(response.result) > 0:
            last_msg = response.result[-1]
            if hasattr(last_msg, 'usage_metadata') and last_msg.usage_metadata:
                return {
                    "input_tokens": last_msg.usage_metadata.get("input_tokens", 0),
                    "output_tokens": last_msg.usage_metadata.get("output_tokens", 0),
                    "total_tokens": last_msg.usage_metadata.get("total_tokens", 0)
                }
        return {}


class OpenAIHandler:
    """Handler for OpenAI responses."""

    def extract_reasoning(self, response: ModelResponse) -> str:
        """Extract reasoning from OpenAI response.

        OpenAI returns content as plain string or list of text blocks.
        """
        if hasattr(response, 'result') and isinstance(response.result, list):
            reasoning_parts = []
            for message in response.result:
                if hasattr(message, 'content') and message.content:
                    content = message.content
                    if isinstance(content, list):
                        for block in content:
                            if isinstance(block, dict) and 'text' in block:
                                reasoning_parts.append(block['text'])
                            elif isinstance(block, str):
                                reasoning_parts.append(block)
                    elif isinstance(content, str):
                        reasoning_parts.append(content)
            return "\n".join(reasoning_parts) if reasoning_parts else ""
        return ""

    def extract_token_usage(self, response: ModelResponse) -> Dict[str, int]:
        """Extract token usage from OpenAI response."""
        if hasattr(response, 'result') and isinstance(response.result, list) and len(response.result) > 0:
            last_msg = response.result[-1]
            if hasattr(last_msg, 'usage_metadata') and last_msg.usage_metadata:
                return {
                    "input_tokens": last_msg.usage_metadata.get("input_tokens", 0),
                    "output_tokens": last_msg.usage_metadata.get("output_tokens", 0),
                    "total_tokens": last_msg.usage_metadata.get("total_tokens", 0)
                }
        return {}


class AnthropicHandler:
    """Handler for Anthropic Claude responses."""

    def extract_reasoning(self, response: ModelResponse) -> str:
        """Extract reasoning from Claude response.

        Claude returns content as plain string or list of content blocks.
        """
        if hasattr(response, 'result') and isinstance(response.result, list):
            reasoning_parts = []
            for message in response.result:
                if hasattr(message, 'content') and message.content:
                    content = message.content
                    if isinstance(content, list):
                        for block in content:
                            if isinstance(block, dict) and 'text' in block:
                                reasoning_parts.append(block['text'])
                            elif isinstance(block, str):
                                reasoning_parts.append(block)
                    elif isinstance(content, str):
                        reasoning_parts.append(content)
            return "\n".join(reasoning_parts) if reasoning_parts else ""
        return ""

    def extract_token_usage(self, response: ModelResponse) -> Dict[str, int]:
        """Extract token usage from Claude response."""
        if hasattr(response, 'result') and isinstance(response.result, list) and len(response.result) > 0:
            last_msg = response.result[-1]
            if hasattr(last_msg, 'usage_metadata') and last_msg.usage_metadata:
                return {
                    "input_tokens": last_msg.usage_metadata.get("input_tokens", 0),
                    "output_tokens": last_msg.usage_metadata.get("output_tokens", 0),
                    "total_tokens": last_msg.usage_metadata.get("total_tokens", 0)
                }
        return {}


# Default handler fallback
class DefaultHandler:
    """Default handler for unknown LLM providers."""

    def extract_reasoning(self, response: ModelResponse) -> str:
        """Extract reasoning using generic approach."""
        if hasattr(response, 'result') and isinstance(response.result, list):
            reasoning_parts = []
            for message in response.result:
                if hasattr(message, 'content') and message.content:
                    content = message.content
                    if isinstance(content, list):
                        for block in content:
                            if isinstance(block, dict) and 'text' in block:
                                reasoning_parts.append(block['text'])
                            else:
                                reasoning_parts.append(str(block))
                    else:
                        reasoning_parts.append(str(content))
            return "\n".join(reasoning_parts) if reasoning_parts else ""
        return ""

    def extract_token_usage(self, response: ModelResponse) -> Dict[str, int]:
        """Extract token usage using generic approach."""
        if hasattr(response, 'result') and isinstance(response.result, list) and len(response.result) > 0:
            last_msg = response.result[-1]
            if hasattr(last_msg, 'usage_metadata') and last_msg.usage_metadata:
                return {
                    "input_tokens": last_msg.usage_metadata.get("input_tokens", 0),
                    "output_tokens": last_msg.usage_metadata.get("output_tokens", 0),
                    "total_tokens": last_msg.usage_metadata.get("total_tokens", 0)
                }
        return {}


class ChainDeltaTrajectoryCaptureMiddleware(AgentMiddleware):
    """Middleware to capture all operations for trajectory logging.

    Intercepts:
    - Model calls (requests/responses)
    - Reasoning content
    - Tool executions
    - Error conditions
    - Performance metrics
    """

    # Handler mapping for different LLM providers
    HANDLERS = {
        "gemini": GoogleHandler(),
        "gpt": OpenAIHandler(),
        "claude": AnthropicHandler(),
    }

    def __init__(
        self,
        trajectory_logger: ChainDeltaTrajectoryLogger,
        agent_name: str = None,
        model_name: str = "gemini-2.5-pro"
    ):
        """Initialize trajectory capture middleware.

        Args:
            trajectory_logger: The trajectory logger to write events to
            agent_name: Name of the agent (None for main agent, or subagent name like "observer_agent")
            model_name: Model name to determine which handler to use
        """
        super().__init__()
        self.logger = trajectory_logger
        self.agent_name = agent_name
        self.tools = []  # No additional tools, just tracking
        self.handler = self._get_handler(model_name)

    def _get_handler(self, model_name: str) -> LLMResponseHandler:
        """Get the appropriate handler for the model.

        Args:
            model_name: Name of the model (e.g., "gemini-2.5-pro", "gpt-4o", "claude-opus-4")

        Returns:
            Appropriate handler instance
        """
        model_lower = model_name.lower()
        for prefix, handler in self.HANDLERS.items():
            if model_lower.startswith(prefix):
                return handler
        return DefaultHandler()

    def wrap_model_call(self, request: ModelRequest,
                       handler: Callable[[ModelRequest], ModelResponse]) -> ModelResponse:
        """Capture model calls and reasoning.

        Args:
            request: The model request
            handler: The next handler in the chain

        Returns:
            The model response
        """
        start_time = time.time()

        # Start new agent step
        self.logger.start_agent_step(agent_name=self.agent_name)

        try:
            response = handler(request)
            duration_ms = (time.time() - start_time) * 1000

            # Extract reasoning and token usage using provider-specific handler
            reasoning_text = self.handler.extract_reasoning(response)
            token_usage = self.handler.extract_token_usage(response)

            # Log model info
            self.logger.add_model_info(
                input_tokens=token_usage.get("input_tokens", 0),
                output_tokens=token_usage.get("output_tokens", 0),
                duration_ms=duration_ms
            )

            # Log reasoning if present
            if reasoning_text:
                self.logger.add_reasoning(reasoning_text)

            # Complete agent step
            self.logger.complete_agent_step()

            return response

        except Exception as e:
            self.logger.complete_agent_step()
            raise

    async def awrap_model_call(self, request: ModelRequest,
                             handler: Callable[[ModelRequest], Awaitable[ModelResponse]]) -> ModelResponse:
        """Async version of model call capture.

        Args:
            request: The model request
            handler: The async handler

        Returns:
            The model response
        """
        start_time = time.time()

        # Start new agent step
        self.logger.start_agent_step(agent_name=self.agent_name)

        try:
            response = await handler(request)
            duration_ms = (time.time() - start_time) * 1000

            # Extract reasoning and token usage using provider-specific handler
            reasoning_text = self.handler.extract_reasoning(response)
            token_usage = self.handler.extract_token_usage(response)

            # Log model info
            self.logger.add_model_info(
                input_tokens=token_usage.get("input_tokens", 0),
                output_tokens=token_usage.get("output_tokens", 0),
                duration_ms=duration_ms
            )

            # Log reasoning if present
            if reasoning_text:
                self.logger.add_reasoning(reasoning_text)

            # Complete agent step
            self.logger.complete_agent_step()

            return response

        except Exception as e:
            self.logger.complete_agent_step()
            raise

    def wrap_tool_call(self, tool_call: Dict[str, Any],
                      handler: Callable[[Dict[str, Any]], Any]) -> Any:
        """Capture tool execution.

        Args:
            tool_call: The tool call specification
            handler: The tool execution handler

        Returns:
            The tool execution result
        """
        # Extract tool information
        tool_name = tool_call.tool_call.get('name', 'unknown')
        tool_call_id = tool_call.tool_call.get('id', 'unknown')
        args = tool_call.tool_call.get('args', {})

        # Start tool execution
        self.logger.start_tool_call(tool_name, tool_call_id, args)

        try:
            # Execute tool
            result = handler(tool_call)

            # Log completion
            self.logger.complete_tool_call(tool_call_id, result)

            return result

        except Exception as e:
            # Log error
            self.logger.error_tool_call(tool_call_id, str(e))
            raise

    async def awrap_tool_call(self, tool_call: Dict[str, Any],
                            handler: Callable[[Dict[str, Any]], Awaitable[Any]]) -> Any:
        """Async version of tool call capture.

        Args:
            tool_call: The tool call specification
            handler: The async tool execution handler

        Returns:
            The tool execution result
        """
        # Extract tool information
        tool_name = tool_call.tool_call.get('name', 'unknown')
        tool_call_id = tool_call.tool_call.get('id', 'unknown')
        args = tool_call.tool_call.get('args', {})

        # Start tool execution
        self.logger.start_tool_call(tool_name, tool_call_id, args)

        try:
            # Execute tool
            result = await handler(tool_call)

            # Log completion
            self.logger.complete_tool_call(tool_call_id, result)

            return result

        except Exception as e:
            # Log error
            self.logger.error_tool_call(tool_call_id, str(e))
            raise

    @property
    def name(self) -> str:
        """Return middleware name."""
        return "ChainDeltaTrajectoryCaptureMiddleware"
