"""List available prefunded accounts."""

import subprocess
from langchain_core.tools import tool

from ..context import ToolContext


# Prefunded accounts from chaindelta.yaml configuration
PREFUNDED_ACCOUNTS = [
    {
        "index": 0,
        "address": "0x8943545177806ED17B9F23F0a21ee5948eCaa776",
        "private_key": "0xbcdf20249abf0ed6d944c0288fad489e33f66b3960d9e6229c1cd214ed3bbe31"
    },
    {
        "index": 1,
        "address": "0xE25583099BA105D9ec0A67f5Ae86D90e50036425",
        "private_key": "0x39725efee3fb28614de3bacaffe4cc4bd8c436257e2c8bb887c4b5c4be45e76d"
    },
    {
        "index": 2,
        "address": "0x614561D2d143621E126e87831AEF287678B442b8",
        "private_key": "0x53321db7c1e331d93a11a41d16f004d7ff63972ec8ec7c25db329728ceeb1710"
    }
]


def create_get_accounts_tool(ctx: ToolContext):
    """Factory: create get_accounts tool with shared context."""

    @tool
    def get_accounts() -> str:
        """List available prefunded accounts with addresses and private keys.

        These accounts can be used with any cast command that requires signing.

        Returns:
            Account details including current balance from blockchain
        """
        output = "Available Prefunded Accounts:\n\n"

        for account in PREFUNDED_ACCOUNTS:
            output += f"[{account['index']}]\n"
            output += f"  address: {account['address']}\n"
            output += f"  private_key: {account['private_key']}\n"

            # Query current balance using cast
            try:
                balance_cmd = f"cast balance {account['address']} --rpc-url {ctx.before_rpc}"
                result = subprocess.run(
                    balance_cmd,
                    shell=True,
                    capture_output=True,
                    text=True,
                    timeout=10
                )

                if result.returncode == 0 and result.stdout:
                    balance = result.stdout.strip()
                    output += f"  current_balance: {balance}\n"
                else:
                    output += f"  current_balance: (query failed)\n"

            except Exception:
                output += f"  current_balance: (query failed)\n"

            output += "\n"

        output += "These accounts are available for use with cast commands.\n"

        return output

    return get_accounts


__all__ = ["create_get_accounts_tool", "PREFUNDED_ACCOUNTS"]
