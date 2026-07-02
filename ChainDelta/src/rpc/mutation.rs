use crate::{
    inputs::mutator::RandExtHelper,
    rpc::spec::{rand_below, ParamType, RpcDataContext},
};
use libafl_bolts::rands::Rand;
use rand_core::RngCore;
use serde_json::{json, Number, Value};

// Mutation probability constants
const MAX_RECURSION_LEVEL: u32 = 7;
const INTERESTING_VALUE_CHANCE: usize = 25; // 25%
const HEX_INTERESTING_CHANCE: usize = 20; // 20%
// const BLOCK_TAG_CHANCE: usize = 15; // 15% - unused
const STRING_EXPANSION_CHANCE: usize = 60; // 60%
const LARGE_ARRAY_CHANCE: usize = 10; // 10%
const MODERATE_ARRAY_CHANCE: usize = 25; // 25%

// Size constants
const LARGE_ARRAY_MIN: usize = 100;
const LARGE_ARRAY_MAX: usize = 200;
const MODERATE_EXPANSION_MIN: usize = 10;
const MODERATE_EXPANSION_MAX: usize = 50;
const MAX_STRING_CHARS: usize = 256;

/// Trait for mutating a serde_json::Value based on a ParamType.
pub trait ParameterMutator<R: Rand + RngCore + RandExtHelper> {
    fn mutate(&self, rng: &mut R, param_type: &ParamType, value: &mut Value, level: u32, context: &RpcDataContext) -> bool;
}

/// Main dispatcher for parameter mutation based on ParamType.
pub fn mutate_param_value<R: Rand + RngCore + RandExtHelper>(
    rng: &mut R,
    param_type: &ParamType,
    value: &mut Value,
    level: u32,
    context: &RpcDataContext,
) -> bool {
    if level > MAX_RECURSION_LEVEL { return false; }

    match param_type {
        ParamType::Address => AddressMutator.mutate(rng, param_type, value, level, context),
        ParamType::Uint | ParamType::UintDecimal | ParamType::UintHex => UintMutator.mutate(rng, param_type, value, level, context),
        ParamType::Data(_) | ParamType::Bytes(_) => DataBytesMutator.mutate(rng, param_type, value, level, context),
        ParamType::Bool => BoolMutator.mutate(rng, param_type, value, level, context),
        ParamType::String => StringMutator.mutate(rng, param_type, value, level, context),
        ParamType::BlockTag => BlockTagMutator.mutate(rng, param_type, value, level, context),
        ParamType::Hash => HashMutator.mutate(rng, param_type, value, level, context),
        ParamType::PercentileArray => PercentileArrayMutator.mutate(rng, param_type, value, level, context),
        ParamType::BlockCount => BlockCountMutator.mutate(rng, param_type, value, level, context),
        ParamType::TracerName => TracerNameMutator.mutate(rng, param_type, value, level, context),
        ParamType::TxCallObject | ParamType::TxSendObject | ParamType::TraceConfigObject => {
            ObjectMutator.mutate(rng, param_type, value, level, context)
        }
        ParamType::Array(types) => ArrayMutator.mutate_typed_array(rng, types, value, level, context),
        ParamType::Object(_fields) => ObjectMutator.mutate(rng, param_type, value, level, context),
        ParamType::Optional(inner_type) => {
            if value.is_null() && rand_below(rng, 4) == 0 {
                // Convert null to actual value occasionally
                let new_value = crate::rpc::generator::generate_param_value(rng, inner_type, level, context);
                *value = new_value;
                true
            } else if !value.is_null() && rand_below(rng, 8) == 0 {
                // Convert to null occasionally
                *value = json!(null);
                true
            } else if !value.is_null() {
                // Mutate the actual value
                mutate_param_value(rng, inner_type, value, level, context)
            } else {
                false
            }
        }
    }
}

// --- Concrete Mutator Implementations ---

struct AddressMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for AddressMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        if let Value::String(s) = value {
            let choice = rand_below(rng, 100);
            if choice < INTERESTING_VALUE_CHANCE && !context.interesting_hex_values.is_empty() {
                *s = context.interesting_hex_values[rand_below(rng, context.interesting_hex_values.len())].to_string();
            } else if choice < 50 {
                // Generate new random address
                *s = "0x".to_string();
                for _ in 0..40 {
                    s.push(std::char::from_digit(rand_below(rng, 16) as u32, 16).unwrap_or('0'));
                }
            } else {
                // Bit flip in existing address
                if s.len() > 2 {
                    if let Ok(mut bytes) = hex::decode(&s[2..]) {
                        if !bytes.is_empty() {
                            let byte_index = rand_below(rng, bytes.len());
                            bytes[byte_index] ^= 1 << rand_below(rng, 8);
                            *s = format!("0x{}", hex::encode(bytes));
                        }
                    }
                }
            }
            true
        } else {
            false
        }
    }
}

struct UintMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for UintMutator {
    fn mutate(&self, rng: &mut R, param_type: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        let choice = rand_below(rng, 100);
        if choice < INTERESTING_VALUE_CHANCE && !context.interesting_numbers.is_empty() {
            let replacement = context.interesting_numbers[rand_below(rng, context.interesting_numbers.len())].clone();
            if let Some(num) = replacement.as_number() {
                *value = match param_type {
                    ParamType::UintDecimal => Value::Number(num.clone()),
                    _ => json!(format!("0x{:x}", num.as_u64().unwrap_or(0))),
                };
                return true;
            }
        }
        
        let new_val = match rand_below(rng, 6) {
            0 => rand_below(rng, 100) as u64,
            1 => rng.next_u64() % 10000,
            2 => 0,
            3 => 1,
            4 => u64::MAX,
            _ => {
                // Modify existing value if it's a number
                if let Value::Number(n) = value {
                    let delta = (rand_below(rng, 1000) + 1) as u64;
                    if let Some(val) = n.as_u64() {
                        if rand_below(rng, 2) == 0 {
                            val.wrapping_add(delta)
                        } else {
                            val.wrapping_sub(delta)
                        }
                    } else {
                        rng.next_u64() % 0x10000
                    }
                } else {
                    rng.next_u64() % 0x10000
                }
            },
        };
        
        *value = match param_type {
            ParamType::UintDecimal => json!(new_val),
            _ => json!(format!("0x{:x}", new_val)),
        };
        true
    }
}

struct DataBytesMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for DataBytesMutator {
    fn mutate(&self, rng: &mut R, param_type: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        if let Value::String(s) = value {
            if !(s.starts_with("0x") || s.starts_with("0X")) {
                return false;
            }

            let choice = rand_below(rng, 100);
            if choice < HEX_INTERESTING_CHANCE && !context.interesting_hex_values.is_empty() {
                *s = context.interesting_hex_values[rand_below(rng, context.interesting_hex_values.len())].to_string();
            } else if choice < 50 {
                // Generate new bytes with length based on ParamType
                let byte_len = match param_type {
                    ParamType::Data(Some(len)) | ParamType::Bytes(Some(len)) => *len,
                    _ => {
                        let lengths = [0, 1, 2, 4, 8, 16, 20, 32, 64, 128];
                        lengths[rand_below(rng, lengths.len())]
                    }
                };
                let prefix = if s.starts_with("0X") { "0X" } else { "0x" };
                let mut bytes = vec![0u8; byte_len];
                rng.fill_bytes(&mut bytes);
                *s = format!("{}{}", prefix, hex::encode(bytes));
            } else {
                // Bit flip in existing bytes
                if s.len() > 2 {
                    if let Ok(mut bytes) = hex::decode(&s[2..]) {
                        if !bytes.is_empty() {
                            let byte_index = rand_below(rng, bytes.len());
                            bytes[byte_index] ^= 1 << rand_below(rng, 8);
                            *s = format!("{}{}", &s[..2], hex::encode(bytes));
                        } else {
                            *s = format!("{}00", &s[..2]);
                        }
                    } else {
                        *s = "0x00".to_string();
                    }
                } else {
                    *s = "0x01".to_string();
                }
            }
            true
        } else {
            false
        }
    }
}

struct StringMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for StringMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        if let Value::String(s) = value {
            // Skip hex strings - they should be handled by DataBytesMutator
            if s.starts_with("0x") || s.starts_with("0X") {
                return false;
            }

            let choice = rand_below(rng, 100);
            if choice < INTERESTING_VALUE_CHANCE && !context.interesting_strings.is_empty() {
                *s = context.interesting_strings[rand_below(rng, context.interesting_strings.len())].to_string();
            } else if choice < STRING_EXPANSION_CHANCE {
                let new_len = rand_below(rng, s.chars().count().max(1) * 2 + 10);
                *s = (0..new_len).map(|_| rng.next_char()).collect();
            } else {
                let mut chars: Vec<char> = s.chars().collect();
                if chars.is_empty() {
                    if rand_below(rng, 2) == 0 {
                        chars.push(rng.next_char());
                    } else {
                        return false;
                    }
                } else {
                    let idx = rand_below(rng, chars.len());
                    match rand_below(rng, 3) {
                        0 if chars.len() < MAX_STRING_CHARS => chars.insert(idx, rng.next_char()),
                        1 => { chars.remove(idx); }
                        _ => { chars[idx] = rng.next_char(); }
                    }
                }
                *s = chars.into_iter().collect();
            }
            true
        } else {
            false
        }
    }
}

struct BlockTagMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for BlockTagMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        let choice = rand_below(rng, context.block_tags.len() + 3);
        if choice < context.block_tags.len() {
            *value = json!(context.block_tags[choice]);
        } else {
            // Generate hex block number
            let block_num = rand_below(rng, 0x1000000) as u64;
            *value = json!(format!("0x{:x}", block_num));
        }
        true
    }
}

struct HashMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for HashMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, context: &RpcDataContext) -> bool {
        if let Value::String(s) = value {
            let choice = rand_below(rng, 100);
            if choice < HEX_INTERESTING_CHANCE && !context.interesting_hex_values.is_empty() {
                *s = context.interesting_hex_values[rand_below(rng, context.interesting_hex_values.len())].to_string();
            } else if choice < 50 {
                // Generate new 32-byte hash
                let mut bytes = [0u8; 32];
                rng.fill_bytes(&mut bytes);
                *s = format!("0x{}", hex::encode(bytes));
            } else {
                // Bit flip in existing hash
                if s.len() > 2 {
                    if let Ok(mut bytes) = hex::decode(&s[2..]) {
                        if !bytes.is_empty() {
                            let byte_index = rand_below(rng, bytes.len());
                            bytes[byte_index] ^= 1 << rand_below(rng, 8);
                            *s = format!("0x{}", hex::encode(bytes));
                        }
                    }
                }
            }
            true
        } else {
            false
        }
    }
}

struct PercentileArrayMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for PercentileArrayMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, _context: &RpcDataContext) -> bool {
        if let Value::Array(arr) = value {
            let choice = rand_below(rng, 100);
            if choice < 30 {
                // Add new percentile
                let new_pct = rand_below(rng, 101) as u64;
                arr.push(json!(new_pct));
            } else if choice < 50 && !arr.is_empty() {
                // Remove a percentile
                arr.remove(rand_below(rng, arr.len()));
            } else if choice < 70 && !arr.is_empty() {
                // Mutate existing percentile
                let idx = rand_below(rng, arr.len());
                arr[idx] = json!(rand_below(rng, 101));
            } else {
                // Large array expansion for boundary testing
                let target_size = LARGE_ARRAY_MIN + rand_below(rng, LARGE_ARRAY_MAX - LARGE_ARRAY_MIN + 1);
                while arr.len() < target_size {
                    arr.push(json!(rand_below(rng, 101)));
                }
            }
            
            // Sort to maintain order
            let mut percentiles: Vec<u64> = arr.iter()
                .filter_map(|v| v.as_number()?.as_u64())
                .filter(|&val| val <= 100)
                .collect();
            percentiles.sort_unstable();
            
            arr.clear();
            for val in percentiles {
                arr.push(json!(val));
            }
            true
        } else {
            false
        }
    }
}

struct BlockCountMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for BlockCountMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, _context: &RpcDataContext) -> bool {
        let new_count = match rand_below(rng, 6) {
            0 => 1,
            1 => rand_below(rng, 10) + 1,
            2 => rand_below(rng, 100) + 1,
            3 => 256,
            4 => 1024,
            _ => rand_below(rng, 1000) + 1,
        };
        *value = json!(new_count);
        true
    }
}

struct BoolMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for BoolMutator {
    fn mutate(&self, _rng: &mut R, _pt: &ParamType, value: &mut Value, _level: u32, _context: &RpcDataContext) -> bool {
        if let Value::Bool(b) = value {
            *b = !*b;
            true
        } else {
            false
        }
    }
}

struct ArrayMutator;
impl ArrayMutator {
    fn mutate_typed_array<R: Rand + RngCore + RandExtHelper>(
        &self,
        rng: &mut R,
        types: &[ParamType],
        value: &mut Value,
        level: u32,
        context: &RpcDataContext,
    ) -> bool {
        if let Value::Array(arr) = value {
            let choice = rand_below(rng, 100);
            
            if choice < LARGE_ARRAY_CHANCE {
                // Large array expansion for boundary testing
                let target_size = LARGE_ARRAY_MIN + rand_below(rng, LARGE_ARRAY_MAX - LARGE_ARRAY_MIN + 1);
                while arr.len() < target_size && !types.is_empty() {
                    let type_idx = rand_below(rng, types.len());
                    let new_val = crate::rpc::generator::generate_param_value(rng, &types[type_idx], level + 1, context);
                    arr.push(new_val);
                }
                return true;
            }
            
            if choice < MODERATE_ARRAY_CHANCE {
                // Moderate expansion
                let expansion_size = MODERATE_EXPANSION_MIN + rand_below(rng, MODERATE_EXPANSION_MAX - MODERATE_EXPANSION_MIN + 1);
                for _ in 0..expansion_size {
                    if !types.is_empty() {
                        let type_idx = rand_below(rng, types.len());
                        let new_val = crate::rpc::generator::generate_param_value(rng, &types[type_idx], level + 1, context);
                        arr.push(new_val);
                    }
                }
                return true;
            }
            
            // Standard mutations
            self.apply_standard_mutations(rng, arr, types, level, context)
        } else {
            false
        }
    }
    
    fn apply_standard_mutations<R: Rand + RngCore + RandExtHelper>(
        &self,
        rng: &mut R,
        arr: &mut Vec<Value>,
        types: &[ParamType],
        level: u32,
        context: &RpcDataContext,
    ) -> bool {
        let choice = rand_below(rng, 100);
        
        if arr.is_empty() || choice < 35 {
            // Add element
            if !types.is_empty() {
                let type_idx = rand_below(rng, types.len());
                let new_val = crate::rpc::generator::generate_param_value(rng, &types[type_idx], level + 1, context);
                arr.insert(rand_below(rng, arr.len() + 1), new_val);
            }
        } else if choice < 55 && !arr.is_empty() {
            // Remove element
            arr.remove(rand_below(rng, arr.len()));
        } else if arr.len() > 1 && choice < 70 {
            // Swap elements
            let i1 = rand_below(rng, arr.len());
            let i2 = rand_below(rng, arr.len());
            if i1 != i2 {
                arr.swap(i1, i2);
            }
        } else if !arr.is_empty() && !types.is_empty() {
            // Mutate element based on its expected type
            let idx_to_mutate = rand_below(rng, arr.len());
            let type_idx = idx_to_mutate.min(types.len() - 1);
            return mutate_param_value(rng, &types[type_idx], &mut arr[idx_to_mutate], level + 1, context);
        } else {
            return false;
        }
        true
    }
}

impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for ArrayMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, level: u32, context: &RpcDataContext) -> bool {
        if let Value::Array(arr) = value {
            let choice = rand_below(rng, 100);
            
            if choice < LARGE_ARRAY_CHANCE {
                let target_size = LARGE_ARRAY_MIN + rand_below(rng, LARGE_ARRAY_MAX - LARGE_ARRAY_MIN + 1);
                while arr.len() < target_size {
                    let new_val = crate::rpc::generator::generate_param_value(rng, &ParamType::String, level + 1, context);
                    arr.push(new_val);
                }
                return true;
            }
            
            // Generic array mutations (no specific type information)
            let choice = rand_below(rng, 100);
            if arr.is_empty() || choice < 35 {
                let new_val = crate::rpc::generator::generate_param_value(rng, &ParamType::String, level + 1, context);
                arr.insert(rand_below(rng, arr.len() + 1), new_val);
            } else if choice < 55 && !arr.is_empty() {
                arr.remove(rand_below(rng, arr.len()));
            } else if arr.len() > 1 && choice < 70 {
                let i1 = rand_below(rng, arr.len());
                let i2 = rand_below(rng, arr.len());
                if i1 != i2 {
                    arr.swap(i1, i2);
                }
            } else if !arr.is_empty() {
                // Type confusion on existing element
                let idx_to_mutate = rand_below(rng, arr.len());
                return apply_type_confusion(rng, &mut arr[idx_to_mutate], context);
            } else {
                return false;
            }
            true
        } else {
            false
        }
    }
}


struct ObjectMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for ObjectMutator {
    fn mutate(&self, rng: &mut R, param_type: &ParamType, value: &mut Value, level: u32, context: &RpcDataContext) -> bool {
        if let Value::Object(map) = value {
            // Handle blob field mutations for transaction objects
            if matches!(param_type, ParamType::TxCallObject | ParamType::TxSendObject) {
                if rand_below(rng, 20) == 0 { // 5% chance for blob field mutations
                    if map.contains_key("maxFeePerBlobGas") || map.contains_key("blobVersionedHashes") {
                        // Remove blob fields to create non-blob transaction
                        map.remove("maxFeePerBlobGas");
                        map.remove("blobVersionedHashes"); 
                        map.remove("type");
                        map.remove("maxFeePerGas");
                        map.remove("maxPriorityFeePerGas");
                    } else {
                        // Add blob fields to create blob transaction
                        map.insert("type".to_string(), json!("0x3")); // BLOB_TX_TYPE
                        
                        // EIP-1559 fields required for gas estimation bug
                        map.insert("maxFeePerGas".to_string(), crate::rpc::generator::generate_param_value(rng, &ParamType::UintHex, level + 1, context));
                        map.insert("maxPriorityFeePerGas".to_string(), crate::rpc::generator::generate_param_value(rng, &ParamType::UintHex, level + 1, context));
                        map.insert("maxFeePerBlobGas".to_string(), crate::rpc::generator::generate_param_value(rng, &ParamType::UintHex, level + 1, context));
                        
                        // Generate 1-6 blob hashes
                        let blob_count = rand_below(rng, 6) + 1;
                        let mut hashes = Vec::new();
                        for _ in 0..blob_count {
                            let mut hash_bytes = [0u8; 32];
                            rng.fill_bytes(&mut hash_bytes);
                            hash_bytes[0] = 0x01; // Version byte
                            hashes.push(json!(format!("0x{}", hex::encode(hash_bytes))));
                        }
                        map.insert("blobVersionedHashes".to_string(), json!(hashes));
                    }
                    return true;
                }
            }
            
            let choice = rand_below(rng, 100);
            if map.is_empty() || choice < 20 {
                // Add new field
                let key: String = match param_type {
                    ParamType::TxCallObject | ParamType::TxSendObject => {
                        let object_fields = ["to", "from", "gas", "gasPrice", "value", "data", "nonce"];
                        object_fields[rand_below(rng, object_fields.len())].to_string()
                    }
                    ParamType::TraceConfigObject => {
                        let trace_fields = ["tracer", "timeout", "disableStack", "disableStorage", "enableMemory", "enableReturnData"];
                        trace_fields[rand_below(rng, trace_fields.len())].to_string()
                    }
                    _ => {
                        (0..rand_below(rng, 8) + 1)
                            .map(|_| rng.next_char())
                            .filter(|c| c.is_alphanumeric())
                            .collect()
                    }
                };
                if !key.is_empty() {
                    let field_type = self.get_field_type(&key, param_type);
                    let new_val = crate::rpc::generator::generate_param_value(rng, &field_type, level + 1, context);
                    map.insert(key, new_val);
                }
            } else if choice < 40 && !map.is_empty() {
                // Remove field
                if let Some(k) = map.keys().nth(rand_below(rng, map.len())).map(String::from) {
                    map.remove(&k);
                }
            } else if !map.is_empty() {
                // Mutate existing field
                if let Some(k) = map.keys().nth(rand_below(rng, map.len())).map(String::from) {
                    if let Some(v_mut) = map.get_mut(&k) {
                        let field_type = self.get_field_type(&k, param_type);
                        return mutate_param_value(rng, &field_type, v_mut, level + 1, context);
                    }
                }
            } else {
                return false;
            }
            true
        } else {
            false
        }
    }
}

impl ObjectMutator {
    fn get_field_type(&self, field_name: &str, param_type: &ParamType) -> ParamType {
        match param_type {
            ParamType::TxCallObject | ParamType::TxSendObject => {
                match field_name {
                    "to" | "from" => ParamType::Address,
                    "gas" | "gasPrice" | "value" | "nonce" => ParamType::Uint,
                    "data" => ParamType::Data(None),
                    _ => ParamType::String,
                }
            }
            ParamType::TraceConfigObject => {
                match field_name {
                    "disableStack" | "disableStorage" | "enableMemory" | "enableReturnData" => ParamType::Bool,
                    "timeout" => ParamType::String,
                    "tracer" => ParamType::TracerName,  // Use specialized tracer type
                    _ => ParamType::String,
                }
            }
            _ => ParamType::String,
        }
    }
}

// Helper function for type confusion when type inference fails
pub fn apply_type_confusion<R: Rand + RngCore + RandExtHelper>(
    rng: &mut R,
    value: &mut Value,
    context: &RpcDataContext,
) -> bool {
    let original_type_indicator = match value {
        Value::Null => 0,
        Value::Bool(_) => 1,
        Value::Number(_) => 2,
        Value::String(_) => 3,
        _ => return false,
    };

    let mut new_type_indicator = rand_below(rng, 4);
    if new_type_indicator == original_type_indicator && original_type_indicator != 0 {
        new_type_indicator = (new_type_indicator + 1) % 4;
    }

    match new_type_indicator {
        0 => *value = Value::Null,
        1 => *value = Value::Bool(rand_below(rng, 2) == 0),
        2 => *value = Value::Number(Number::from(rng.next_u32())),
        3 => {
            *value = Value::String(
                if !context.interesting_strings.is_empty() && rand_below(rng, 2) == 0 {
                    context.interesting_strings[rand_below(rng, context.interesting_strings.len())].to_string()
                } else {
                    (0..rand_below(rng, 10)).map(|_| crate::inputs::mutator::RandExtHelper::next_char(rng)).collect()
                },
            )
        }
        _ => unreachable!(),
    }
    true
}

// Helper function for null to primitive conversion
pub fn convert_null_to_primitive<R: Rand + RngCore + RandExtHelper>(
    rng: &mut R,
    value: &mut Value,
    context: &RpcDataContext,
) -> bool {
    if value.is_null() {
        match rand_below(rng, 4) {
            0 => *value = Value::Bool(rand_below(rng, 2) == 0),
            1 => *value = Value::Number(Number::from(rng.next_u32())),
            2 => {
                *value = Value::String(
                    if !context.interesting_strings.is_empty() && rand_below(rng, 2) == 0 {
                        context.interesting_strings[rand_below(rng, context.interesting_strings.len())].to_string()
                    } else {
                        (0..rand_below(rng, 5)).map(|_| crate::inputs::mutator::RandExtHelper::next_char(rng)).collect()
                    },
                )
            }
            _ => *value = json!([]),
        }
        true
    } else {
        false
    }
}

struct TracerNameMutator;
impl<R: Rand + RngCore + RandExtHelper> ParameterMutator<R> for TracerNameMutator {
    fn mutate(&self, rng: &mut R, _pt: &ParamType, value: &mut Value, _l: u32, _ctx: &RpcDataContext) -> bool {
        use crate::rpc::spec::NATIVE_TRACERS;
        
        if let Value::String(_) = value {
            // Bias toward flatCallTracer for PR #29623 testing
            let new_tracer = match rand_below(rng, 6) {
                0 | 1 => "flatCallTracer",  // 33% chance - prioritize for bug testing
                2 => "callTracer",          // 17% chance
                3 => "prestateTracer",      // 17% chance
                4 => "4byteTracer",         // 17% chance
                _ => NATIVE_TRACERS[rand_below(rng, NATIVE_TRACERS.len())], // 16% chance
            };
            *value = Value::String(new_tracer.to_string());
            return true;
        }
        false
    }
}
