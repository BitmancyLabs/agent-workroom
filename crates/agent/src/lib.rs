//! The agent program (Claude Code, or another that speaks the Agent Client Protocol): how it is shown in the sandbox,
//! what it may do without asking, and what is kept from its tools.

pub mod accounts;
pub mod entry;
pub mod guards;
pub mod hermes;
pub mod keys;
pub mod kinds;
pub mod mcp;
pub mod pi;
pub mod reading;
pub mod rules;
pub mod server;
mod shown;
pub mod slug;
pub mod wall;
