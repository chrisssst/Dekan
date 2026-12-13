use super::*;

fn relay() -> String {
    format!("{}/room?key=first", crate::config::DEFAULT_RELAY_URL)
}

#[test]
fn a_verified_address_can_serve_another_room_but_never_another_origin() {
    let mut cache = AddressCache(None);
    let now = Instant::now();
    let address = SocketAddr::from(([8, 8, 8, 8], 443));
    let url = relay();
    cache.remember(&url, address, now);
    assert_eq!(
        cache.get(&url.replace("first", "second"), now),
        Some(address)
    );
    for other in [
        url.replace("wss:", "ws:"),
        url.replace("/room", ":444/room"),
        "wss://other.example/room".into(),
    ] {
        assert_eq!(cache.get(&other, now), None);
    }
    assert_eq!(cache.get(&url, now + TTL), None);
}

#[test]
fn only_public_tls_ports_can_be_remembered_and_stale_forgets_keep_newer_successes() {
    let mut cache = AddressCache(None);
    let now = Instant::now();
    let url = relay();
    for address in [
        SocketAddr::from(([127, 0, 0, 1], 443)),
        SocketAddr::from(([8, 8, 8, 8], 80)),
    ] {
        cache.remember(&url, address, now);
        assert_eq!(cache.get(&url, now), None);
    }
    let first = SocketAddr::from(([8, 8, 8, 8], 443));
    let second = SocketAddr::from(([1, 1, 1, 1], 443));
    cache.remember(&url, first, now);
    cache.remember(&url, second, now);
    cache.forget(&url, first);
    assert_eq!(cache.get(&url, now), Some(second));
    cache.forget(&url, second);
    assert_eq!(cache.get(&url, now), None);
}
