// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

/**
 * @title OpcodeStressTester
 * @dev Contract that exercises all EVM opcodes through a single entrypoint
 * Used for differential testing and finding consensus bugs
 */
contract OpcodeStressTester {
    // State variables for testing storage opcodes
    uint256 public storageVar1;
    mapping(uint256 => uint256) public storageMap;
    bytes32 public storageBytes;
    address public owner;
    
    // Events for testing LOG opcodes (max 3 indexed parameters)
    event TestLog0();
    event TestLog1(uint256 indexed a);
    event TestLog2(uint256 indexed a, uint256 indexed b);
    event TestLog3(uint256 indexed a, uint256 indexed b, uint256 indexed c);
    event TestLog4(uint256 indexed a, uint256 indexed b, uint256 indexed c, uint256 d); // 4th not indexed
    
    constructor() {
        owner = msg.sender;
    }
    
    /**
     * @dev Main entrypoint that exercises all opcodes
     * @param seed Random seed to vary execution
     */
    function executeAllOpcodes(uint256 seed) external payable returns (bytes32 result) {
        // We'll reuse variables to avoid stack too deep errors
        uint256 temp1;
        uint256 temp2;
        bytes32 hash;
        
        // ========== Arithmetic Opcodes ==========
        unchecked {
            temp1 = seed + 100;                    // ADD
            temp1 = temp1 - 50;                    // SUB
            temp1 = temp1 * 2;                     // MUL
            temp1 = temp1 / 3;                     // DIV
            temp1 = temp1 % 7;                     // MOD
            temp1 = addmod(temp1, 5, 11);         // ADDMOD
            temp1 = mulmod(temp1, 3, 13);         // MULMOD
            temp1 = temp1 ** 2;                    // EXP (limited to small values)
            temp2 = type(uint256).max - temp1;     // More arithmetic
        }
        
        // ========== Comparison & Logic Opcodes ==========
        // Execute comparisons but don't store (to save stack space)
        if (temp1 < temp2) { temp2++; }           // LT
        if (temp1 > temp2) { temp2--; }           // GT
        if (temp1 == temp2) { temp2 = 0; }        // EQ
        if (temp1 == 0) { temp2 = 1; }            // ISZERO
        
        // ========== Bitwise Opcodes ==========
        temp1 = seed & 0xFF;                      // AND
        temp1 = temp1 | 0x100;                    // OR
        temp1 = temp1 ^ 0x55;                     // XOR
        temp1 = ~temp1;                            // NOT
        temp1 = seed << 2;                        // SHL
        temp1 = temp1 >> 1;                       // SHR
        temp1 = signExtend(3, temp1);             // SIGNEXTEND
        
        // ========== SHA3/Keccak Opcode ==========
        hash = keccak256(abi.encodePacked(seed, temp1, temp2));  // SHA3
        
        // Store intermediate result to free up stack
        storageBytes = hash;
        
        // ========== Context Information (reuse temp variables) ==========
        temp1 = address(this).balance;            // BALANCE
        temp2 = msg.value;                        // CALLVALUE
        
        // ========== Block Information (minimize variables) ==========
        temp1 = block.number;                     // NUMBER
        temp2 = block.timestamp;                  // TIMESTAMP
        // We'll access other block properties directly when needed
        
        // BLOCKHASH - Get hash of recent blocks
        if (temp1 > 0) {
            hash = blockhash(temp1 - 1);          // BLOCKHASH
        }
        
        // ========== Storage Opcodes ==========
        storageVar1 = seed;                       // SSTORE
        temp2 = storageVar1;                      // SLOAD
        storageMap[seed] = temp1;                 // SSTORE to mapping
        temp1 = storageMap[seed];                 // SLOAD from mapping
        
        // ========== Memory Opcodes ==========
        assembly {
            let memPtr := mload(0x40)
            mstore(memPtr, seed)                  // MSTORE
            temp1 := mload(memPtr)                // MLOAD
            mstore8(memPtr, 0x42)                 // MSTORE8
        }
        
        // ========== Call Data & Code Opcodes ==========
        // Access directly to save stack space
        assembly {
            temp2 := calldatasize()               // CALLDATASIZE
            temp1 := codesize()                   // CODESIZE
            // Simple CODECOPY
            codecopy(0x80, 0, 32)                 // CODECOPY
        }
        
        // ========== Stack Operations ==========
        assembly {
            let a := seed
            let b := 100
            let c := a                            // DUP equivalent
            a := b                                // SWAP equivalent  
            pop(c)                                // POP
        }
        
        // ========== Log Opcodes ==========
        emit TestLog0();                          // LOG0
        emit TestLog1(seed);                      // LOG1
        emit TestLog2(seed, temp1);               // LOG2
        emit TestLog3(seed, temp1, temp2);        // LOG3
        
        // ========== Contract Calls (simplified) ==========
        // STATICCALL to self - simpler and doesn't require much stack
        (bool success, ) = address(this).staticcall(
            abi.encodeWithSignature("getState()")
        );
        
        // Simple CREATE with minimal bytecode
        assembly {
            let ptr := mload(0x40)
            mstore(ptr, 0x600060005260086018f3) // Minimal contract
            pop(create(0, ptr, 10))               // CREATE and discard address
        }
        
        // ========== Gas Opcodes ==========
        temp1 = gasleft();                        // GAS
        
        // ========== Conditional jumps ==========
        if (seed % 2 == 0) {
            temp1 = temp1 + 1;                    // Conditional jump
        } else {
            temp1 = temp1 + 2;
        }
        
        // ========== REVERT and RETURN ==========
        require(seed != 0xDEADBEEF, "Test revert"); // Can trigger REVERT
        
        // Calculate final result with available values
        result = keccak256(abi.encodePacked(
            temp1,
            temp2,
            hash,
            storageVar1,
            success ? 1 : 0
        ));
        
        // RETURN is implicit at function end
        return result;
    }
    
    /**
     * @dev Helper view function for testing CALL opcodes
     */
    function getState() public view returns (uint256) {
        return storageVar1;
    }
    
    /**
     * @dev Helper for SIGNEXTEND opcode
     */
    function signExtend(uint8 b, uint256 value) private pure returns (uint256) {
        assembly {
            value := signextend(b, value)
        }
        return value;
    }
    
    // Fallback to handle any calls
    fallback() external payable {}
    receive() external payable {}
}