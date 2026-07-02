"""
Iteration Controller for continuous multi-iteration agent execution.

Leverages DeepAgents' built-in features:
- TodoListMiddleware: Automatic todo management
- SummarizationMiddleware: Automatic context compression
- recursion_limit: 1000: Long-running execution
"""

import logging
import threading
import time
from typing import Any, Optional

logger = logging.getLogger(__name__)


class IterationController:
    """Controls continuous multi-iteration agent execution.

    The agent runs in continuous iterations:
    1. Invoke agent with task
    2. Agent calls subagents (observe/execute/generate)
    3. Agent updates todos via write_todos tool
    4. Extract todos from result
    5. Continue with next iteration

    DeepAgents handles context compression automatically via SummarizationMiddleware.
    """

    def __init__(self, agent, trajectory_logger=None, shutdown_event=None):
        """Initialize iteration controller.

        Args:
            agent: Compiled deepagent from create_deep_agent()
            trajectory_logger: Optional ChainDeltaTrajectoryLogger for iteration tracking
            shutdown_event: Optional threading.Event for graceful shutdown signal
        """
        self.agent = agent
        self.trajectory_logger = trajectory_logger
        self.shutdown_event = shutdown_event or threading.Event()
        self.iteration = 0
        self.current_todos = []
        self.summaries = []

    def run_iterations(
        self,
        initial_task: str,
        max_iterations: Optional[int] = None,
        max_time_seconds: Optional[float] = None
    ) -> dict:
        """Run agent in continuous loop.

        Args:
            initial_task: Initial user query (patch analysis task)
            max_iterations: Maximum iterations to run (None = unlimited)
            max_time_seconds: Maximum runtime in seconds (None = unlimited)

        Returns:
            Dict with iteration stats:
                - iterations: Total iterations completed
                - duration_seconds: Total runtime
                - final_todos: Final todo list
        """
        start_time = time.time()

        # Initial messages
        messages = [{"role": "user", "content": initial_task}]

        logger.info("="*70)
        logger.info("Starting Continuous Iteration Loop")
        logger.info("="*70)
        logger.info(f"Max iterations: {max_iterations or 'unlimited'}")
        logger.info(f"Max time: {max_time_seconds or 'unlimited'} seconds")
        logger.info("Press Ctrl+C to stop")
        logger.info("="*70)

        try:
            while True:
                # Check limits
                if max_iterations and self.iteration >= max_iterations:
                    logger.info(f"Reached max iterations ({max_iterations})")
                    break

                if max_time_seconds and (time.time() - start_time) >= max_time_seconds:
                    logger.info(f"Reached max time ({max_time_seconds}s)")
                    break

                # Check for shutdown signal
                if self.shutdown_event.is_set():
                    logger.info("Shutdown signal received, stopping iteration loop")
                    break

                # Run iteration
                self.iteration += 1
                self._run_iteration(messages)

        except KeyboardInterrupt:
            logger.info(f"\nInterrupted by user after {self.iteration} iterations")

        duration = time.time() - start_time

        logger.info("="*70)
        logger.info("Iteration Loop Complete")
        logger.info(f"Total iterations: {self.iteration}")
        logger.info(f"Total duration: {duration:.2f}s")
        logger.info("="*70)

        return {
            "iterations": self.iteration,
            "duration_seconds": duration,
            "final_todos": self.current_todos,
        }

    def _run_iteration(self, messages: list[dict]) -> None:
        """Run a single iteration.

        Args:
            messages: Current message history (will be updated for next iteration)
        """
        logger.info("")
        logger.info("="*70)
        logger.info(f"Iteration {self.iteration}")
        logger.info("="*70)

        # Add continuation prompt if not first iteration
        if self.iteration > 1:
            continuation = self._create_continuation_prompt()
            messages.append({"role": "user", "content": continuation})
            logger.info(f"Continuation: Continue exploring new testing angles")

        # Invoke agent
        logger.info(f"Invoking agent with {len(messages)} messages...")
        result = self.agent.invoke({"messages": messages})

        # Extract iteration data
        iteration_data = self._extract_iteration_data(result)

        # Log iteration
        if self.trajectory_logger:
            self._log_iteration(iteration_data)

        # Log summary
        logger.info("")
        logger.info(f"Iteration {self.iteration} Summary:")
        logger.info(f"  Objectives: {len(iteration_data['todos'])} todos")
        logger.info(f"  Summary length: {len(iteration_data['summary'])} chars")

        if iteration_data['todos']:
            logger.info("  Current todos:")
            for i, todo in enumerate(iteration_data['todos'], 1):
                status = todo.get('status', 'pending')
                content = todo.get('content', 'Unknown')
                logger.info(f"    [{status}] {content}")

        # Update messages for next iteration
        # DeepAgents' SummarizationMiddleware will handle compression automatically
        # We just append the result's messages
        result_messages = result.get("messages", messages)
        messages[:] = result_messages

    def _extract_iteration_data(self, result: dict) -> dict:
        """Extract todos and summary from agent result.

        Args:
            result: Agent invocation result

        Returns:
            Dict with 'todos' and 'summary'
        """
        # Extract todos from write_todos tool calls
        todos = self._extract_todos(result)
        if todos:
            self.current_todos = todos

        # Extract summary from agent's final output
        summary = self._extract_summary(result)
        self.summaries.append(summary)

        return {
            "todos": self.current_todos,
            "summary": summary
        }

    def _extract_todos(self, result: dict) -> list:
        """Find last write_todos tool call in result.

        Args:
            result: Agent invocation result

        Returns:
            List of todo dicts or None
        """
        messages = result.get("messages", [])

        for msg in reversed(messages):
            # Check for tool_calls attribute (various formats)
            tool_calls = None

            if hasattr(msg, 'tool_calls'):
                tool_calls = msg.tool_calls
            elif isinstance(msg, dict) and 'tool_calls' in msg:
                tool_calls = msg['tool_calls']

            if tool_calls:
                for tool_call in tool_calls:
                    # Handle both dict and object formats
                    if isinstance(tool_call, dict):
                        if tool_call.get('name') == 'write_todos':
                            return tool_call.get('args', {}).get('todos', [])
                    elif hasattr(tool_call, 'name'):
                        if tool_call.name == 'write_todos':
                            return tool_call.args.get('todos', [])

        return None

    def _extract_summary(self, result: dict) -> str:
        """Extract agent's final output as summary.

        Args:
            result: Agent invocation result

        Returns:
            Summary string
        """
        # Try output field first
        output = result.get("output")
        if output:
            return str(output)

        # Fallback: get last assistant message
        messages = result.get("messages", [])
        for msg in reversed(messages):
            if hasattr(msg, 'content'):
                if isinstance(msg.content, str):
                    return msg.content
                elif isinstance(msg.content, list) and msg.content:
                    # Handle content blocks
                    for block in msg.content:
                        if isinstance(block, dict) and 'text' in block:
                            return block['text']
            elif isinstance(msg, dict):
                content = msg.get('content')
                if content:
                    return str(content)

        return "No summary available"

    def _create_continuation_prompt(self) -> str:
        """Create continuation prompt for next iteration.

        Returns:
            Continuation prompt string
        """
        return f"""Continue to Iteration {self.iteration}.

**CRITICAL**: Before planning new strategies, first VERIFY if the previous iteration worked.

## Step 1: Verify Previous Results

Use observer_agent to check:

1. **Seed Creation**: Did previous seeds get created?
   - Check corpus/hot_reload/ directory for new seed files
   - Count how many seeds were generated

2. **Vulnerability Triggered**: Did the fuzzer find the bug?
   - Check results/logs/differential_*.log for findings
   - Look for response differences between vulnerable/patched versions

3. **Self-Verification**: Can you trigger the bug yourself?
   - Use observer_agent to test your generated seeds manually
   - Call the RPC methods with your seed parameters
   - Compare responses between endpoints

## Step 2: Diagnose and Decide

Based on verification:

**IF PREVIOUS ROUND SUCCESSFUL** (bugs found or seeds working):
- Build on the successful approach
- Vary parameters to explore edge cases
- Test boundary conditions
- Add complexity incrementally

**IF PREVIOUS ROUND FAILED** (no bugs, seeds not working, or deployment issues):
- Diagnose the root cause:
  * Contract deployment failed? → Redeploy with fixes
  * Seeds not triggering bug? → Adjust parameters, try different methods
  * Wrong vulnerability understanding? → Re-analyze the patch
  * Missing conditions? → Create additional blockchain state
- Address the specific limitation in this iteration

## Step 3: Execute and Document

1. Observer: Verify previous results + understand current state
2. Executor: Fix issues or build on success
3. Generator: Create/improve seeds
4. Update todos: Reflect what you found and what's next

Focus on **feedback-driven iteration** rather than blind exploration.
"""

    def _log_iteration(self, iteration_data: dict) -> None:
        """Log iteration to trajectory logger.

        Args:
            iteration_data: Dict with todos and summary
        """
        if self.trajectory_logger and hasattr(self.trajectory_logger, 'log_iteration'):
            self.trajectory_logger.log_iteration(
                self.iteration,
                iteration_data['todos'],
                iteration_data['summary']
            )
