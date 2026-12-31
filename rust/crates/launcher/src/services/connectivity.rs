use cartridge_core::artwork::http_agent;
use std::time::Duration;
use windows::Networking::Connectivity::NetworkInformation;

const PROBE_URL: &str = "http://www.msftconnecttest.com/connecttest.txt";
pub const PROBE_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Offline,
    WiFi,
    Ethernet,
    Other,
}

/// Asks the same page Windows itself uses to decide whether there is internet access.
fn is_online() -> bool {
    http_agent(Duration::from_secs(3)).get(PROBE_URL).call().is_ok()
}

pub fn current() -> Connection {
    if !is_online() {
        return Connection::Offline;
    }
    NetworkInformation::GetInternetConnectionProfile()
        .and_then(|profile| profile.NetworkAdapter())
        .and_then(|adapter| adapter.IanaInterfaceType())
        .map(kind)
        .unwrap_or(Connection::Other)
}

fn kind(iana: u32) -> Connection {
    match iana {
        6 => Connection::Ethernet,
        71 => Connection::WiFi,
        _ => Connection::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_types() {
        assert_eq!(kind(6), Connection::Ethernet);
        assert_eq!(kind(71), Connection::WiFi);
        assert_eq!(kind(243), Connection::Other);
    }
}
