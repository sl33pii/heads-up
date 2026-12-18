use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::identity;

const PORT: u16 = 21500;
const INTERVAL: Duration = Duration::from_secs(1);
const ADDRESS_CHECK: Duration = Duration::from_millis(100);

pub fn start(id: &str, tcp_port: u16, heard: impl Fn(String, SocketAddr, u64) -> bool + Send + 'static) {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)).expect("cannot open the discovery port");
    socket.set_broadcast(true).unwrap();
    let announcer = socket.try_clone().unwrap();
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64;
    let announcement = json!({"heads-up": 0, "device": id, "port": tcp_port, "started": started}).to_string();
    let announce = move |socket: &UdpSocket| {
        let _ = socket.send_to(announcement.as_bytes(), (Ipv4Addr::BROADCAST, PORT));
    };
    let answer = announce.clone();
    let me = id.to_string();

    thread::spawn(move || {
        let mut announced_from = None;
        let mut last_announced = Instant::now() - INTERVAL;
        loop {
            let from = own_address().filter(|address| !address.is_unspecified());
            if from.is_some() && (from != announced_from || last_announced.elapsed() >= INTERVAL) {
                announce(&announcer);
                announced_from = from;
                last_announced = Instant::now();
            }
            thread::sleep(ADDRESS_CHECK);
        }
    });

    thread::spawn(move || {
        let mut packet = [0u8; 512];
        loop {
            let Ok((len, sender)) = socket.recv_from(&mut packet) else { continue };
            let Ok(heard_from) = serde_json::from_slice::<Value>(&packet[..len]) else { continue };
            let (Some(device), Some(port), Some(started)) =
                (heard_from["device"].as_str(), heard_from["port"].as_u64(), heard_from["started"].as_u64())
            else {
                continue;
            };
            if identity::is_id(device) && device != me && !sender.ip().is_unspecified() && heard(device.to_string(), SocketAddr::new(sender.ip(), port as u16), started) {
                answer(&socket);
            }
        }
    });
}

fn own_address() -> Option<IpAddr> {
    let probe = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    probe.set_broadcast(true).ok()?;
    probe.connect((Ipv4Addr::BROADCAST, PORT)).ok()?;
    Some(probe.local_addr().ok()?.ip())
}
