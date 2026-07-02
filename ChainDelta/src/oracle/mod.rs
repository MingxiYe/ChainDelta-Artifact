pub mod config;
pub mod filters;
pub mod response_parser;

use serde_json::Value;
use libafl::inputs::HasTargetBytes;
use self::config::OracleConfig;

#[derive(Debug)]
pub struct ResponseOracle {
    config: OracleConfig,
}

impl ResponseOracle {
    pub fn new(config: OracleConfig) -> Self {
        Self { config }
    }
    
    /// Simplified: Just do direct comparison of responses
    pub fn responses_differ<I>(&self, 
                              _input: &I, 
                              response1: &Value, 
                              response2: &Value) -> bool 
    where
        I: HasTargetBytes,
    {
        // Direct comparison - no filtering
        response1 != response2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_direct_comparison() {
        use crate::inputs::rpc_input::JsonRpcInput;
        
        let oracle = ResponseOracle::new(OracleConfig::default());
        
        // Create a dummy input
        let input = JsonRpcInput::new("test_method".to_string(), vec![], json!(1));
        
        // Test identical responses
        let response1 = json!({
            "result": "0x9"
        });
        let response2 = json!({
            "result": "0x9"
        });
        assert!(!oracle.responses_differ(&input, &response1, &response2));
        
        // Test different responses
        let response3 = json!({
            "result": "0x8"
        });
        assert!(oracle.responses_differ(&input, &response1, &response3));
        
        // Test error vs success
        let error_response = json!({
            "error": {
                "code": -32602,
                "message": "Invalid params"
            }
        });
        assert!(oracle.responses_differ(&input, &response1, &error_response));
    }
}