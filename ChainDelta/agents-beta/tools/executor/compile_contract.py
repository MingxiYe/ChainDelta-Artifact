"""Compile Solidity contracts using forge."""

import subprocess
import json
import tempfile
from pathlib import Path
from langchain_core.tools import tool

from ..context import ToolContext


def create_compile_contract_tool(ctx: ToolContext):
    """Factory: create compile_contract tool with shared context."""

    @tool
    def compile_contract(
        solidity_code: str,
        contract_name: str = "TestContract"
    ) -> str:
        """Compile Solidity code using forge and return deployment artifacts.

        Creates a temporary Solidity file, compiles it with forge, and returns
        the bytecode and ABI for deployment.

        Args:
            solidity_code: Solidity source code (full contract with SPDX and pragma)
            contract_name: Name of the contract to compile (default: "TestContract")

        Returns:
            Bytecode, ABI, and deployment instructions

        Example:
            compile_contract(
                solidity_code='''
                // SPDX-License-Identifier: MIT
                pragma solidity ^0.8.0;
                contract Test {
                    uint256 x;
                    function set(uint256 _x) public { x = _x; }
                    function get() public view returns (uint256) { return x; }
                }
                ''',
                contract_name="Test"
            )
        """
        # Create temporary directory for compilation
        with tempfile.TemporaryDirectory() as tmpdir:
            tmpdir_path = Path(tmpdir)

            # Create src directory (forge expects this structure)
            src_dir = tmpdir_path / "src"
            src_dir.mkdir()

            # Write Solidity file
            sol_file = src_dir / f"{contract_name}.sol"
            sol_file.write_text(solidity_code)

            # Initialize forge project
            init_result = subprocess.run(
                ["forge", "init", "--force", tmpdir_path],
                capture_output=True,
                text=True,
                timeout=30
            )

            if init_result.returncode != 0:
                return f"❌ Forge init failed:\n--- stdout ---\n{init_result.stdout}\n--- stderr ---\n{init_result.stderr}"

            # Compile contract
            compile_result = subprocess.run(
                ["forge", "build", "--force"],
                cwd=tmpdir_path,
                capture_output=True,
                text=True,
                timeout=60
            )

            if compile_result.returncode != 0:
                return f"❌ Compilation failed:\n--- stdout ---\n{compile_result.stdout}\n--- stderr ---\n{compile_result.stderr}"

            # Read compiled artifacts
            # Forge creates artifacts at out/{filename}/{contract_name}.json
            # where filename includes .sol extension
            artifact_path = tmpdir_path / "out" / sol_file.name / f"{contract_name}.json"

            if not artifact_path.exists():
                return f"❌ Artifact not found at {artifact_path}\n\nCompilation may have failed or contract name is incorrect.\n\nActual compilation output:\n{compile_result.stdout}\n{compile_result.stderr}"

            try:
                with open(artifact_path) as f:
                    artifact = json.load(f)

                bytecode = artifact.get("bytecode", {}).get("object", "")
                abi = artifact.get("abi", [])

                output = f"✅ Compilation successful!\n\n"
                output += f"Contract: {contract_name}\n"
                output += f"Bytecode length: {len(bytecode)} bytes\n\n"

                output += "=== Bytecode ===\n"
                output += bytecode + "\n\n"

                output += "=== ABI ===\n"
                # Format ABI nicely
                functions = [item for item in abi if item.get("type") == "function"]
                if functions:
                    output += f"Functions ({len(functions)}):\n"
                    for func in functions:
                        inputs = ", ".join([
                            f"{inp.get('internalType', inp.get('type', 'unknown'))} {inp.get('name', '')}"
                            for inp in func.get('inputs', [])
                        ])
                        outputs = ", ".join([
                            out.get('internalType', out.get('type', 'unknown'))
                            for out in func.get('outputs', [])
                        ])
                        output += f"  - {func.get('name')}({inputs})"
                        if outputs:
                            output += f" → ({outputs})"
                        output += "\n"
                else:
                    output += json.dumps(abi, indent=2)

                output += "\n\n=== Deployment ===\n"
                output += "Deploy using the cast tool:\n"
                output += f'cast("send --rpc-url <your_rpc_url> --private-key <private_key> --create {bytecode}")\n'

                return output

            except Exception as e:
                return f"❌ Error reading artifact: {e}"

    return compile_contract


__all__ = ["create_compile_contract_tool"]
