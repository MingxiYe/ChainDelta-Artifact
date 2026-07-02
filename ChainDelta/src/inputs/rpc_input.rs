use libafl::{
    corpus::CorpusId,
    inputs::{HasTargetBytes, Input},
    Error,
};
use libafl_bolts::ownedref::OwnedSlice;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fmt::Debug, fs, path::Path};

// Structured JSON-RPC call representation
#[derive(Debug, Clone, Hash, Serialize, Deserialize)]
pub struct JsonRpcInput {
    pub jsonrpc: String,
    pub method: String,
    pub params: Vec<Value>,
    pub id: Value,
}

impl Input for JsonRpcInput {
    fn generate_name(&self, idx: Option<CorpusId>) -> String {
        // Keep names simple for now
        format!("json_rpc_input_{}", idx.map_or(0, |id| id.0))
    }

    // Implement `from_file` matching the trait definition
    fn from_file<P>(path: P) -> Result<Self, Error>
    where
        P: AsRef<Path>,
    {
        let path_ref = path.as_ref();
        let json_string = fs::read_to_string(path_ref).map_err(|e| {
            Error::illegal_argument(format!(
                "Failed to read input file {:?}: {}",
                path_ref, e
            ))
        })?;

        // Parse JSON and convert to structured format
        let json_value: Value = serde_json::from_str(&json_string).map_err(|e| {
            Error::illegal_argument(format!(
                "Failed to parse JSON from file {:?}: {}",
                path_ref, e
            ))
        })?;

        Self::from_json_value(json_value)
    }

    // Implement `to_file` matching the trait definition
    fn to_file<P>(&self, path: P) -> Result<(), Error>
    where
        P: AsRef<Path>,
    {
        let path_ref = path.as_ref();
        let json_string = self.to_json_string().map_err(|e| {
            Error::illegal_argument(format!(
                "Failed to serialize JSON for file {:?}: {}",
                path_ref, e
            ))
        })?;
        
        fs::write(path_ref, &json_string).map_err(|e| {
            Error::illegal_argument(format!(
                "Failed to write input file {:?}: {}",
                path_ref, e
            ))
        })
    }
}

impl HasTargetBytes for JsonRpcInput {
    fn target_bytes(&self) -> OwnedSlice<'_, u8> {
        // Serialize to JSON string for target bytes
        let json_string = self.to_json_string().unwrap_or_else(|_| "{}".to_string());
        OwnedSlice::from(json_string.into_bytes())
    }
}

impl JsonRpcInput {
    pub fn new(method: String, params: Vec<Value>, id: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            method,
            params,
            id,
        }
    }

    pub fn from_json_value(value: Value) -> Result<Self, Error> {
        if let Value::Object(map) = value {
            let jsonrpc = map.get("jsonrpc")
                .and_then(|v| v.as_str())
                .unwrap_or("2.0")
                .to_string();
            
            let method = map.get("method")
                .and_then(|v| v.as_str())
                .ok_or_else(|| Error::illegal_argument("Missing 'method' field"))?
                .to_string();
            
            let params = map.get("params")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_else(Vec::new);
            
            let id = map.get("id")
                .cloned()
                .unwrap_or(Value::Null);
            
            Ok(Self { jsonrpc, method, params, id })
        } else {
            Err(Error::illegal_argument("JSON-RPC input must be an object"))
        }
    }

    pub fn to_json_string(&self) -> Result<String, serde_json::Error> {
        let value = serde_json::json!({
            "jsonrpc": self.jsonrpc,
            "method": self.method,
            "params": self.params,
            "id": self.id
        });
        serde_json::to_string_pretty(&value)
    }

    pub fn to_json_value(&self) -> Value {
        serde_json::json!({
            "jsonrpc": self.jsonrpc,
            "method": self.method,
            "params": self.params,
            "id": self.id
        })
    }

    // Legacy compatibility method
    pub fn set_json_string(&mut self, new_json_string: String) -> Result<(), Error> {
        let json_value: Value = serde_json::from_str(&new_json_string).map_err(|e| {
            Error::illegal_argument(format!("Failed to parse JSON: {}", e))
        })?;
        let new_input = Self::from_json_value(json_value)?;
        *self = new_input;
        Ok(())
    }

    // Legacy compatibility method
    pub fn get_json_string(&self) -> Result<String, serde_json::Error> {
        self.to_json_string()
    }
}