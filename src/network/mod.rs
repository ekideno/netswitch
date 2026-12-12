mod adapters;
mod com;
mod ics;
mod stats;

pub use adapters::{NetworkAdapter, list_adapters};
pub use ics::{
    AdapterRef, IcsMode, IcsState, read_state as read_ics_state, switch_to as switch_ics,
};
pub use stats::{AdapterStats, read_stats};

/// Normalizes an adapter GUID: removes optional braces and uppercases it.
pub fn normalize_guid(guid: &str) -> String {
    guid.trim().trim_matches(['{', '}']).to_ascii_uppercase()
}
