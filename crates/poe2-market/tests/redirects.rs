//! The pobb.in transport must not follow redirects. Uses a loopback server only: no
//! internet access.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use poe2_market::{Transport, UreqTransport};

/// Serves one redirect to a closed port on 127.0.0.1, then returns the server's URL.
fn redirecting_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    format!("http://127.0.0.1:{port}/build/raw")
}

#[test]
fn the_pobb_transport_returns_a_redirect_instead_of_following_it() {
    let url = redirecting_server();

    let response = UreqTransport::without_redirects("poe2-manager-test")
        .get(&url, None)
        .expect("the 302 is returned, not followed");

    assert_eq!(response.status, 302);
}

#[test]
fn the_default_transport_still_follows_redirects() {
    let url = redirecting_server();

    // The redirect target is a closed port: following it fails with a network error.
    let result = UreqTransport::new("poe2-manager-test").get(&url, None);

    assert!(result.is_err(), "{result:?}");
}
