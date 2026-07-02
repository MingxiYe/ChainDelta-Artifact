"""Flood RPC endpoints with concurrent requests to test load behavior."""

import asyncio
import aiohttp
import json
import time
from langchain_core.tools import tool

from ..context import ToolContext


async def _send_request(session, url, method, params, timeout):
    """Send a single RPC request."""
    payload = {
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
        "id": 1
    }

    start = time.time()
    try:
        async with session.post(
            url,
            json=payload,
            timeout=aiohttp.ClientTimeout(total=timeout)
        ) as resp:
            await resp.json()
            latency = (time.time() - start) * 1000
            return {"status": "success", "latency_ms": latency}
    except asyncio.TimeoutError:
        return {"status": "timeout"}
    except Exception as e:
        return {"status": "failed", "error": type(e).__name__}


async def _flood_endpoint(url, method, params, concurrent, total, timeout):
    """Flood a single endpoint with concurrent requests."""
    results = {"succeeded": 0, "failed": 0, "timeouts": 0, "latencies": []}

    semaphore = asyncio.Semaphore(concurrent)

    async def bounded_request(session):
        async with semaphore:
            return await _send_request(session, url, method, params, timeout)

    async with aiohttp.ClientSession() as session:
        tasks = [bounded_request(session) for _ in range(total)]
        responses = await asyncio.gather(*tasks)

    for resp in responses:
        if resp["status"] == "success":
            results["succeeded"] += 1
            results["latencies"].append(resp["latency_ms"])
        elif resp["status"] == "timeout":
            results["timeouts"] += 1
        else:
            results["failed"] += 1

    avg_latency = sum(results["latencies"]) / len(results["latencies"]) if results["latencies"] else 0
    max_latency = max(results["latencies"]) if results["latencies"] else 0
    min_latency = min(results["latencies"]) if results["latencies"] else 0

    return {
        "total": total,
        "succeeded": results["succeeded"],
        "failed": results["failed"],
        "timeouts": results["timeouts"],
        "avg_latency_ms": round(avg_latency, 2),
        "max_latency_ms": round(max_latency, 2),
        "min_latency_ms": round(min_latency, 2)
    }


async def _flood_both_endpoints(before_rpc, after_rpc, method, params, concurrent, total, timeout):
    """Flood both endpoints concurrently."""
    vulnerable_task = _flood_endpoint(before_rpc, method, params, concurrent, total, timeout)
    patched_task = _flood_endpoint(after_rpc, method, params, concurrent, total, timeout)

    vulnerable_result, patched_result = await asyncio.gather(vulnerable_task, patched_task)

    return {
        "vulnerable": vulnerable_result,
        "patched": patched_result
    }


def create_flood_rpc_tool(ctx: ToolContext):
    """Factory: create flood_rpc tool with shared context."""

    @tool
    def flood_rpc(
        method: str,
        params: str,
        concurrent: int = 50,
        total: int = 100,
        timeout_ms: int = 5000
    ) -> str:
        """Send concurrent RPC requests to BOTH endpoints to test load behavior.

        Floods both vulnerable and patched endpoints with concurrent RPC requests
        to detect resource exhaustion bugs, performance regressions, and timeout issues.

        Useful for testing:
        - Goroutine leaks (like PR #31752)
        - Memory leaks
        - Performance regressions under load
        - Timeout and error handling differences

        Args:
            method: RPC method name (e.g., "eth_getTransactionByHash", "eth_getBlockByNumber")
            params: JSON string of parameters (e.g., '["0xabc123..."]' or '["latest", false]')
            concurrent: Number of concurrent requests (default: 50, max: 500)
            total: Total number of requests per endpoint (default: 100, max: 10000)
            timeout_ms: Timeout per request in milliseconds (default: 5000)

        Returns:
            Comparison of both endpoints showing success/failure/timeout counts and latency

        Examples:
            # Test eth_getTransactionByHash under load
            flood_rpc(
                method="eth_getTransactionByHash",
                params='["0x1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef"]',
                concurrent=100,
                total=1000
            )

            # Test eth_getBlockByNumber
            flood_rpc(
                method="eth_getBlockByNumber",
                params='["latest", false]',
                concurrent=50,
                total=500
            )
        """
        # Validate and cap limits
        concurrent = max(1, min(concurrent, 500))
        total = max(1, min(total, 10000))
        timeout_ms = max(100, min(timeout_ms, 30000))

        # Parse params
        try:
            params_obj = json.loads(params)
        except json.JSONDecodeError:
            return f"❌ Invalid JSON in params: {params}"

        try:
            # Run async flood
            results = asyncio.run(
                _flood_both_endpoints(
                    ctx.before_rpc,
                    ctx.after_rpc,
                    method,
                    params_obj,
                    concurrent,
                    total,
                    timeout_ms / 1000.0
                )
            )

            # Format output
            output_lines = [
                "# Concurrent RPC Flood Results",
                "",
                "## Configuration",
                f"- Method: {method}",
                f"- Params: {params}",
                f"- Concurrent: {concurrent}",
                f"- Total per endpoint: {total}",
                f"- Timeout: {timeout_ms}ms",
                "",
                "## Results",
                ""
            ]

            for endpoint_name, endpoint_result in results.items():
                success_rate = (endpoint_result['succeeded'] / endpoint_result['total']) * 100
                output_lines.extend([
                    f"### {endpoint_name.upper()}",
                    f"- Total: {endpoint_result['total']}",
                    f"- Succeeded: {endpoint_result['succeeded']} ({success_rate:.1f}%)",
                    f"- Failed: {endpoint_result['failed']}",
                    f"- Timeouts: {endpoint_result['timeouts']}",
                    f"- Avg Latency: {endpoint_result['avg_latency_ms']}ms",
                    f"- Max Latency: {endpoint_result['max_latency_ms']}ms",
                    f"- Min Latency: {endpoint_result['min_latency_ms']}ms",
                    ""
                ])

            # Add differential analysis
            vuln = results["vulnerable"]
            patch = results["patched"]

            timeout_diff = vuln['timeouts'] - patch['timeouts']
            latency_ratio = vuln['avg_latency_ms'] / patch['avg_latency_ms'] if patch['avg_latency_ms'] > 0 else 0

            output_lines.append("## Differential Analysis")
            if timeout_diff > 10:
                output_lines.append(f"⚠️  VULNERABLE has {timeout_diff} more timeouts - possible resource exhaustion bug!")
            if latency_ratio > 2.0:
                output_lines.append(f"⚠️  VULNERABLE is {latency_ratio:.1f}x slower - performance regression detected!")
            if timeout_diff <= 1 and latency_ratio < 1.5:
                output_lines.append("✅ No significant performance difference detected")
            output_lines.append("")

            output_lines.extend([
                "## Raw Data",
                "```json",
                json.dumps(results, indent=2),
                "```"
            ])

            return "\n".join(output_lines)

        except Exception as e:
            return f"❌ Error during flood: {e}"

    return flood_rpc


__all__ = ["create_flood_rpc_tool"]
