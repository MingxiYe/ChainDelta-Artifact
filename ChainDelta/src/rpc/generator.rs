use crate::{
    rpc::spec::{ParamType, RpcDataContext, rand_below},
    inputs::mutator::RandExtHelper,
};
use libafl_bolts::rands::Rand;
use rand_core::RngCore;
use serde_json::{json, map::Map, Value};

// Generator constants
const MAX_RECURSION_LEVEL: u32 = 7;
const NULL_PROBABILITY: usize = 5; // 1/5 = 20% chance for Optional types
const INTERESTING_VALUE_PROBABILITY: usize = 4; // 1/4 = 25% chance
const SMALL_ARRAY_MAX_SIZE: usize = 10;
const DEFAULT_STRING_MAX_LEN: usize = 16;

/// Trait for generating a serde_json::Value based on a ParamType.
pub trait ParameterGenerator<R: Rand + RngCore + RandExtHelper> {
    fn generate(&self, rng: &mut R, param_type: &ParamType, level: u32, context: &RpcDataContext) -> Value;
}

/// A general dispatcher for parameter generation.
/// This can be a struct that holds instances of specific generators,
/// or it can be a collection of static methods/functions.
/// For simplicity here, we'll make `generate_param_value` a free function
/// in this module that dispatches based on `ParamType`.
pub fn generate_param_value<R: Rand + RngCore + RandExtHelper>(
    rng: &mut R,
    param_type: &ParamType,
    level: u32,
    context: &RpcDataContext,
) -> Value {
    if level > MAX_RECURSION_LEVEL { return json!(null); }

    match param_type {
        ParamType::Address => AddressGenerator.generate(rng, param_type, level, context),
        ParamType::Uint => UintGenerator.generate(rng, param_type, level, context),
        ParamType::UintDecimal => UintDecimalGenerator.generate(rng, param_type, level, context),
        ParamType::UintHex => UintHexGenerator.generate(rng, param_type, level, context),
        ParamType::PercentileArray => PercentileArrayGenerator.generate(rng, param_type, level, context),
        ParamType::BlockCount => BlockCountGenerator.generate(rng, param_type, level, context),
        ParamType::Data(_) | ParamType::Bytes(_) => DataBytesGenerator.generate(rng, param_type, level, context),
        ParamType::Bool => BoolGenerator.generate(rng, param_type, level, context),
        ParamType::String => StringGenerator.generate(rng, param_type, level, context),
        ParamType::BlockTag => BlockTagGenerator.generate(rng, param_type, level, context),
        ParamType::Hash => HashGenerator.generate(rng, param_type, level, context),
        ParamType::TxCallObject => TxCallObjectGenerator.generate(rng, param_type, level, context),
        ParamType::TxSendObject => TxSendObjectGenerator.generate(rng, param_type, level, context),
        ParamType::TraceConfigObject => TraceConfigObjectGenerator.generate(rng, param_type, level, context),
        ParamType::TracerName => TracerNameGenerator.generate(rng, param_type, level, context),
        ParamType::Array(types) => {
            let mut arr = Vec::new();
            for pt in types {
                arr.push(generate_param_value(rng, pt, level + 1, context));
            }
            json!(arr)
        }
        ParamType::Object(fields) => {
            let mut map = Map::new();
            for (key, pt) in fields {
                map.insert(key.clone(), generate_param_value(rng, pt, level + 1, context));
            }
            json!(map)
        }
        ParamType::Optional(inner_type) => {
            if rand_below(rng, NULL_PROBABILITY) == 0 {
                json!(null)
            } else {
                generate_param_value(rng, inner_type, level, context)
            }
        }
    }
}


// --- Concrete Generator Implementations ---

struct AddressGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for AddressGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let mut s = "0x".to_string();
        for _ in 0..40 {
            s.push(std::char::from_digit(rand_below(rng, 16) as u32, 16).unwrap_or('0'));
        }
        json!(s)
    }
}

struct UintGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for UintGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let val: u64 = match rand_below(rng, 7) {
            0 => rand_below(rng, 100) as u64,
            1 => rng.next_u64() / 1000.max(1),
            2 => rng.next_u64(),
            3 => 0,
            4 => 1,
            5 => u64::MAX,
            _ => rand_below(rng, 0x10000) as u64, // Common range for some params
        };
        json!(format!("0x{:x}", val))
    }
}

struct DataBytesGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for DataBytesGenerator {
    fn generate(&self, rng: &mut R, pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let len_opt = match pt {
            ParamType::Data(lo) | ParamType::Bytes(lo) => *lo,
            _ => None,
        };
        let byte_len = len_opt.unwrap_or_else(|| {
            match rand_below(rng, 5) {
                0 => 0,
                1 => rand_below(rng, 33), // common small lengths
                2 => 32, // common hash/topic length
                3 => 64,
                _ => rand_below(rng, 257), // up to 256 bytes
            }
        });
        let mut bytes = vec![0u8; byte_len];
        rng.fill_bytes(&mut bytes);
        json!(format!("0x{}", hex::encode(bytes)))
    }
}

struct BoolGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for BoolGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        json!(rand_below(rng, 2) == 0)
    }
}

struct StringGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for StringGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, context: &RpcDataContext) -> Value {
        if !context.interesting_strings.is_empty() && rand_below(rng, INTERESTING_VALUE_PROBABILITY) == 0 {
            return json!(context.interesting_strings[rand_below(rng, context.interesting_strings.len())]);
        }
        let len = match rand_below(rng, 5) {
            0 => 0,
            1 => rand_below(rng, DEFAULT_STRING_MAX_LEN + 1),
            2 => rand_below(rng, DEFAULT_STRING_MAX_LEN * 4 + 1),
            _ => rand_below(rng, SMALL_ARRAY_MAX_SIZE),
        };
        json!((0..len).map(|_| rng.next_char()).collect::<String>())
    }
}

struct BlockTagGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for BlockTagGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, context: &RpcDataContext) -> Value {
        let choice = rand_below(rng, context.block_tags.len() + 3);
        if choice < context.block_tags.len() {
            json!(context.block_tags[choice])
        } else {
            // Always generate hex format for block numbers
            UintHexGenerator.generate(rng, &ParamType::UintHex, _l, context)
        }
    }
}

struct HashGenerator; // For 32-byte hashes like transaction hashes, block hashes, topics
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for HashGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        json!(format!("0x{}", hex::encode(bytes)))
    }
}


struct TxCallObjectGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for TxCallObjectGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, level: u32, context: &RpcDataContext) -> Value {
        let mut map = Map::new();
        if rand_below(rng, 3) > 0 { // Often has 'to'
            map.insert("to".to_string(), generate_param_value(rng, &ParamType::Address, level + 1, context));
        }
        if rand_below(rng, 2) == 0 {
            map.insert("from".to_string(), generate_param_value(rng, &ParamType::Address, level + 1, context));
        }
        if rand_below(rng, 3) == 0 {
            map.insert("gas".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        if rand_below(rng, 3) == 0 {
            map.insert("gasPrice".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        if rand_below(rng, 3) == 0 {
            map.insert("value".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        if rand_below(rng, 2) == 0 || !map.contains_key("to") { // Needs data if no 'to' (contract creation) or for calls
            map.insert("data".to_string(), generate_param_value(rng, &ParamType::Data(None), level + 1, context));
        }
        
        // 10% chance to generate blob transaction
        if rand_below(rng, 10) == 0 {
            map.insert("type".to_string(), json!("0x3")); // BLOB_TX_TYPE required
            
            // EIP-1559 fields required for gas estimation bug
            map.insert("maxFeePerGas".to_string(), generate_param_value(rng, &ParamType::UintHex, level + 1, context));
            map.insert("maxPriorityFeePerGas".to_string(), generate_param_value(rng, &ParamType::UintHex, level + 1, context));
            map.insert("maxFeePerBlobGas".to_string(), generate_param_value(rng, &ParamType::UintHex, level + 1, context));
            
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
        
        json!(map)
    }
}

struct TxSendObjectGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for TxSendObjectGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, level: u32, context: &RpcDataContext) -> Value {
        let mut map = Map::new();
        map.insert("from".to_string(), generate_param_value(rng, &ParamType::Address, level + 1, context));
        
        let has_data = rand_below(rng, 2) == 0;
        if has_data {
            map.insert("data".to_string(), generate_param_value(rng, &ParamType::Data(None), level + 1, context));
            if rand_below(rng, 3) != 0 { 
                map.insert("to".to_string(), generate_param_value(rng, &ParamType::Address, level + 1, context));
            }
        } else {
            map.insert("to".to_string(), generate_param_value(rng, &ParamType::Address, level + 1, context));
        }
        if rand_below(rng, 2) == 0 {
            map.insert("gas".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        // gasPrice, value, nonce are less frequent in generation to keep it simpler
        if rand_below(rng, 4) == 0 {
            map.insert("gasPrice".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        if rand_below(rng, 4) == 0 {
            map.insert("value".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        if rand_below(rng, 5) == 0 {
            map.insert("nonce".to_string(), generate_param_value(rng, &ParamType::Uint, level + 1, context));
        }
        json!(map)
    }
}



struct TraceConfigObjectGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for TraceConfigObjectGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        use crate::rpc::spec::NATIVE_TRACERS;
        
        // Choose tracer type with bias toward flatCallTracer for PR #29623 testing
        let tracer = match rand_below(rng, 6) {
            0 | 1 => "flatCallTracer",  // 33% chance - prioritize for bug testing
            2 => "callTracer",          // 17% chance
            3 => "prestateTracer",      // 17% chance
            4 => "4byteTracer",         // 17% chance
            _ => NATIVE_TRACERS[rand_below(rng, NATIVE_TRACERS.len())], // 16% chance - random
        };
        
        // Generate additional config options randomly
        let mut config = serde_json::Map::new();
        config.insert("tracer".to_string(), json!(tracer));
        
        // Add optional timeout (important for timeout bug testing)
        if rand_below(rng, 3) == 0 {
            let timeout_seconds = match rand_below(rng, 5) {
                0 => 1,   // Very short - trigger timeouts
                1 => 2,   // Short
                2 => 5,   // Medium  
                3 => 10,  // Long
                _ => rand_below(rng, 30) + 1, // Random 1-30s
            };
            config.insert("timeout".to_string(), json!(format!("{}s", timeout_seconds)));
        }
        
        // Add other tracer options randomly
        if rand_below(rng, 2) == 0 {
            config.insert("disableStack".to_string(), json!(rand_below(rng, 2) == 0));
        }
        if rand_below(rng, 2) == 0 {
            config.insert("disableStorage".to_string(), json!(rand_below(rng, 2) == 0));
        }
        if rand_below(rng, 2) == 0 {
            config.insert("enableMemory".to_string(), json!(rand_below(rng, 2) == 0));
        }
        if rand_below(rng, 2) == 0 {
            config.insert("enableReturnData".to_string(), json!(rand_below(rng, 2) == 0));
        }
        
        Value::Object(config)
    }
}

struct TracerNameGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for TracerNameGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        use crate::rpc::spec::NATIVE_TRACERS;
        
        // Bias toward flatCallTracer for PR #29623 testing
        let tracer = match rand_below(rng, 4) {
            0 => "flatCallTracer",  // 25% chance
            1 => "callTracer",      // 25% chance
            _ => NATIVE_TRACERS[rand_below(rng, NATIVE_TRACERS.len())], // 50% chance
        };
        
        json!(tracer)
    }
}

// --- Enhanced Constrained Parameter Generators ---

struct UintDecimalGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for UintDecimalGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let val = match rand_below(rng, 5) {
            0 => rand_below(rng, 100) as u64,
            1 => rand_below(rng, 10000) as u64,
            2 => 1,
            3 => rand_below(rng, 1000000) as u64,
            _ => rng.next_u64() % 1000000,
        };
        json!(val)  // Decimal number, not hex string
    }
}

struct UintHexGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for UintHexGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let val: u64 = match rand_below(rng, 7) {
            0 => rand_below(rng, 100) as u64,
            1 => rng.next_u64() / 1000.max(1),
            2 => rng.next_u64(),
            3 => 0,
            4 => 1,
            5 => u64::MAX,
            _ => rand_below(rng, 0x10000) as u64, // Common range for some params
        };
        json!(format!("0x{:x}", val))  // Always hex format
    }
}

struct PercentileArrayGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for PercentileArrayGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let len = rand_below(rng, SMALL_ARRAY_MAX_SIZE) + 1; // 1-10 percentiles
        let mut percentiles: Vec<u64> = Vec::new();
        for _ in 0..len {
            let pct = rand_below(rng, 101) as u64; // 0-100
            percentiles.push(pct);
        }
        // Sort percentiles in ascending order to avoid validation errors
        percentiles.sort_unstable();
        // Note: duplicates are now allowed per user request
        json!(percentiles.into_iter().map(|p| json!(p)).collect::<Vec<_>>())
    }
}

struct BlockCountGenerator;
impl<R: Rand + RngCore + RandExtHelper> ParameterGenerator<R> for BlockCountGenerator {
    fn generate(&self, rng: &mut R, _pt: &ParamType, _l: u32, _ctx: &RpcDataContext) -> Value {
        let count = match rand_below(rng, 6) {
            0 => 1,                                    // Minimum
            1 => rand_below(rng, 10) + 1,       // Small range 1-10
            2 => rand_below(rng, 100) + 1,      // Medium range 1-100  
            3 => 256,                                  // Common block range
            4 => 1024,                                 // Larger range
            _ => rand_below(rng, 1000) + 1,     // Up to 1000
        };
        json!(count)  // Decimal format
    }
}

