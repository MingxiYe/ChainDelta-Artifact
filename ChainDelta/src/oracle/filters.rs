// Filters module - kept for potential future use but not actively used
#![allow(dead_code)]

use serde_json::Value;
use regex::Regex;

pub struct TimestampFilter;
pub struct NumericToleranceFilter;
pub struct StructuralFilter;
pub struct ErrorMessageFilter;
pub struct BlockStateFilter;
pub struct TransientStateFilter;

impl TimestampFilter {
    pub fn timestamps_within_tolerance(ts1: &Value, ts2: &Value, tolerance_secs: u64) -> bool {
        let (t1, t2) = match (Self::parse_timestamp(ts1), Self::parse_timestamp(ts2)) {
            (Some(t1), Some(t2)) => (t1, t2),
            _ => return ts1 == ts2, // Fallback to exact match if parsing fails
        };
        
        let diff = (t1 as i64 - t2 as i64).abs() as u64;
        diff <= tolerance_secs
    }
    
    fn parse_timestamp(value: &Value) -> Option<u64> {
        match value {
            Value::String(s) => {
                if s.starts_with("0x") {
                    u64::from_str_radix(&s[2..], 16).ok()
                } else {
                    s.parse().ok()
                }
            },
            Value::Number(n) => n.as_u64(),
            _ => None,
        }
    }
}

impl NumericToleranceFilter {
    pub fn numbers_within_tolerance(n1: &Value, n2: &Value, tolerance: f64) -> bool {
        let (num1, num2) = match (Self::parse_number(n1), Self::parse_number(n2)) {
            (Some(n1), Some(n2)) => (n1, n2),
            _ => return n1 == n2, // Fallback to exact match if parsing fails
        };
        
        let diff = (num1 - num2).abs();
        diff <= tolerance
    }
    
    pub fn numbers_within_relative_tolerance(n1: &Value, n2: &Value, relative_tolerance: f64) -> bool {
        let (num1, num2) = match (Self::parse_number(n1), Self::parse_number(n2)) {
            (Some(n1), Some(n2)) => (n1, n2),
            _ => return n1 == n2, // Fallback to exact match if parsing fails
        };
        
        // Avoid division by zero
        if num1 == 0.0 && num2 == 0.0 {
            return true;
        }
        
        let max_val = num1.abs().max(num2.abs());
        if max_val == 0.0 {
            return true; // Both are zero
        }
        
        let diff = (num1 - num2).abs();
        let relative_diff = diff / max_val;
        relative_diff <= relative_tolerance
    }
    
    fn parse_number(value: &Value) -> Option<f64> {
        match value {
            Value::String(s) => {
                if s.starts_with("0x") {
                    u64::from_str_radix(&s[2..], 16).ok().map(|n| n as f64)
                } else {
                    s.parse().ok()
                }
            },
            Value::Number(n) => n.as_f64(),
            _ => None,
        }
    }
}

// Structural filter no longer used but kept as stub
impl StructuralFilter {}

impl ErrorMessageFilter {
    /// Check if two error responses are equivalent within timing tolerance
    pub fn are_equivalent_errors(error1: &Value, error2: &Value, tolerance: u64) -> bool {
        let msg1_opt = Self::extract_error_message(error1);
        let msg2_opt = Self::extract_error_message(error2);

        // Handle case where one response is successful (null result) and one is an error
        // This occurs with transaction indexing: one node returns null (tx not found),
        // the other returns "transaction indexing is in progress"
        match (&msg1_opt, &msg2_opt) {
            (None, Some(msg)) | (Some(msg), None) => {
                // Check if the error is transaction indexing-related
                if Self::is_transaction_indexing_message(msg) {
                    // null result + indexing error = equivalent (both mean tx unavailable)
                    return true;
                }
                // Check if the error is state unavailability-related
                if Self::is_state_unavailability_message(msg) {
                    // success + state unavailable = equivalent (environmental difference)
                    // One node has state, other doesn't due to pruning/config
                    return true;
                }
                // For other error types, fall through to normal comparison
            }
            (None, None) => {
                // Both are successful responses or both lack error field
                return error1 == error2;
            }
            _ => {} // Both have error messages, continue with normal comparison
        }

        let (msg1, msg2) = match (msg1_opt, msg2_opt) {
            (Some(m1), Some(m2)) => (m1, m2),
            _ => return error1 == error2, // Fallback to exact comparison
        };

        // Check for transaction indexing pattern differences
        if Self::is_transaction_indexing_message(&msg1) && Self::is_transaction_indexing_message(&msg2) {
            let normalized1 = Self::normalize_error_message(&msg1);
            let normalized2 = Self::normalize_error_message(&msg2);
            return normalized1 == normalized2;
        }

        // Check for state unavailability pattern differences
        // Both responses have state unavailability errors - they're equivalent
        if Self::is_state_unavailability_message(&msg1) && Self::is_state_unavailability_message(&msg2) {
            // All state unavailability errors are considered equivalent
            // (different trie nodes, different error messages, but same root cause: state pruned/unavailable)
            return true;
        }

        // Check for head block pattern differences
        if let (Some(head1), Some(head2)) = (Self::extract_head_block_number(&msg1), Self::extract_head_block_number(&msg2)) {
            let diff = (head1 as i64 - head2 as i64).abs() as u64;
            if diff <= tolerance {
                // Messages are equivalent if only head block numbers differ within tolerance
                let normalized1 = Self::normalize_error_message(&msg1);
                let normalized2 = Self::normalize_error_message(&msg2);
                return normalized1 == normalized2;
            }
        }

        // Check for baseFee pattern differences (dynamic block state)
        let has_base_fee1 = Self::contains_base_fee(&msg1);
        let has_base_fee2 = Self::contains_base_fee(&msg2);
        if has_base_fee1 && has_base_fee2 {
            // Both messages contain baseFee - normalize and compare
            let normalized1 = Self::normalize_error_message(&msg1);
            let normalized2 = Self::normalize_error_message(&msg2);
            if normalized1 == normalized2 {
                return true; // Only baseFee differs
            }
        }

        // Check for gas estimation pattern differences (non-deterministic)
        let has_gas1 = Self::contains_gas_estimate(&msg1);
        let has_gas2 = Self::contains_gas_estimate(&msg2);
        if has_gas1 && has_gas2 {
            // Both messages contain gas estimates - normalize and compare
            let normalized1 = Self::normalize_error_message(&msg1);
            let normalized2 = Self::normalize_error_message(&msg2);
            if normalized1 == normalized2 {
                return true; // Only gas estimate differs
            }
        }

        // For other error patterns, use exact comparison
        msg1 == msg2
    }
    
    /// Extract error message from JSON-RPC error response
    fn extract_error_message(response: &Value) -> Option<String> {
        // Handle both error field in response and direct error objects
        if let Some(error) = response.get("error") {
            if let Some(message) = error.get("message").and_then(|m| m.as_str()) {
                return Some(message.to_string());
            }
        }
        
        // Also check if the response itself is an error object
        if let Some(message) = response.get("message").and_then(|m| m.as_str()) {
            return Some(message.to_string());
        }
        
        None
    }
    
    /// Extract head block number from error messages like "request beyond head block: requested 43063, head 1"
    fn extract_head_block_number(message: &str) -> Option<u64> {
        let re = Regex::new(r"head (\d+)").ok()?;
        let captures = re.captures(message)?;
        captures.get(1)?.as_str().parse().ok()
    }

    /// Check if message is about transaction indexing (unavailable state)
    fn is_transaction_indexing_message(message: &str) -> bool {
        message.contains("transaction not found")
            || message.contains("indexing")
            || message.contains("indexing is in progress")
    }

    /// Check if message is about state unavailability (configuration/pruning-dependent)
    /// This occurs when nodes have different --gcmode settings or state pruning configs
    fn is_state_unavailability_message(message: &str) -> bool {
        message.contains("missing trie node")
            || message.contains("state") && message.contains("not available")
            || message.contains("state not found")
            || message.contains("state pruned")
            || message.contains("database not found")
    }

    /// Check if message contains a baseFee value (dynamic block state)
    fn contains_base_fee(message: &str) -> bool {
        message.contains("baseFee:")
    }

    /// Check if message contains a gas estimation value (dynamic/non-deterministic)
    fn contains_gas_estimate(message: &str) -> bool {
        message.contains("failed with") && message.contains("gas")
    }

    /// Normalize error message by removing timing-sensitive and non-deterministic parts
    fn normalize_error_message(message: &str) -> String {
        let mut normalized = message.to_string();

        // Normalize gas estimation values (e.g., "failed with 38806936 gas" -> "failed with X gas")
        let gas_re = Regex::new(r"failed with \d+ gas").unwrap();
        normalized = gas_re.replace_all(&normalized, "failed with X gas").to_string();

        // Normalize head block numbers (e.g., "head 5" -> "head X")
        let head_re = Regex::new(r"head \d+").unwrap();
        normalized = head_re.replace_all(&normalized, "head X").to_string();

        // Normalize baseFee values in error messages (e.g., "baseFee: 76704" -> "baseFee: X")
        let base_fee_re = Regex::new(r"baseFee: \d+").unwrap();
        normalized = base_fee_re.replace_all(&normalized, "baseFee: X").to_string();

        // Normalize transaction indexing messages
        // All variations mean the same thing: transaction is unavailable
        if normalized.contains("transaction not found") || normalized.contains("indexing") {
            // Replace specific patterns first (most specific to least specific)
            normalized = normalized
                .replace("transaction not found", "transaction unavailable")
                .replace("transaction indexing is in progress", "transaction unavailable")
                .replace("transaction indexing in progress", "transaction unavailable")
                .replace("indexing is in progress", "transaction unavailable")
                .replace("indexing in progress", "transaction unavailable");

            // If any indexing-related text remains, normalize it too
            if normalized.contains("indexing") {
                normalized = "transaction unavailable".to_string();
            }
        }

        normalized
    }
}

impl BlockStateFilter {
    /// Check if two block numbers are within acceptable tolerance
    pub fn block_numbers_within_tolerance(n1: &Value, n2: &Value, tolerance: u64) -> bool {
        let (block1, block2) = match (Self::parse_block_number(n1), Self::parse_block_number(n2)) {
            (Some(b1), Some(b2)) => (b1, b2),
            _ => return n1 == n2, // Fallback to exact comparison
        };
        
        let diff = (block1 as i64 - block2 as i64).abs() as u64;
        diff <= tolerance
    }
    
    /// Parse block number from various formats (hex string, decimal string, number)
    fn parse_block_number(value: &Value) -> Option<u64> {
        match value {
            Value::String(s) => {
                if s.starts_with("0x") {
                    u64::from_str_radix(&s[2..], 16).ok()
                } else {
                    s.parse().ok()
                }
            },
            Value::Number(n) => n.as_u64(),
            _ => None,
        }
    }
}

impl TransientStateFilter {
    /// Check if this is a transient state method that should be filtered
    pub fn is_transient_state_method(method: &str) -> bool {
        matches!(method, "txpool_status" | "txpool_inspect" | "txpool_content")
    }
    
    /// For transient state methods, always consider responses as equivalent
    pub fn should_filter_transient_state(method: &str) -> bool {
        Self::is_transient_state_method(method)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_error_message_filter_head_block_differences() {
        // Test case from the plan: head block differences
        let error1 = json!({
            "error": {
                "message": "request beyond head block: requested 43063, head 1"
            }
        });
        let error2 = json!({
            "error": {
                "message": "request beyond head block: requested 43063, head 0"
            }
        });
        
        // Should be equivalent within tolerance of 5
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
        
        // Should not be equivalent with tolerance of 0
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 0));
    }
    
    #[test]
    fn test_transient_state_filter() {
        // Test txpool methods are identified correctly
        assert!(TransientStateFilter::is_transient_state_method("txpool_status"));
        assert!(TransientStateFilter::is_transient_state_method("txpool_inspect"));
        assert!(TransientStateFilter::is_transient_state_method("txpool_content"));
        
        // Test non-txpool methods are not filtered
        assert!(!TransientStateFilter::is_transient_state_method("eth_blockNumber"));
        assert!(!TransientStateFilter::is_transient_state_method("eth_call"));
        assert!(!TransientStateFilter::is_transient_state_method("debug_traceCall"));
        
        // Test should_filter_transient_state behaves the same
        assert!(TransientStateFilter::should_filter_transient_state("txpool_status"));
        assert!(!TransientStateFilter::should_filter_transient_state("eth_feeHistory"));
    }
    
    #[test]
    fn test_error_message_filter_large_head_block_differences() {
        let error1 = json!({
            "error": {
                "message": "request beyond head block: requested 8054221, head 6"
            }
        });
        let error2 = json!({
            "error": {
                "message": "request beyond head block: requested 8054221, head 5"
            }
        });
        
        // Should be equivalent within tolerance of 5
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
        
        // Should not be equivalent with tolerance of 0
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 0));
    }
    
    #[test]
    fn test_error_message_filter_different_error_types() {
        let error1 = json!({
            "error": {
                "message": "invalid input"
            }
        });
        let error2 = json!({
            "error": {
                "message": "request beyond head block: requested 43063, head 1"
            }
        });
        
        // Different error types should not be equivalent
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }
    
    #[test]
    fn test_error_message_filter_extract_head_block_number() {
        assert_eq!(
            ErrorMessageFilter::extract_head_block_number("request beyond head block: requested 43063, head 1"),
            Some(1)
        );
        assert_eq!(
            ErrorMessageFilter::extract_head_block_number("request beyond head block: requested 8054221, head 6"),
            Some(6)
        );
        assert_eq!(
            ErrorMessageFilter::extract_head_block_number("invalid input"),
            None
        );
    }
    
    #[test]
    fn test_error_message_filter_normalize_error_message() {
        let message = "request beyond head block: requested 43063, head 1";
        let normalized = ErrorMessageFilter::normalize_error_message(message);
        assert_eq!(normalized, "request beyond head block: requested 43063, head X");
    }
    
    #[test]
    fn test_block_state_filter_sequential_block_numbers() {
        // Test case from the plan: sequential block numbers
        let block1 = json!("0x9");
        let block2 = json!("0x8");
        
        // Should be equivalent within tolerance of 2
        assert!(BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 2));
        
        // Should not be equivalent with tolerance of 0
        assert!(!BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 0));
    }
    
    #[test]
    fn test_block_state_filter_decimal_vs_hex() {
        let block1 = json!("0x2");
        let block2 = json!("1");
        
        // Should be equivalent within tolerance of 2
        assert!(BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 2));
    }
    
    #[test]
    fn test_block_state_filter_number_values() {
        let block1 = json!(9);
        let block2 = json!(8);
        
        // Should be equivalent within tolerance of 2
        assert!(BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 2));
        
        // Should not be equivalent with tolerance of 0
        assert!(!BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 0));
    }
    
    #[test]
    fn test_block_state_filter_parse_block_number() {
        assert_eq!(BlockStateFilter::parse_block_number(&json!("0x9")), Some(9));
        assert_eq!(BlockStateFilter::parse_block_number(&json!("9")), Some(9));
        assert_eq!(BlockStateFilter::parse_block_number(&json!(9)), Some(9));
        assert_eq!(BlockStateFilter::parse_block_number(&json!("invalid")), None);
    }
    
    #[test]
    fn test_block_state_filter_large_differences() {
        let block1 = json!("0x1000");
        let block2 = json!("0x1");
        
        // Large differences should not be equivalent even with high tolerance
        assert!(!BlockStateFilter::block_numbers_within_tolerance(&block1, &block2, 10));
    }
    
    #[test]
    fn test_error_message_filter_direct_error_object() {
        // Test when the response is directly an error object
        let error1 = json!({
            "message": "request beyond head block: requested 43063, head 1"
        });
        let error2 = json!({
            "message": "request beyond head block: requested 43063, head 0"
        });
        
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }
    
    #[test]
    fn test_error_message_filter_no_head_pattern() {
        let error1 = json!({
            "error": {
                "message": "insufficient funds"
            }
        });
        let error2 = json!({
            "error": {
                "message": "insufficient funds"
            }
        });
        
        // Should be equivalent (exact match)
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
        
        let error3 = json!({
            "error": {
                "message": "different error"
            }
        });
        
        // Should not be equivalent
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error3, 5));
    }
    
    #[test]
    fn test_error_message_filter_with_successful_responses() {
        // Test that successful responses (without error field) are handled correctly
        let success1 = json!({
            "result": "0x9"
        });
        let success2 = json!({
            "result": "0x8"
        });
        
        // Should not be equivalent (different results)
        assert!(!ErrorMessageFilter::are_equivalent_errors(&success1, &success2, 5));
        
        // Should be equivalent (same results)
        assert!(ErrorMessageFilter::are_equivalent_errors(&success1, &success1, 5));
    }
    
    #[test]
    fn test_numeric_tolerance_filter_relative_tolerance() {
        // Test case from the gas price scenario: 15% difference
        let price1 = json!("0x1e925e89"); // 510,893,961 wei
        let price2 = json!("0x22f06c0a"); // 587,179,018 wei
        
        // Should be equivalent within 20% tolerance
        assert!(NumericToleranceFilter::numbers_within_relative_tolerance(&price1, &price2, 0.2));
        
        // Should not be equivalent within 10% tolerance
        assert!(!NumericToleranceFilter::numbers_within_relative_tolerance(&price1, &price2, 0.1));
    }
    
    #[test]
    fn test_numeric_tolerance_filter_relative_tolerance_edge_cases() {
        // Test with zero values
        let zero1 = json!("0x0");
        let zero2 = json!("0x0");
        assert!(NumericToleranceFilter::numbers_within_relative_tolerance(&zero1, &zero2, 0.1));
        
        // Test with one zero value
        let zero = json!("0x0");
        let non_zero = json!("0x10");
        assert!(!NumericToleranceFilter::numbers_within_relative_tolerance(&zero, &non_zero, 0.1));
        
        // Test with very small values
        let small1 = json!("0x1"); // 1 wei
        let small2 = json!("0x2"); // 2 wei - 50% difference relative to larger value
        assert!(NumericToleranceFilter::numbers_within_relative_tolerance(&small1, &small2, 1.0));
        assert!(NumericToleranceFilter::numbers_within_relative_tolerance(&small1, &small2, 0.5)); // Exactly 50%
        assert!(!NumericToleranceFilter::numbers_within_relative_tolerance(&small1, &small2, 0.4)); // Less than 50%
    }
    
    #[test]
    fn test_numeric_tolerance_filter_relative_vs_absolute() {
        // Test that relative tolerance works for large numbers where absolute tolerance fails
        let large1 = json!("1000000000"); // 1 billion
        let large2 = json!("1100000000"); // 1.1 billion - 10% difference
        
        // Should be equivalent with 20% relative tolerance
        assert!(NumericToleranceFilter::numbers_within_relative_tolerance(&large1, &large2, 0.2));
        
        // Should not be equivalent with small absolute tolerance
        assert!(!NumericToleranceFilter::numbers_within_tolerance(&large1, &large2, 1000.0));
    }
    
    #[test]
    fn test_error_message_filter_eth_fee_history_validation_differences() {
        // Test case from solution_1755019716198.json - different validation error messages
        let error1 = json!({
            "error": {
                "code": -32000,
                "message": "invalid reward percentile: #1:1.000000 >= #2:1.000000"
            },
            "id": "",
            "jsonrpc": "2.0"
        });
        let error2 = json!({
            "error": {
                "code": -32000,
                "message": "invalid reward percentile: over the query limit 100"
            },
            "id": "",
            "jsonrpc": "2.0"
        });

        // These should NOT be equivalent - they represent different validation logic
        // This is a legitimate differential behavior, not a false positive
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 100));
    }

    #[test]
    fn test_error_message_filter_transaction_indexing_false_positive() {
        // Test case from solution_1768143292135.json
        // "transaction not found" vs "transaction indexing is in progress"
        let error1 = json!({
            "error": {
                "code": -32000,
                "message": "transaction not found"
            },
            "id": 1468017881,
            "jsonrpc": "2.0"
        });
        let error2 = json!({
            "error": {
                "code": -32000,
                "data": "transaction indexing is in progress",
                "message": "transaction indexing is in progress"
            },
            "id": 1468017881,
            "jsonrpc": "2.0"
        });

        // These should be equivalent - both indicate transaction unavailable
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }

    #[test]
    fn test_error_message_filter_base_fee_false_positive() {
        // Test case from solution_1768143712139.json
        // Different baseFee values in eth_estimateGas error
        let error1 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 0 gas: max fee per gas less than block base fee: address 0x0000000000000000000000000000000000000000, maxFeePerGas: 53301, baseFee: 76704"
            },
            "id": null,
            "jsonrpc": "2.0"
        });
        let error2 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 0 gas: max fee per gas less than block base fee: address 0x0000000000000000000000000000000000000000, maxFeePerGas: 53301, baseFee: 87661"
            },
            "id": null,
            "jsonrpc": "2.0"
        });

        // These should be equivalent - only baseFee differs (dynamic block data)
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }

    #[test]
    fn test_error_message_filter_base_fee_normalization() {
        // Test the normalize_error_message function directly for baseFee
        let msg1 = "failed with 0 gas: max fee per gas less than block base fee: address 0x0000..., maxFeePerGas: 53301, baseFee: 76704";
        let msg2 = "failed with 0 gas: max fee per gas less than block base fee: address 0x0000..., maxFeePerGas: 53301, baseFee: 87661";

        let normalized1 = ErrorMessageFilter::normalize_error_message(msg1);
        let normalized2 = ErrorMessageFilter::normalize_error_message(msg2);

        // Both should have baseFee normalized to "baseFee: X"
        assert!(normalized1.contains("baseFee: X"));
        assert!(normalized2.contains("baseFee: X"));
        assert_eq!(normalized1, normalized2);
    }

    #[test]
    fn test_error_message_filter_transaction_indexing_normalization() {
        // Test the normalize_error_message function directly for transaction indexing
        let msg1 = "transaction not found";
        let msg2 = "transaction indexing is in progress";
        let msg3 = "transaction indexing in progress";

        let normalized1 = ErrorMessageFilter::normalize_error_message(msg1);
        let normalized2 = ErrorMessageFilter::normalize_error_message(msg2);
        let normalized3 = ErrorMessageFilter::normalize_error_message(msg3);

        // All should be normalized to "transaction unavailable"
        assert_eq!(normalized1, "transaction unavailable");
        assert_eq!(normalized2, "transaction unavailable");
        assert_eq!(normalized3, "transaction unavailable");
    }

    #[test]
    fn test_error_message_filter_is_transaction_indexing_message() {
        // Test the helper function
        assert!(ErrorMessageFilter::is_transaction_indexing_message("transaction not found"));
        assert!(ErrorMessageFilter::is_transaction_indexing_message("transaction indexing is in progress"));
        assert!(ErrorMessageFilter::is_transaction_indexing_message("transaction indexing in progress"));

        // Should NOT match other error messages
        assert!(!ErrorMessageFilter::is_transaction_indexing_message("insufficient funds"));
        assert!(!ErrorMessageFilter::is_transaction_indexing_message("invalid nonce"));
    }

    #[test]
    fn test_error_message_filter_gas_estimate_false_positive() {
        // Test case from solution_1768149571348.json
        // Different gas estimation values in error messages
        let error1 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 38806936 gas: insufficient funds for gas * price + value: address 0x0000000000000000000000000000000000000000 have 1 want 57276"
            },
            "id": "id-970244003",
            "jsonrpc": "2.0"
        });
        let error2 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 38769040 gas: insufficient funds for gas * price + value: address 0x0000000000000000000000000000000000000000 have 1 want 57276"
            },
            "id": "id-970244003",
            "jsonrpc": "2.0"
        });

        // These should be equivalent - only gas estimate differs (non-deterministic)
        assert!(ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }

    #[test]
    fn test_error_message_filter_gas_estimate_normalization() {
        // Test the normalize_error_message function directly for gas estimates
        let msg1 = "failed with 38806936 gas: insufficient funds for gas * price + value: address 0x0000000000000000000000000000000000000000 have 1 want 57276";
        let msg2 = "failed with 38769040 gas: insufficient funds for gas * price + value: address 0x0000000000000000000000000000000000000000 have 1 want 57276";
        let msg3 = "failed with 12345 gas: insufficient funds for gas * price + value: address 0x0000000000000000000000000000000000000000 have 1 want 57276";

        let normalized1 = ErrorMessageFilter::normalize_error_message(msg1);
        let normalized2 = ErrorMessageFilter::normalize_error_message(msg2);
        let normalized3 = ErrorMessageFilter::normalize_error_message(msg3);

        // All should have gas normalized to "failed with X gas"
        assert!(normalized1.contains("failed with X gas"));
        assert!(normalized2.contains("failed with X gas"));
        assert!(normalized3.contains("failed with X gas"));
        assert_eq!(normalized1, normalized2);
        assert_eq!(normalized2, normalized3);
    }

    #[test]
    fn test_error_message_filter_contains_gas_estimate() {
        // Test the helper function
        assert!(ErrorMessageFilter::contains_gas_estimate("failed with 38806936 gas: insufficient funds"));
        assert!(ErrorMessageFilter::contains_gas_estimate("failed with 100 gas: error"));
        assert!(ErrorMessageFilter::contains_gas_estimate("execution failed with 5000 gas"));

        // Should NOT match other error messages
        assert!(!ErrorMessageFilter::contains_gas_estimate("insufficient funds"));
        assert!(!ErrorMessageFilter::contains_gas_estimate("invalid nonce"));
        assert!(!ErrorMessageFilter::contains_gas_estimate("gas price too low"));  // doesn't match "failed with" pattern
    }

    #[test]
    fn test_error_message_filter_gas_estimate_different_errors() {
        // Ensure gas estimation filtering doesn't merge different error types
        let error1 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 38806936 gas: insufficient funds"
            },
            "id": "1",
            "jsonrpc": "2.0"
        });
        let error2 = json!({
            "error": {
                "code": -32000,
                "message": "failed with 38769040 gas: nonce too low"
            },
            "id": "1",
            "jsonrpc": "2.0"
        });

        // These should NOT be equivalent - different error types
        assert!(!ErrorMessageFilter::are_equivalent_errors(&error1, &error2, 5));
    }

    #[test]
    fn test_error_message_filter_null_vs_indexing_error() {
        // Test case from solution_1768385745133.json
        // This is the CRITICAL test for eth_getTransactionReceipt false positive
        // One node returns null (tx not found), other returns indexing error
        let success_with_null = json!({
            "id": "id-1826041307",
            "jsonrpc": "2.0",
            "result": null
        });
        let indexing_error = json!({
            "error": {
                "code": -32000,
                "data": "transaction indexing is in progress",
                "message": "transaction indexing is in progress"
            },
            "id": "id-1826041307",
            "jsonrpc": "2.0"
        });

        // These MUST be equivalent - both indicate transaction unavailable
        // null result = tx not found
        // indexing error = tx not available yet due to indexing
        assert!(ErrorMessageFilter::are_equivalent_errors(&success_with_null, &indexing_error, 5));

        // Test reverse order too
        assert!(ErrorMessageFilter::are_equivalent_errors(&indexing_error, &success_with_null, 5));
    }

    #[test]
    fn test_error_message_filter_null_vs_non_indexing_error() {
        // Ensure null result is NOT equivalent to non-indexing errors
        let success_with_null = json!({
            "id": "1",
            "jsonrpc": "2.0",
            "result": null
        });
        let other_error = json!({
            "error": {
                "code": -32000,
                "message": "insufficient funds"
            },
            "id": "1",
            "jsonrpc": "2.0"
        });

        // These should NOT be equivalent - insufficient funds is a real error
        assert!(!ErrorMessageFilter::are_equivalent_errors(&success_with_null, &other_error, 5));
    }

    #[test]
    fn test_error_message_filter_transaction_not_found_variations() {
        // Test all variations of transaction indexing messages
        let null_result = json!({"result": null, "id": 1, "jsonrpc": "2.0"});
        let not_found = json!({
            "error": {"code": -32000, "message": "transaction not found"},
            "id": 1,
            "jsonrpc": "2.0"
        });
        let indexing_progress = json!({
            "error": {"code": -32000, "message": "transaction indexing is in progress"},
            "id": 1,
            "jsonrpc": "2.0"
        });
        let indexing = json!({
            "error": {"code": -32000, "message": "indexing in progress"},
            "id": 1,
            "jsonrpc": "2.0"
        });

        // All combinations should be equivalent (all mean tx unavailable)
        assert!(ErrorMessageFilter::are_equivalent_errors(&null_result, &not_found, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&null_result, &indexing_progress, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&null_result, &indexing, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&not_found, &indexing_progress, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&not_found, &indexing, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&indexing_progress, &indexing, 5));
    }

    #[test]
    fn test_error_message_filter_debug_dumpBlock_false_positive() {
        // Test case from solution_1768386513370.json
        // This is the CRITICAL test for debug_dumpBlock false positive
        // One node returns successful state dump, other returns "missing trie node" error
        let success_with_state = json!({
            "id": 13079213797600506725u64,
            "jsonrpc": "2.0",
            "result": {
                "accounts": {},
                "root": "f81d6641456be608391293cf20f24e75002f5d765fde8064c2efe2fd383146df"
            }
        });
        let state_unavailable = json!({
            "error": {
                "code": -32000,
                "message": "missing trie node f81d6641456be608391293cf20f24e75002f5d765fde8064c2efe2fd383146df (path ) state 0xf81d6641456be608391293cf20f24e75002f5d765fde8064c2efe2fd383146df is not available"
            },
            "id": 13079213797600506725u64,
            "jsonrpc": "2.0"
        });

        // These MUST be equivalent - both cases of state availability
        // success = state available
        // error = state not available due to pruning/config
        // This is environmental, not behavioral
        assert!(ErrorMessageFilter::are_equivalent_errors(&success_with_state, &state_unavailable, 5));

        // Test reverse order too
        assert!(ErrorMessageFilter::are_equivalent_errors(&state_unavailable, &success_with_state, 5));
    }

    #[test]
    fn test_error_message_filter_is_state_unavailability_message() {
        // Test the helper function
        assert!(ErrorMessageFilter::is_state_unavailability_message(
            "missing trie node f81d6641... state is not available"
        ));
        assert!(ErrorMessageFilter::is_state_unavailability_message(
            "state 0x123... not available"
        ));
        assert!(ErrorMessageFilter::is_state_unavailability_message(
            "state pruned"
        ));
        assert!(ErrorMessageFilter::is_state_unavailability_message(
            "state not found"
        ));
        assert!(ErrorMessageFilter::is_state_unavailability_message(
            "database not found"
        ));

        // Should NOT match other error messages
        assert!(!ErrorMessageFilter::is_state_unavailability_message("insufficient funds"));
        assert!(!ErrorMessageFilter::is_state_unavailability_message("invalid nonce"));
        assert!(!ErrorMessageFilter::is_state_unavailability_message("gas too low"));
    }

    #[test]
    fn test_error_message_filter_state_unavailability_variations() {
        // Test various state unavailability error messages are all equivalent
        let missing_trie = json!({
            "error": {"code": -32000, "message": "missing trie node 0x123..."},
            "id": 1,
            "jsonrpc": "2.0"
        });
        let state_not_available = json!({
            "error": {"code": -32000, "message": "state 0x456... is not available"},
            "id": 1,
            "jsonrpc": "2.0"
        });
        let state_pruned = json!({
            "error": {"code": -32000, "message": "state pruned"},
            "id": 1,
            "jsonrpc": "2.0"
        });
        let database_not_found = json!({
            "error": {"code": -32000, "message": "database not found"},
            "id": 1,
            "jsonrpc": "2.0"
        });

        // All combinations should be equivalent (all mean state unavailable)
        assert!(ErrorMessageFilter::are_equivalent_errors(&missing_trie, &state_not_available, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&missing_trie, &state_pruned, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&missing_trie, &database_not_found, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&state_not_available, &state_pruned, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&state_not_available, &database_not_found, 5));
        assert!(ErrorMessageFilter::are_equivalent_errors(&state_pruned, &database_not_found, 5));
    }

    #[test]
    fn test_error_message_filter_state_vs_non_state_error() {
        // Ensure state unavailability errors are NOT equivalent to non-state errors
        let state_error = json!({
            "error": {
                "code": -32000,
                "message": "missing trie node 0x123... state not available"
            },
            "id": 1,
            "jsonrpc": "2.0"
        });
        let other_error = json!({
            "error": {
                "code": -32000,
                "message": "insufficient funds"
            },
            "id": 1,
            "jsonrpc": "2.0"
        });

        // These should NOT be equivalent - insufficient funds is a real error
        assert!(!ErrorMessageFilter::are_equivalent_errors(&state_error, &other_error, 5));
    }
}