// SPDX-License-Identifier: MIT
pragma solidity ^0.8.0;

/**
 * @title GasCostlyContract  
 * @dev Simple contract with single fallback entrypoint that burns gas
 * Used for testing PR #30474 gas cap bug via eth_call
 */
contract GasCostlyContract {
    uint256 public counter;
    
    /**
     * @dev Single entrypoint - burns gas based on input data
     * Decodes first 32 bytes of calldata as iterations count
     * If no data provided, uses default of 1000 iterations
     */
    fallback() external payable {
        uint256 iterations;
        
        if (msg.data.length >= 32) {
            // Decode first 32 bytes as uint256
            assembly {
                iterations := calldataload(0)
            }
        } else {
            iterations = 1000; // Default gas burning
        }
        
        // Cap iterations to prevent infinite loops
        if (iterations > 10000000) {
            iterations = 10000000;
        }
        
        // Gas burning loop - each iteration does storage write
        for (uint256 i = 0; i < iterations; i++) {
            counter = counter + i + 1;
        }
    }
    
    receive() external payable {
        // Also burn gas on plain ETH transfers by delegating to fallback logic
        uint256 iterations = 1000; // Default for ETH transfers
        
        // Gas burning loop - same as fallback
        for (uint256 i = 0; i < iterations; i++) {
            counter = counter + i + 1;
        }
    }
}