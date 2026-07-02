"""ChainDelta trajectory logger - stores agent execution details for analysis.

Adapted from Vulcan-Beta for ChainDelta's differential fuzzing pipeline.
"""

import json
import logging
import os
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, Optional

from rich.console import Console


def unescape_string(s: str) -> str:
    """Unescape common escape sequences in a string.

    Converts literal escape sequences like \\n, \\t, \\r to actual
    newline, tab, and carriage return characters.

    Args:
        s: String with potential escape sequences

    Returns:
        String with escape sequences converted to actual characters
    """
    if '\\n' in s or '\\t' in s or '\\r' in s:
        try:
            return s.encode('utf-8').decode('unicode_escape')
        except (UnicodeDecodeError, UnicodeEncodeError):
            return s.replace('\\n', '\n').replace('\\t', '\t').replace('\\r', '\r')
    return s


def make_json_serializable(obj: Any) -> Any:
    """Convert object to JSON-serializable format.

    Args:
        obj: Object to convert

    Returns:
        JSON-serializable version of the object
    """
    try:
        json.dumps(obj)
        return obj
    except (TypeError, ValueError):
        return str(obj)


class ChainDeltaTrajectoryLogger:
    """Trajectory logger for ChainDelta agent with Rich console output."""

    def __init__(self, analysis_id: str, log_dir: Path,
                 target_info: Optional[Dict[str, Any]] = None,
                 console_verbose: bool = True):
        """Initialize trajectory logger.

        Args:
            analysis_id: Unique identifier for this analysis session
            log_dir: Directory to save trajectory files (e.g., results/logs/)
            target_info: Information about the fuzzing target (PR URL, RPC endpoints, etc.)
            console_verbose: If False, suppress real-time console output (still saves to JSON)
        """
        self.analysis_id = analysis_id
        self.log_dir = log_dir
        self.target_info = target_info or {}
        self.console_verbose = console_verbose

        # Trajectory data structure
        self.steps: List[Dict[str, Any]] = []
        self.current_step: Optional[Dict[str, Any]] = None

        # Iteration tracking (for multi-iteration loops)
        self.iterations: List[Dict[str, Any]] = []
        self.current_iteration: Optional[int] = None

        # Timing
        self.start_time = datetime.now(timezone.utc)

        # Rich console for colored output
        if self.console_verbose and not os.environ.get('NO_COLOR'):
            self.console = Console(stderr=True, force_terminal=True)
        else:
            self.console = None

        # Fallback logger
        self.logger = logging.getLogger(f"chaindelta.{self.analysis_id}")
        self.logger.setLevel(logging.INFO)
        if self.console_verbose and not self.console:
            handler = logging.StreamHandler()
            handler.setFormatter(logging.Formatter('%(message)s'))
            self.logger.addHandler(handler)

        log_dir.mkdir(parents=True, exist_ok=True)

    # === User Steps ===

    def start_user_step(self, message: str):
        """Start a new user step.

        Args:
            message: User's instruction/message
        """
        step = {
            "step_id": len(self.steps) + 1,
            "timestamp": datetime.now(timezone.utc).isoformat(),
            "type": "user",
            "message": message
        }
        self.steps.append(step)
        self.current_step = step

        if self.console:
            self.console.print()
            self.console.print(f"{'='*70}", style="dim")
            self.console.print(f"[Step {step['step_id']}] [bold blue]USER[/bold blue]: {message}")
            self.console.print(f"{'='*70}", style="dim")
        elif self.console_verbose:
            self.logger.info(f"\n{'='*70}")
            self.logger.info(f"[Step {step['step_id']}] USER: {message}")
            self.logger.info(f"{'='*70}")

    # === Agent Steps ===

    def start_agent_step(self, message: Optional[str] = None, agent_name: Optional[str] = None):
        """Start a new agent step.

        Args:
            message: Agent's response message
            agent_name: Name of the agent (None for main agent, or subagent name like "observer_agent")
        """
        step = {
            "step_id": len(self.steps) + 1,
            "timestamp": datetime.now(timezone.utc).isoformat(),
            "type": "agent",
            "agent_name": agent_name,
            "message": message,
            "reasoning": None,
            "model_info": {},
            "tool_calls": [],
            "step_duration_ms": None,
            "_start_time": time.time()
        }
        self.steps.append(step)
        self.current_step = step

        if self.console:
            if agent_name:
                self.console.print(f"\n[Step {step['step_id']}] [bold cyan]SUB-AGENT[/bold cyan] ([yellow]{agent_name}[/yellow]):")
            else:
                self.console.print(f"\n[Step {step['step_id']}] [bold green]MAIN AGENT[/bold green]:")

            if message:
                self.console.print(f"  {message}")
        elif self.console_verbose:
            if agent_name:
                self.logger.info(f"\n[Step {step['step_id']}] SUB-AGENT ({agent_name}):")
            else:
                self.logger.info(f"\n[Step {step['step_id']}] MAIN AGENT:")

            if message:
                self.logger.info(f"  {message}")

    def add_reasoning(self, reasoning: str):
        """Add reasoning to current agent step.

        Args:
            reasoning: The reasoning content
        """
        if self.current_step and self.current_step["type"] == "agent":
            self.current_step["reasoning"] = reasoning
            if self.console:
                self.console.print(f"  [[bold magenta]REASONING[/bold magenta]] {reasoning}")
            elif self.console_verbose:
                self.logger.info(f"  [REASONING] {reasoning}")

    def add_model_info(self, input_tokens: int, output_tokens: int, duration_ms: float):
        """Add model info to current agent step.

        Args:
            input_tokens: Number of input tokens
            output_tokens: Number of output tokens
            duration_ms: Model call duration in milliseconds
        """
        if self.current_step and self.current_step["type"] == "agent":
            self.current_step["model_info"] = {
                "input_tokens": input_tokens,
                "output_tokens": output_tokens,
                "duration_ms": duration_ms
            }
            if self.console:
                self.console.print(f"  [[bold yellow]TOKENS[/bold yellow]] {input_tokens} → {output_tokens} tokens ([dim]{duration_ms:.0f}ms[/dim])")
            elif self.console_verbose:
                self.logger.info(f"  [TOKENS] {input_tokens} → {output_tokens} tokens ({duration_ms:.0f}ms)")

    def complete_agent_step(self):
        """Mark current agent step as complete."""
        if self.current_step and self.current_step["type"] == "agent":
            self.current_step["step_duration_ms"] = \
                (time.time() - self.current_step["_start_time"]) * 1000
            del self.current_step["_start_time"]
            if self.console:
                self.console.print(f"  [[bold blue]STEP TIME[/bold blue]] {self.current_step['step_duration_ms']:.0f}ms")
            elif self.console_verbose:
                self.logger.info(f"  [STEP TIME] {self.current_step['step_duration_ms']:.0f}ms")

    # === Tool Calls ===

    def start_tool_call(self, tool_name: str, tool_call_id: str, args: Dict[str, Any]):
        """Start a tool execution.

        Args:
            tool_name: Name of the tool
            tool_call_id: Unique identifier for this tool call
            args: Arguments passed to the tool
        """
        if not self.current_step or self.current_step["type"] != "agent":
            return

        tool_call = {
            "tool_call_id": tool_call_id,
            "tool_name": tool_name,
            "args": make_json_serializable(args),
            "result": None,
            "error": None,
            "duration_ms": None,
            "_start_time": time.time()
        }
        self.current_step["tool_calls"].append(tool_call)

        if self.console:
            # Format args for display
            args_str = ""
            if args:
                arg_parts = []
                for key, val in args.items():
                    if isinstance(val, str):
                        if key in ['path', 'file_path', 'rpc_method', 'contract_address']:
                            arg_parts.append(f"[cyan]{str(val)}[/cyan]")
                        else:
                            arg_parts.append(f"[dim]{key}=[/dim]{val}")
                    else:
                        val_str = repr(val)
                        arg_parts.append(f"[dim]{key}=[/dim]{val_str}")
                args_str = " " + " ".join(arg_parts) if arg_parts else ""

            self.console.print(f"  [[bold red]TOOL[/bold red]] {tool_name}{args_str}")
        elif self.console_verbose:
            args_str = ""
            if args:
                arg_parts = []
                for key, val in args.items():
                    if isinstance(val, str):
                        if key in ['path', 'file_path', 'rpc_method', 'contract_address']:
                            arg_parts.append(str(val))
                        else:
                            arg_parts.append(f"{key}={val}")
                    else:
                        val_str = repr(val)
                        arg_parts.append(f"{key}={val_str}")
                args_str = " " + " ".join(arg_parts) if arg_parts else ""

            self.logger.info(f"  [TOOL] {tool_name}{args_str}")

    def complete_tool_call(self, tool_call_id: str, result: Any):
        """Complete a tool execution.

        Args:
            tool_call_id: Unique identifier for this tool call
            result: Result returned by the tool
        """
        if not self.current_step or self.current_step["type"] != "agent":
            return

        for tool_call in self.current_step["tool_calls"]:
            if tool_call["tool_call_id"] == tool_call_id:
                tool_call["result"] = make_json_serializable(result)
                tool_call["duration_ms"] = (time.time() - tool_call["_start_time"]) * 1000
                del tool_call["_start_time"]

                if self.console:
                    self.console.print(f"  [[bold green]RETURN[/bold green]] {tool_call['tool_name']} ([dim]{tool_call['duration_ms']:.0f}ms[/dim])")

                    # Log result (extract content if dict)
                    if isinstance(result, dict):
                        result_str = result.get('content', str(result))
                    else:
                        result_str = str(result)

                    result_str = unescape_string(result_str)
                    self.console.print(f"    → {result_str}")

                elif self.console_verbose:
                    self.logger.info(f"  [RETURN] {tool_call['tool_name']} ({tool_call['duration_ms']:.0f}ms)")

                    if isinstance(result, dict):
                        result_str = result.get('content', str(result))
                    else:
                        result_str = str(result)

                    result_str = unescape_string(result_str)
                    self.logger.info(f"    → {result_str}")

                break

    def error_tool_call(self, tool_call_id: str, error: str):
        """Mark a tool execution as failed.

        Args:
            tool_call_id: Unique identifier for this tool call
            error: Error message
        """
        if not self.current_step or self.current_step["type"] != "agent":
            return

        for tool_call in self.current_step["tool_calls"]:
            if tool_call["tool_call_id"] == tool_call_id:
                tool_call["error"] = error
                tool_call["duration_ms"] = (time.time() - tool_call["_start_time"]) * 1000
                del tool_call["_start_time"]
                if self.console:
                    self.console.print(f"  [[bold red]ERROR[/bold red]] {tool_call['tool_name']}: [red]{error}[/red]")
                elif self.console_verbose:
                    self.logger.error(f"  [ERROR] {tool_call['tool_name']}: {error}")
                break

    # === Iteration Tracking ===

    def log_iteration(self, iteration_num: int, todos: List[Dict[str, Any]], summary: str):
        """Log an iteration boundary (for multi-iteration loops).

        Args:
            iteration_num: Iteration number (1-based)
            todos: Current todo list at end of iteration
            summary: Summary of iteration results
        """
        iteration = {
            "iteration": iteration_num,
            "timestamp": datetime.now(timezone.utc).isoformat(),
            "todos": make_json_serializable(todos),
            "summary": summary[:1000] if summary else "",  # Truncate for storage
            "step_id": len(self.steps)  # Reference to last step
        }
        self.iterations.append(iteration)
        self.current_iteration = iteration_num

        if self.console:
            self.console.print()
            self.console.print(f"{'='*70}", style="dim")
            self.console.print(f"[bold magenta]ITERATION {iteration_num} COMPLETE[/bold magenta]")
            self.console.print(f"{'='*70}", style="dim")
            self.console.print(f"[bold]Todos:[/bold] {len(todos)} objectives")
            completed = sum(1 for t in todos if t.get('status') == 'completed')
            in_progress = sum(1 for t in todos if t.get('status') == 'in_progress')
            pending = sum(1 for t in todos if t.get('status') == 'pending')
            self.console.print(f"  ✅ Completed: {completed} | 🔄 In Progress: {in_progress} | ⏳ Pending: {pending}")
        elif self.console_verbose:
            self.logger.info(f"\n{'='*70}")
            self.logger.info(f"ITERATION {iteration_num} COMPLETE")
            self.logger.info(f"{'='*70}")
            self.logger.info(f"Todos: {len(todos)} objectives")
            completed = sum(1 for t in todos if t.get('status') == 'completed')
            in_progress = sum(1 for t in todos if t.get('status') == 'in_progress')
            pending = sum(1 for t in todos if t.get('status') == 'pending')
            self.logger.info(f"  Completed: {completed} | In Progress: {in_progress} | Pending: {pending}")

    # === Finalization ===

    def finalize(self, final_result: Optional[str] = None,
                 model_name: Optional[str] = None):
        """Save trajectory to file.

        Args:
            final_result: Final result of the analysis
            model_name: Name of the model used
        """
        end_time = datetime.now(timezone.utc)

        # Calculate summary
        total_tokens_in = 0
        total_tokens_out = 0
        tool_counts = {}
        errors = []

        for step in self.steps:
            if step["type"] == "agent":
                model_info = step.get("model_info", {})
                total_tokens_in += model_info.get("input_tokens", 0)
                total_tokens_out += model_info.get("output_tokens", 0)

                for tool_call in step.get("tool_calls", []):
                    tool_name = tool_call["tool_name"]
                    tool_counts[tool_name] = tool_counts.get(tool_name, 0) + 1

                    if tool_call.get("error"):
                        errors.append({
                            "step_id": step["step_id"],
                            "tool_name": tool_name,
                            "error": tool_call["error"]
                        })

        # Build trajectory
        trajectory = {
            "schema_version": "chaindelta-v1.1",  # Bump version for iteration support
            "analysis_id": self.analysis_id,
            "target_info": self.target_info,
            "model_name": model_name or "gemini-2.5-pro",
            "start_time": self.start_time.isoformat(),
            "end_time": end_time.isoformat(),
            "execution_time_seconds": (end_time - self.start_time).total_seconds(),
            "final_result": final_result,
            "steps": self.steps,
            "iterations": self.iterations,  # Add iteration tracking
            "total_iterations": len(self.iterations),  # Add iteration count
            "summary": {
                "total_steps": len(self.steps),
                "total_tokens_in": total_tokens_in,
                "total_tokens_out": total_tokens_out,
                "tool_usage": tool_counts,
                "errors": errors
            }
        }

        # Save trajectory
        trajectory_file = self.log_dir / f"trajectory_{self.analysis_id}.json"
        with open(trajectory_file, 'w') as f:
            json.dump(trajectory, f, indent=2)

        # Print summary
        if self.console:
            self.console.print()
            self.console.print(f"{'='*70}", style="dim")
            self.console.print("[bold cyan]TRAJECTORY SUMMARY[/bold cyan]")
            self.console.print(f"{'='*70}", style="dim")
            self.console.print(f"[bold]Execution Time:[/bold] {trajectory['execution_time_seconds']:.1f}s")
            self.console.print(f"[bold]Total Steps:[/bold] {len(self.steps)}")
            if self.iterations:
                self.console.print(f"[bold]Total Iterations:[/bold] {len(self.iterations)}")
            self.console.print(f"[bold]Tokens:[/bold] {total_tokens_in} in → {total_tokens_out} out")

            if tool_counts:
                self.console.print()
                self.console.print("[bold]Tool Usage:[/bold]")
                for tool_name, count in tool_counts.items():
                    self.console.print(f"  [cyan]{tool_name}[/cyan]: {count} calls")

            if errors:
                self.console.print()
                self.console.print(f"[bold red]Errors:[/bold red] {len(errors)} total")

            self.console.print()
            self.console.print(f"[dim]Saved to: {trajectory_file}[/dim]")
            self.console.print(f"{'='*70}", style="dim")
            self.console.print()
        elif self.console_verbose:
            self.logger.info(f"\n{'='*70}")
            self.logger.info("TRAJECTORY SUMMARY")
            self.logger.info(f"{'='*70}")
            self.logger.info(f"Execution Time: {trajectory['execution_time_seconds']:.1f}s")
            self.logger.info(f"Total Steps: {len(self.steps)}")
            if self.iterations:
                self.logger.info(f"Total Iterations: {len(self.iterations)}")
            self.logger.info(f"Tokens: {total_tokens_in} in → {total_tokens_out} out")

            if tool_counts:
                self.logger.info(f"\nTool Usage:")
                for tool_name, count in tool_counts.items():
                    self.logger.info(f"  {tool_name}: {count} calls")

            if errors:
                self.logger.info(f"\nErrors: {len(errors)} total")

            self.logger.info(f"\nSaved to: {trajectory_file}")
            self.logger.info(f"{'='*70}\n")
