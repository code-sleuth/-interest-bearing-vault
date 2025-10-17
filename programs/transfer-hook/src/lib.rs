#![allow(unexpected_cfgs)]
#![allow(deprecated)]

use anchor_lang::prelude::*;

declare_id!("FcXXuQrBabmiqgJN8h3BpfQc4Rscz6fnZKakeEa6kVxB");

pub mod errors;
pub mod instructions;
pub mod state;

#[cfg(test)]
mod tests;

use instructions::*;

#[program]
pub mod transfer_hook {
    use super::*;

    /// Execute transfer hook validation
    ///
    /// Called automatically by Token-2022 on every transfer
    /// Validates that only vault<->user transfers are allowed
    pub fn execute(ctx: Context<Execute>, amount: u64) -> Result<()> {
        instructions::execute::handler(ctx, amount)
    }
}
