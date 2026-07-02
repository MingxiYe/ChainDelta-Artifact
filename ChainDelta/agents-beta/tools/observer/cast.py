"""Execute cast commands for flexible RPC interaction."""

import json
import subprocess
from typing import Literal
from langchain_core.tools import tool
from eth_utils import decode_hex
import rlp

from ..context import ToolContext


def create_cast_tool(ctx: ToolContext):
    """Factory: create cast tool with shared context."""

    @tool
    def cast(
        command: str,
        target: Literal["vulnerable", "patched", "compare", "none"] = "none"
    ) -> str:
        """Execute Foundry cast command on blockchain endpoint(s).

        Use cast's native syntax. The 'cast' prefix is added automatically.

        Target options:
        - none: Manual control - you specify --rpc-url or omit for local commands (default)
        - vulnerable: Auto-inject VULNERABLE endpoint --rpc-url
        - patched: Auto-inject PATCHED endpoint --rpc-url
        - compare: Query both endpoints and show side-by-side differences

        Available RPC endpoints:
        - Vulnerable: {ctx.before_rpc}
        - Patched: {ctx.after_rpc}

        Common Commands:
            # Manual RPC control (target="none")
            - cast("rpc eth_blockNumber --rpc-url {ctx.before_rpc}", target="none")
            - cast("wallet sign-auth 0x... --nonce 0 --chain 1337 --private-key 0x...", target="none")
            - cast("to-hex 42", target="none")

            # Auto RPC injection
            - cast("rpc eth_blockNumber", target="vulnerable")
            - cast("block latest", target="patched")

            # Compare mode (run on BOTH endpoints)
            - cast("rpc eth_blockNumber", target="compare")
            - cast("rpc eth_createAccessList '{...}' latest", target="compare")

            # EIP-7702 Authorization Signing
            - cast("wallet sign-auth 0xContractAddr --nonce 0 --chain 1337 --private-key 0xabc...", target="none")

              The sign-auth command returns decoded JSON (not RLP) with v, r, s values
              that can be directly used in authorizationList fields.

              Example workflow for analysis:
                # Step 1: Sign authorization (no RPC needed)
                auth = cast("wallet sign-auth 0xAddr --nonce 0 --chain 1337 --private-key 0x...", target="none")

                # Step 2: Compare how endpoints handle it
                cast("rpc eth_createAccessList '{...authorizationList: [<auth>]...}' latest", target="compare")

        Returns:
            - For sign-auth: JSON object with chainId, address, nonce, v, r, s
            - For target="compare": Side-by-side output from both endpoints
            - For other commands: Raw cast output from selected endpoint
        """
        # Normalize command: remove newlines and extra whitespace
        command = " ".join(command.strip().split())

        # Prepend "cast" to command
        command = f"cast {command}"

        # Execute based on target
        if target == "none":
            # Manual mode: execute as-is without adding --rpc-url
            return _execute_direct(command)
        elif target == "compare":
            return _execute_compare(command, ctx)
        elif target == "vulnerable":
            return _execute_single(command, ctx.before_rpc)
        else:  # patched
            return _execute_single(command, ctx.after_rpc)

    def _execute_direct(command: str) -> str:
        """Execute cast command as-is without modifying it."""
        return _execute_and_decode(command)

    def _execute_single(command: str, rpc_url: str) -> str:
        """Execute cast command on single endpoint with auto RPC injection."""
        full_command = f"{command} --rpc-url {rpc_url}"
        return _execute_and_decode(full_command)

    def _execute_and_decode(full_command: str) -> str:
        """Execute command and handle output decoding."""

        try:
            result = subprocess.run(
                full_command,
                shell=True,
                capture_output=True,
                text=True,
                timeout=30
            )

            # Special handling for sign-auth: decode RLP output to JSON
            if "sign-auth" in full_command and result.returncode == 0 and result.stdout.strip():
                try:
                    rlp_blob = result.stdout.strip()

                    # Decode RLP-encoded authorization
                    # Format: [chainId, address, nonce, v, r, s]
                    decoded = rlp.decode(decode_hex(rlp_blob))

                    if len(decoded) != 6:
                        # Fallback to raw output if unexpected format
                        return f"--- stdout ---\n{result.stdout.strip()}"

                    chain_id = int.from_bytes(decoded[0], byteorder='big') if decoded[0] else 0
                    address = "0x" + decoded[1].hex()
                    nonce = int.from_bytes(decoded[2], byteorder='big') if decoded[2] else 0
                    v = int.from_bytes(decoded[3], byteorder='big') if decoded[3] else 0
                    r = decoded[4]
                    s = decoded[5]

                    # Return JSON format that can be directly used in authorizationList
                    auth_obj = {
                        "chainId": hex(chain_id),
                        "address": address,
                        "nonce": hex(nonce),
                        "v": hex(v),
                        "r": "0x" + r.hex(),
                        "s": "0x" + s.hex()
                    }

                    return json.dumps(auth_obj, indent=2)

                except Exception as decode_error:
                    # If decoding fails, return raw output with error note
                    return f"--- stdout ---\n{result.stdout.strip()}\n\n--- note ---\nFailed to decode RLP: {decode_error}"

            # Return raw output with clear delimiters for non-sign-auth commands
            parts = []
            if result.stdout:
                parts.append("--- stdout ---")
                parts.append(result.stdout.strip())
            if result.stderr:
                parts.append("--- stderr ---")
                parts.append(result.stderr.strip())

            return "\n".join(parts) if parts else "(no output)"

        except subprocess.TimeoutExpired:
            return f"❌ Command timed out after 30s"
        except Exception as e:
            return f"❌ Execution error: {str(e)}"

    def _execute_compare(command: str, ctx: ToolContext) -> str:
        """Execute cast command on both endpoints and compare."""
        # Execute on both endpoints
        vulnerable_output = _execute_single(command, ctx.before_rpc)
        patched_output = _execute_single(command, ctx.after_rpc)

        # Build comparison
        output = "=== VULNERABLE (pre-patch) ===\n"
        output += vulnerable_output + "\n"
        output += "\n=== PATCHED (post-patch) ===\n"
        output += patched_output

        return output

    return cast


__all__ = ["create_cast_tool"]
