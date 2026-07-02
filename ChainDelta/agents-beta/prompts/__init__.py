"""System prompts for ChainDelta agents"""

from .main_agent_prompt import MAIN_AGENT_PROMPT
from .observer_agent_prompt import OBSERVER_AGENT_PROMPT
from .executor_agent_prompt import get_executor_agent_prompt
from .generator_agent_prompt import GENERATOR_AGENT_PROMPT

__all__ = [
    "MAIN_AGENT_PROMPT",
    "OBSERVER_AGENT_PROMPT",
    "get_executor_agent_prompt",
    "GENERATOR_AGENT_PROMPT",
]
