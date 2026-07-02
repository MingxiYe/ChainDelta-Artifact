use libafl_bolts::rands::Rand;
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;


// --- Parameter Type Definitions ---
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamType {
    // Basic types
    Address,
    Uint,                   
    UintDecimal,            // Force decimal format (not hex)
    UintHex,                // Force hex format
    Data(Option<usize>),    // Raw data, typically hex-encoded
    Bytes(Option<usize>),   // Byte arrays
    Bool,
    String,                 
    Hash,                   // Generic 32-byte hash
    BlockTag,               // e.g., "latest", "earliest", or a block number
    
    // Specialized types for eth_feeHistory
    PercentileArray,        // Array of 0-100 percentages
    BlockCount,             // 1-1000 range, decimal format
    
    // Complex objects for RPC calls
    TxCallObject,           // Structure for eth_call
    TxSendObject,           // Structure for eth_sendTransaction
    TraceConfigObject,      // Configuration for debug_trace* methods
    TracerName,             // Native tracer names (flatCallTracer, callTracer, etc.)
    
    // Container types
    Array(Vec<ParamType>),  
    Object(Vec<(String, ParamType)>), 
    Optional(Box<ParamType>), 
}

// --- Dictionaries & Templates ---

// RPC methods organized by namespace
pub const ETH_METHODS: &[&str] = &[
    "eth_blockNumber", 
    // "eth_gasPrice", // Commented out - non-deterministic, causes false positives
    "eth_accounts", "eth_chainId",
    "eth_getBalance", "eth_getCode", "eth_getTransactionCount",
    "eth_getBlockByNumber", "eth_getBlockByHash",
    "eth_getTransactionByHash", "eth_getTransactionReceipt",
    "eth_call", "eth_estimateGas", "eth_sendTransaction", "eth_sendRawTransaction",
    "eth_feeHistory",
];

pub const DEBUG_METHODS: &[&str] = &[
    "debug_traceTransaction", "debug_traceBlock", "debug_traceCall",
    "debug_getBlockRlp", "debug_dumpBlock",
];

pub const WEB3_METHODS: &[&str] = &[
    "web3_clientVersion", "web3_sha3",
];

pub const TXPOOL_METHODS: &[&str] = &[
    "txpool_content", "txpool_inspect", "txpool_status",
];

// Combined list constructed from the above arrays
pub static ALL_METHODS: Lazy<Vec<&'static str>> = Lazy::new(|| {
    let mut methods = Vec::new();
    methods.extend_from_slice(ETH_METHODS);
    methods.extend_from_slice(DEBUG_METHODS);
    methods.extend_from_slice(WEB3_METHODS);
    methods.extend_from_slice(TXPOOL_METHODS);
    methods
});

pub const INTERESTING_HEX_VALUES: &[&str] = &[
    "0x0", "0x1", "0x2", "0xff", "0x100", "0xffff", "0x10000", "0xffffffff",
    "0x0000000000000000000000000000000000000000", "0x0000000000000000000000000000000000000001",
    "0xffffffffffffffffffffffffffffffffffffffff",
    "0x0000000000000000000000000000000000000000000000000000000000000000",
    "0xffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
    "0xdeadbeef", "0xbadc0de", "0x", "0xgg", "0x0x", "0X123", "123", "0x123 ",
];

// Removed dynamic block tags to avoid sync issues - only use specific block numbers
// pub const BLOCK_TAGS: &[&str] = &["latest", "earliest", "pending", "safe", "finalized"];
pub const BLOCK_TAGS: &[&str] = &["earliest"];

pub static INTERESTING_NUMBERS_STATIC: Lazy<Vec<Value>> = Lazy::new(|| {
    vec![
        json!(0), json!(1), json!(-1), json!(u64::MAX), json!(i64::MIN), json!(i64::MAX),
        json!(10_i64.pow(18)), // 1 Ether in wei
    ]
});

pub const INTERESTING_STRINGS: &[&str] = &[
    "", " ", "\t", "\n", "\r\n", "null", "true", "false", "0", "1", "-1", "{}", "[]",
    "%s%n%x", "../..", "<script>alert(1)</script>", "' OR 1=1 --", "\u{0}",
];

// Native tracers supported by geth
pub const NATIVE_TRACERS: &[&str] = &[
    "callTracer",
    "flatCallTracer",    // Target for PR #29623 testing
    "prestateTracer", 
    "4byteTracer",
    "opcodeTracer",
    "noopTracer",
];

pub type MethodTemplates = HashMap<&'static str, Vec<ParamType>>;

pub static RPC_METHOD_TEMPLATES_STATIC: Lazy<MethodTemplates> = Lazy::new(|| {
    let mut m = HashMap::new();
    use ParamType::*;
    
    // === Eth Methods ===
    m.insert("eth_blockNumber", vec![]);
    // m.insert("eth_gasPrice", vec![]); // Commented out - non-deterministic, causes false positives
    m.insert("eth_accounts", vec![]);
    m.insert("eth_chainId", vec![]);
    m.insert("eth_getBalance", vec![Address, BlockTag]);
    m.insert("eth_getCode", vec![Address, BlockTag]);
    m.insert("eth_getTransactionCount", vec![Address, BlockTag]);
    m.insert("eth_getBlockByNumber", vec![BlockTag, Bool]);
    m.insert("eth_getBlockByHash", vec![Hash, Bool]);
    m.insert("eth_getTransactionByHash", vec![Hash]);
    m.insert("eth_getTransactionReceipt", vec![Hash]);
    m.insert("eth_call", vec![TxCallObject, BlockTag]);
    m.insert("eth_estimateGas", vec![TxCallObject, Optional(Box::new(BlockTag))]);
    m.insert("eth_sendTransaction", vec![TxSendObject]);
    m.insert("eth_sendRawTransaction", vec![Bytes(None)]);
    m.insert("eth_feeHistory", vec![BlockCount, BlockTag, Optional(Box::new(PercentileArray))]);
    
    // === Debug Methods ===
    m.insert("debug_traceTransaction", vec![Hash, Optional(Box::new(TraceConfigObject))]);
    m.insert("debug_traceBlock", vec![Bytes(None), Optional(Box::new(TraceConfigObject))]);
    m.insert("debug_traceCall", vec![TxCallObject, BlockTag, Optional(Box::new(TraceConfigObject))]);
    m.insert("debug_getBlockRlp", vec![BlockTag]);
    m.insert("debug_dumpBlock", vec![BlockTag]);
    
    // === Web3 Methods ===
    m.insert("web3_clientVersion", vec![]);
    m.insert("web3_sha3", vec![Data(None)]);
    
    // === TxPool Methods ===
    m.insert("txpool_content", vec![]);
    m.insert("txpool_inspect", vec![]);
    m.insert("txpool_status", vec![]);
    
    m
});


/// Contextual data for RPC mutations and generations.
/// This struct holds references to static data to avoid repeated lookups or constructions.
#[derive(Debug, Clone)]
pub struct RpcDataContext {
    pub all_methods: &'static Lazy<Vec<&'static str>>,
    pub interesting_hex_values: &'static [&'static str],
    pub block_tags: &'static [&'static str], // Removed - no longer using dynamic tags
    pub interesting_numbers: &'static Lazy<Vec<Value>>,
    pub interesting_strings: &'static [&'static str],
    pub rpc_method_templates: &'static Lazy<MethodTemplates>,
}

impl RpcDataContext {
    pub fn new() -> Self {
        Self {
            all_methods: &ALL_METHODS,
            interesting_hex_values: &INTERESTING_HEX_VALUES,
            block_tags: &BLOCK_TAGS, // Removed - no longer using dynamic tags
            interesting_numbers: &INTERESTING_NUMBERS_STATIC,
            interesting_strings: &INTERESTING_STRINGS,
            rpc_method_templates: &RPC_METHOD_TEMPLATES_STATIC,
        }
    }
}

impl Default for RpcDataContext {
    fn default() -> Self {
        Self::new()
    }
}

// Helper to call Rand::below correctly with NonZeroUsize, handling bound == 0.
// This is now part of RpcDataContext or a utility module if used more broadly.
// For now, let it be here as it's closely tied to how data from RpcDataContext is used.
#[inline]
pub fn rand_below<R: Rand>(rng: &mut R, bound: usize) -> usize {
    if bound == 0 {
        0
    } else {
        std::num::NonZeroUsize::new(bound).map_or(0, |nz| rng.below(nz))
    }
}