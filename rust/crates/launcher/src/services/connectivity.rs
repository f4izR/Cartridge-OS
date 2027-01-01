//! Whether this PC is online, as Windows sees it. Nothing is sent to find out.

use std::time::Duration;
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};

pub const CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Offline,
    WiFi,
    Ethernet,
    Other,
}

pub fn current() -> Connection {
    // No profile at all means not connected to anything.
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else { return Connection::Offline };
    if profile.GetNetworkConnectivityLevel().is_ok_and(|level| level != NetworkConnectivityLevel::InternetAccess) {
        return Connection::Offline;
    }
    let adapter = profile.NetworkAdapter().and_then(|adapter| adapter.IanaInterfaceType());
    adapter.map(kind).unwrap_or(Connection::Other)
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
