// Response parser module - kept for potential future use but not actively used
#![allow(dead_code)]

use serde_json::Value;
use crate::inputs::rpc_input::JsonRpcInput;

pub struct ResponseParser;

impl ResponseParser {
    pub fn extract_block_type(input: &JsonRpcInput) -> Option<BlockType> {
        if input.method != "eth_getBlockByNumber" || input.params.is_empty() {
            return None;
        }
        
        match input.params[0].as_str()? {
            "latest" => Some(BlockType::Latest),
            "pending" => Some(BlockType::Pending),
            "earliest" => Some(BlockType::Earliest),
            block_num if block_num.starts_with("0x") => Some(BlockType::Specific),
            _ => None,
        }
    }
    
    pub fn extract_result_field(response: &Value) -> Option<&Value> {
        response.get("result")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BlockType {
    Latest,
    Pending, 
    Earliest,
    Specific,
}