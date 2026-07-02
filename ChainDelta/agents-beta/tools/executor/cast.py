"""Execute cast commands for state manipulation."""

import json
import subprocess
from langchain_core.tools import tool
from eth_utils import decode_hex
import rlp

from ..context import ToolContext


def create_cast_tool(ctx: ToolContext):
    """Factory: create cast tool with shared context."""

    @tool
    def cast(command: str) -> str:
        """Execute Foundry cast command.

        IMPORTANT: You may include --rpc-url in your command,
        to interact with the VULNERABLE endpoint.

        Args:
            command: Full cast command WITHOUT 'cast' prefix.
                    You MUST include --rpc-url in the correct position.

        Common Commands:
            # RPC calls
            - "rpc eth_blockNumber"
            - "rpc eth_createAccessList '{{...}}' latest"
            - "tx --rpc-url {ctx.before_rpc} 0xabc123..."

            # Send transactions
            - "send --rpc-url {ctx.before_rpc} --private-key <key> 0x742d35... --value 1ether"
            - "send --rpc-url {ctx.before_rpc} --private-key <key> --create <bytecode>"

            # EIP-7702 Authorization Signing (for eth_createAccessList testing)
            - "wallet sign-auth <contract_address> --nonce <nonce> --chain <chain_id> --private-key <key>"

              Use sign-auth when you need to:
              1. Test eth_createAccessList with EIP-7702 authorizations
              2. Generate valid authorization signatures for authorizationList field
              3. Detect bugs related to authority address exclusion/inclusion

              Example workflow:
                # Step 1: Get account and sign authorization
                accounts = get_accounts()
                auth = cast("wallet sign-auth 0xContractAddr --nonce 0 --chain 1337 --private-key 0xabc...")

                # Step 2: Use in eth_createAccessList
                result = cast("rpc eth_createAccessList '{{
                  \"from\": \"0x894354...\",
                  \"to\": \"0xb4B46b...\",
                  \"authorizationList\": [{auth}]
                }}' latest")

              The sign-auth command returns JSON with v, r, s that can be directly used
              in the authorizationList field.

        Returns:
            - For sign-auth: JSON object with chainId, address, nonce, v, r, s
            - For other commands: Raw cast output (stdout + stderr with delimiters)
        """
        # Normalize command: remove newlines and extra whitespace
        command = " ".join(command.strip().split())

        # Prepend "cast" to command
        full_command = f"cast {command}"

        try:
            result = subprocess.run(
                full_command,
                shell=True,
                capture_output=True,
                text=True,
                timeout=60  # Higher timeout for transactions
            )

            # Special handling for sign-auth: decode RLP output to JSON
            if "sign-auth" in command and result.returncode == 0 and result.stdout.strip():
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
            return "❌ Command timed out after 60s"
        except Exception as e:
            return f"❌ Execution error: {str(e)}"

    return cast


__all__ = ["create_cast_tool"]
