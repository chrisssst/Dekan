use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const TTL: Duration = Duration::from_secs(300);
static VERIFIED: Mutex<AddressCache> = Mutex::new(AddressCache(None));

struct VerifiedAddress {
    host: String,
    address: SocketAddr,
    expires: Instant,
}

struct AddressCache(Option<VerifiedAddress>);

fn relay_host(url: &str) -> Option<String> {
    let request = url.into_client_request().ok()?;
    let default = crate::config::DEFAULT_RELAY_URL
        .into_client_request()
        .ok()?;
    let uri = request.uri();
    (uri.scheme_str() == Some("wss")
        && uri.host() == default.uri().host()
        && uri.port_u16().unwrap_or(443) == 443)
        .then(|| uri.host().map(str::to_owned))
        .flatten()
}

impl AddressCache {
    fn get(&self, url: &str, now: Instant) -> Option<SocketAddr> {
        let host = relay_host(url)?;
        self.0
            .as_ref()
            .filter(|entry| entry.host == host && now < entry.expires)
            .map(|entry| entry.address)
    }

    fn remember(&mut self, url: &str, address: SocketAddr, now: Instant) {
        let Some(host) = relay_host(url) else { return };
        let std::net::IpAddr::V4(ip) = address.ip() else {
            return;
        };
        if address.port() != 443 || !super::dns::public_ipv4(ip) {
            return;
        }
        self.0 = Some(VerifiedAddress {
            host,
            address,
            expires: now + TTL,
        });
    }

    fn forget(&mut self, url: &str, address: SocketAddr) {
        if let Some(host) = relay_host(url)
            && self
                .0
                .as_ref()
                .is_some_and(|entry| entry.host == host && entry.address == address)
        {
            self.0 = None;
        }
    }
}

pub(super) fn address(url: &str) -> Option<SocketAddr> {
    VERIFIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(url, Instant::now())
}

pub(super) fn remember(url: &str, address: SocketAddr) {
    VERIFIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remember(url, address, Instant::now());
}

pub(super) fn forget(url: &str, address: SocketAddr) {
    VERIFIED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .forget(url, address);
}

#[cfg(test)]
mod tests;
