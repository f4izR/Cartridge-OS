use cartridge_core::artwork::http_agent;
use std::time::Duration;

const PROBE_URL: &str = "http://www.msftconnecttest.com/connecttest.txt";
pub const PROBE_INTERVAL: Duration = Duration::from_secs(5);

/// Asks the same page Windows itself uses to decide whether there is internet access.
pub fn is_online() -> bool {
    http_agent(Duration::from_secs(3)).get(PROBE_URL).call().is_ok()
}
