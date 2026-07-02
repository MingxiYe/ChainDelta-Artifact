"""List available contract templates."""

from pathlib import Path
from langchain_core.tools import tool

from ..context import ToolContext


# Path to contract templates
CONTRACT_TEMPLATES_DIR = Path(__file__).parent.parent.parent / "templates"


def create_get_contract_templates_tool(ctx: ToolContext):
    """Factory: create get_contract_templates tool with shared context."""

    @tool
    def get_contract_templates() -> str:
        """List available contract templates for deployment.

        Templates include bytecode and ABI ready for deployment via cast send.

        Returns:
            List of available templates with names and descriptions
        """
        if not CONTRACT_TEMPLATES_DIR.exists():
            return "❌ Contract templates directory not found"

        # Find all JSON files (template files)
        template_files = sorted(CONTRACT_TEMPLATES_DIR.glob("*.json"))

        if not template_files:
            return "No contract templates found"

        output = "Available Contract Templates:\n\n"

        import json

        for template_file in template_files:
            try:
                with open(template_file) as f:
                    data = json.load(f)

                contract_name = data.get("contractName", "Unknown")
                bytecode = data.get("bytecode", "")
                has_abi = "abi" in data

                output += f"📦 {contract_name}\n"
                output += f"   bytecode: {'✓' if bytecode else '✗'} ({len(bytecode)} bytes)\n"
                output += f"   abi: {'✓' if has_abi else '✗'}\n"

                # Count functions in ABI
                if has_abi:
                    functions = [item for item in data["abi"] if item.get("type") == "function"]
                    if functions:
                        output += f"   functions: {len(functions)}\n"
                        for func in functions[:3]:  # Show first 3
                            output += f"     - {func.get('name', 'unknown')}()\n"
                        if len(functions) > 3:
                            output += f"     ... and {len(functions) - 3} more\n"

                output += "\n"

            except Exception as e:
                output += f"❌ Error reading {template_file.name}: {e}\n\n"

        output += "Usage:\n"
        output += "1. Use compile_contract() to create custom contracts\n"
        output += "2. Or deploy templates using cast send with bytecode\n"

        return output

    return get_contract_templates


__all__ = ["create_get_contract_templates_tool"]
