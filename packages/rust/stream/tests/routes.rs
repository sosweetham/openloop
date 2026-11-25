//! One headset reachable both ways at once, as `openloopd` runs it: over the `adb reverse`
//! loopback listener and over USB networking. The link that came in last serves, and adb takes
//! over again when USB networking goes (docs/ARCHITECTURE.md § Transports).

use std::io::{self, Read, Write};
use std::net::{Ipv6Addr, SocketAddrV6, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use openloop_protocol::{ClientHello, DeviceProfile, Message, PROTOCOL_VERSION, encode_framed};
use openloop_stream::{Headset, Interfaces, NcmTransport, Route, Scoped, UsbTransport};

const WAIT: Duration = Duration::from_secs(5);

struct Finder {
    want: Arc<Mutex<Option<Scoped>>>,
    bound: mpsc::Sender<SocketAddrV6>,
}

impl Interfaces for Finder {
    fn find(&mut self) -> Option<Scoped> {
        *self.want.lock().unwrap()
    }

    fn bound(&mut self, result: Result<SocketAddrV6, &io::Error>) {
        if let Ok(at) = result {
            let _ = self.bound.send(at);
        }
    }
}

/// A headset that says hello and then only listens.
fn hello(stream: &mut TcpStream) {
    let mut bytes = Vec::new();
    encode_framed(
        &Message::ClientHello(ClientHello {
            version: PROTOCOL_VERSION,
            profile: DeviceProfile {
                name: "Scripted".into(),
                ..DeviceProfile::default()
            },
        }),
        &mut bytes,
    );
    stream.write_all(&bytes).unwrap();
}

fn route_becomes(headset: &Headset, route: Route) {
    let deadline = Instant::now() + WAIT;
    while !(headset.state().route == Some(route) && headset.state().greeted()) {
        assert!(Instant::now() < deadline, "the link never became {route}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Reads until the Mac closes the stream; its clock pings keep arriving until then.
fn closed_by_the_mac(stream: &mut TcpStream) -> bool {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                return false;
            }
            Err(_) => return true,
        }
    }
}

#[test]
fn the_newest_route_serves_and_adb_takes_over_when_usb_networking_goes() {
    let headset = Headset::detached();
    let adb = UsbTransport::bind_port(0).unwrap();
    let adb_port = adb.port();
    headset.accept(Box::new(adb));
    let want = Arc::new(Mutex::new(Some(Scoped {
        ip: Ipv6Addr::LOCALHOST,
        scope_id: 0,
    })));
    let (bound_tx, bound) = mpsc::channel();
    headset.accept(Box::new(NcmTransport::new(
        0,
        Box::new(Finder {
            want: want.clone(),
            bound: bound_tx,
        }),
    )));
    let ncm_at = bound.recv_timeout(WAIT).unwrap();

    let mut over_adb = TcpStream::connect(("127.0.0.1", adb_port)).unwrap();
    hello(&mut over_adb);
    route_becomes(&headset, Route::Adb);

    let mut over_ncm = TcpStream::connect(ncm_at).unwrap();
    hello(&mut over_ncm);
    route_becomes(&headset, Route::UsbNetwork);
    assert!(
        closed_by_the_mac(&mut over_adb),
        "the adb link it replaced was shut"
    );

    *want.lock().unwrap() = None;
    drop(over_ncm);
    let deadline = Instant::now() + WAIT;
    while headset.state().route.is_some() {
        assert!(
            Instant::now() < deadline,
            "the USB-network link never ended"
        );
        thread::sleep(Duration::from_millis(10));
    }

    let mut again = TcpStream::connect(("127.0.0.1", adb_port)).unwrap();
    hello(&mut again);
    route_becomes(&headset, Route::Adb);
}
