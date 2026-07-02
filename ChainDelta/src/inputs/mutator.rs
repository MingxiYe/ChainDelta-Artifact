use libafl::{
    common::HasMetadata,
    mutators::{MutationResult, Mutator},
    state::HasRand,
    Error,
};
use libafl_bolts::{rands::Rand, Named};
use rand_core::RngCore;
use serde_json::{json, Value};
use std::borrow::Cow;

use crate::{
    inputs::rpc_input::JsonRpcInput,
    rpc::{
        generator,
        mutation,
        spec::{rand_below, RpcDataContext},
    },
};

// RandExtHelper trait (can stay here or move to a utils module)
pub trait RandExtHelper {
    fn next_char(&mut self) -> char;
}
impl<T: Rand> RandExtHelper for T {
    fn next_char(&mut self) -> char {
        match rand_below(self, 100) {
            0..=90 => std::char::from_u32(rand_below(self, 95) as u32 + 32).unwrap_or('?'),
            91..=95 => std::char::from_u32(rand_below(self, 31) as u32 + 1).unwrap_or('\n'),
            _ => std::char::from_u32(rand_below(self, 0xD800) as u32).unwrap_or(' '),
        }
    }
}

#[derive(Debug)]
pub struct JsonRpcMutator {
    rpc_context: RpcDataContext,
}

impl Default for JsonRpcMutator {
    fn default() -> Self {
        Self {
            rpc_context: RpcDataContext::new(),
        }
    }
}

impl Named for JsonRpcMutator {
    fn name(&self) -> &Cow<'static, str> {
        &Cow::Borrowed("JsonRpcMutator")
    }
}

impl<S> Mutator<JsonRpcInput, S> for JsonRpcMutator
where
    S: HasRand + HasMetadata,
    S::Rand: Rand + RngCore + RandExtHelper + 'static, // 'static might be needed by some LibAFL components or if S::Rand is stored
{
    fn mutate(&mut self, state: &mut S, input: &mut JsonRpcInput) -> Result<MutationResult, Error> {
        // Work directly with structured format - no JSON parsing overhead!
        let mutated = self.mutate_rpc_request(state.rand_mut(), input);

        if mutated {
            Ok(MutationResult::Mutated)
        } else {
            // Generate completely new request occasionally
            if rand_below(state.rand_mut(), 20) == 0 {
                self.generate_new_request(state.rand_mut(), input);
                Ok(MutationResult::Mutated)
            } else {
                Ok(MutationResult::Skipped)
            }
        }
    }
}

impl JsonRpcMutator {
    fn generate_new_request<R: Rand + RngCore + RandExtHelper>(
        &self,
        rng: &mut R,
        input: &mut JsonRpcInput,
    ) {
        let random_method_idx = rand_below(rng, self.rpc_context.all_methods.len());
        let random_method = self.rpc_context.all_methods[random_method_idx];
        
        // Generate parameters using type-based system
        let params = if let Some(template) = self.rpc_context.rpc_method_templates.get(random_method) {
            template
                .iter()
                .map(|pt| generator::generate_param_value(rng, pt, 1, &self.rpc_context))
                .collect()
        } else {
            Vec::new()
        };
        
        // Update input directly without JSON serialization
        input.method = random_method.to_string();
        input.params = params;
        input.id = self.generate_mutated_id(rng);
    }

    fn mutate_rpc_request<R: Rand + RngCore + RandExtHelper>(
        &self,
        rng: &mut R,
        input: &mut JsonRpcInput,
    ) -> bool {
        let choice = rand_below(rng, 100);
        
        if choice < 10 {
            // Mutate method name
            let method_idx = rand_below(rng, self.rpc_context.all_methods.len());
            let new_method = self.rpc_context.all_methods[method_idx].to_string();
            if new_method != input.method {
                input.method = new_method.clone();
                
                // Regenerate parameters for the new method
                if let Some(template) = self.rpc_context.rpc_method_templates.get(new_method.as_str()) {
                    input.params = template
                        .iter()
                        .map(|pt| generator::generate_param_value(rng, pt, 1, &self.rpc_context))
                        .collect();
                }
                return true;
            }
        }
        
        if choice < 20 {
            // Mutate ID
            input.id = self.generate_mutated_id(rng);
            return true;
        }
        
        // Mutate parameters using type-based system
        if !input.params.is_empty() {
            let param_idx = rand_below(rng, input.params.len());
            
            // Get the expected parameter type for this method and position
            if let Some(template) = self.rpc_context.rpc_method_templates.get(input.method.as_str()) {
                if param_idx < template.len() {
                    let param_type = &template[param_idx];
                    return mutation::mutate_param_value(
                        rng,
                        param_type,
                        &mut input.params[param_idx],
                        0,
                        &self.rpc_context,
                    );
                }
            }
            
            // Fallback: apply type confusion if no template available
            return mutation::apply_type_confusion(rng, &mut input.params[param_idx], &self.rpc_context);
        }
        
        false
    }


    fn generate_mutated_id<R: Rand>(&self, rng: &mut R) -> Value {
        match rand_below(rng, 5) {
            0 => json!(rng.next() as u32),
            1 => json!(rng.next() as u64),
            2 => json!(format!("id-{}", rng.next() as u32)),
            3 => json!(""),
            _ => json!(null),
        }
    }
}