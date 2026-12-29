//! Worlds that others on the same network can join, without knowing their address: each tells everyone there about itself,
//! again and again, until it's closed.

use crate::net;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};
use taiga_chunks::msgpack;

/// What they're told at. Routers don't pass it on. Tests have their own, and stay on this computer, or their worlds would
/// show up in real games, and a firewall could be in the way.
const EVERYONE: SocketAddrV4 =
    SocketAddrV4::new(Ipv4Addr::new(239, 255, 84, 71), if cfg!(test) { net::PORT + 1 } else { net::PORT });
const VIA: Ipv4Addr = if cfg!(test) { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
/// Tests don't have the time to wait for as long as games do.
const OFTEN: Duration = Duration::from_millis(if cfg!(test) { 250 } else { 1500 });
/// Some of it may get lost on the way.
const FORGOTTEN: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 6000 });
/// What it starts with, to tell it from what else may be sent there.
const TAIGA: &str = "taiga world";
const LONGEST: usize = 1024;
/// Anyone can send anything.
const MOST: usize = 100;

/// `TAIGA`, what the world is called, and the port it's at. Other versions of the game have to understand it too.
#[derive(Serialize, Deserialize)]
struct Told(String, String, u16);

/// Tells others of a world.
pub(crate) struct Teller {
    socket: UdpSocket,
    told: Vec<u8>,
    next: Instant,
}

impl Teller {
    pub fn new(name: &str, port: u16) -> io::Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        socket.set_multicast_if_v4(&VIA)?;
        socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into())?;
        socket.set_nonblocking(true)?;
        let told = rmp_serde::to_vec(&Told(TAIGA.into(), name.into(), port)).map_err(io::Error::other)?;
        Ok(Self { socket: socket.into(), told, next: Instant::now() })
    }

    /// Call this all the time.
    pub fn pass(&mut self) {
        let now = Instant::now();
        if now >= self.next {
            // If there's no network now, there may be one later.
            let _ = self.socket.send_to(&self.told, EVERYONE);
            self.next = now + OFTEN;
        }
    }
}

/// A world that's open.
#[derive(Clone, PartialEq, Debug)]
pub struct Nearby {
    pub name: String,
    /// What it can be joined by.
    pub address: String,
}

/// Looks for worlds on the network, until it's dropped.
pub struct Lookout {
    socket: UdpSocket,
    /// When they were last heard of. The one that was found first is first.
    found: Vec<(Nearby, Instant)>,
}

impl Lookout {
    pub fn new() -> io::Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // Others on this computer may be looking too.
        socket.set_reuse_address(true)?;
        #[cfg(target_os = "macos")]
        socket.set_reuse_port(true)?;
        socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, EVERYONE.port()).into())?;
        socket.join_multicast_v4(EVERYONE.ip(), &VIA)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket: socket.into(), found: Vec::new() })
    }

    /// Those that are open now.
    pub fn look(&mut self) -> Vec<Nearby> {
        let mut bytes = [0; LONGEST];
        let now = Instant::now();
        // No more than that at once, so that nobody can keep it busy.
        for _ in 0..MOST {
            let Ok((length, from)) = self.socket.recv_from(&mut bytes) else { break };
            hear(&mut self.found, &bytes[..length], from, now);
        }
        forget(&mut self.found, now);
        self.found.iter().map(|(world, _)| world.clone()).collect()
    }
}

fn hear(found: &mut Vec<(Nearby, Instant)>, bytes: &[u8], from: SocketAddr, now: Instant) {
    let (Ok(Told(taiga, name, port)), SocketAddr::V4(from)) = (msgpack::from_slice(bytes), from) else { return };
    if taiga != TAIGA {
        return;
    }
    let world = Nearby { name, address: net::address(*from.ip(), port) };
    if let Some(known) = found.iter_mut().find(|(known, _)| known.address == world.address) {
        *known = (world, now);
    } else if found.len() < MOST {
        found.push((world, now));
    }
}

fn forget(found: &mut Vec<(Nearby, Instant)>, now: Instant) {
    found.retain(|(_, heard)| now.saturating_duration_since(*heard) < FORGOTTEN);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_are_listed_while_they_are_told_of() {
        let (mut found, start) = (Vec::new(), Instant::now());
        let told = |name: &str, port| rmp_serde::to_vec(&Told(TAIGA.into(), name.into(), port)).unwrap();
        let from = |last| SocketAddr::from(([192, 168, 1, last], 50_000));
        hear(&mut found, &told("World 1", net::PORT), from(5), start);
        hear(&mut found, &told("World 1", 25_000), from(6), start);
        // Something else.
        hear(&mut found, b"hello", from(7), start);
        hear(&mut found, &rmp_serde::to_vec(&Told("other".into(), "World 1".into(), 1)).unwrap(), from(7), start);
        let addresses = |found: &[(Nearby, Instant)]| found.iter().map(|f| f.0.address.clone()).collect::<Vec<_>>();
        assert_eq!(addresses(&found), ["192.168.1.5", "192.168.1.6:25000"]);
        // Only the second is still open, with another world.
        hear(&mut found, &told("World 2", 25_000), from(6), start + FORGOTTEN / 2);
        forget(&mut found, start + FORGOTTEN);
        assert!(addresses(&found) == ["192.168.1.6:25000"] && found[0].0.name == "World 2");
        forget(&mut found, start + FORGOTTEN * 2);
        assert!(found.is_empty());
    }
}
