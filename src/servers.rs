//! The servers that the player has joined, with their passwords, to join again with one click.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use taiga_sim::{PORT, keep_secret, kept};

const FILE: &str = "servers.txt";

#[derive(Clone, PartialEq, Debug)]
pub struct Server {
    pub address: String,
    /// What its world was called, if it was found on this network.
    pub name: Option<String>,
    /// What last let them in, if it asked for one.
    pub password: Option<String>,
    /// When they last joined it.
    pub joined: SystemTime,
}

/// Next to who the player is, so every version of the game has the same.
pub fn file() -> PathBuf {
    kept::folder().unwrap_or_default().join(FILE)
}

/// An address the way that it's listed, however it was typed: worlds on the network have it without the usual port, too.
pub fn plain(address: &str) -> String {
    // After a % is the name of a network interface, where capitals matter.
    let (host, interface) = address.split_at(address.find('%').unwrap_or(address.len()));
    let address = host.to_ascii_lowercase() + interface;
    match address.rsplit_once(':') {
        // With more of those, it's an IPv6 address, and that may be a part of it.
        Some((host, port)) if !host.contains(':') && port == PORT.to_string() => host.into(),
        _ => address,
    }
}

/// Last joined first. None, if there's no such file yet.
pub fn list(file: &Path) -> io::Result<Vec<Server>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text.lines().filter_map(read).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// They're in this one now. What isn't known of it anymore stays as it was.
pub fn remember(file: &Path, mut server: Server) -> io::Result<()> {
    let mut servers = list(file)?;
    if let Some(at) = servers.iter().position(|s| s.address == server.address) {
        let known = servers.remove(at);
        server.name = server.name.or(known.name);
        server.password = server.password.or(known.password);
    }
    servers.insert(0, server);
    save(file, &servers)
}

pub fn forget(file: &Path, address: &str) -> io::Result<()> {
    let mut servers = list(file)?;
    servers.retain(|s| s.address != address);
    save(file, &servers)
}

fn save(file: &Path, servers: &[Server]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    keep_secret(file, &servers.iter().map(written).collect::<String>())
}

/// A line, with tabs in between. The password is last, as it has anything but those and other control characters.
fn written(server: &Server) -> String {
    let joined = server.joined.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    // Others on the network call their worlds whatever they like.
    let name = server.name.as_deref().unwrap_or_default().replace(char::is_control, "");
    format!("{joined}\t{}\t{name}\t{}\n", server.address, server.password.as_deref().unwrap_or_default())
}

fn read(line: &str) -> Option<Server> {
    let mut parts = line.splitn(4, '\t');
    let joined = SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(parts.next()?.parse().ok()?))?;
    let address = parts.next().filter(|address| !address.is_empty())?.into();
    let mut other = || parts.next().filter(|part| !part.is_empty()).map(String::from);
    Some(Server { address, name: other(), password: other(), joined })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(address: &str, password: Option<&str>, joined: u64) -> Server {
        let joined = SystemTime::UNIX_EPOCH + Duration::from_secs(joined);
        Server { address: address.into(), name: None, password: password.map(String::from), joined }
    }

    #[test]
    fn servers_are_kept_with_their_passwords() {
        let folder = std::env::temp_dir().join(format!("taiga-servers-{}", std::process::id()));
        let file = folder.join("kept/servers.txt");
        assert_eq!(list(&file).unwrap(), []);
        let named = Server { name: Some("Zoë's world".into()), ..server("192.168.1.5", None, 1) };
        remember(&file, named.clone()).unwrap();
        // Spaces are part of a password.
        let other = server("example.org:25000", Some(" é: owl "), 2);
        remember(&file, other.clone()).unwrap();
        assert_eq!(list(&file).unwrap(), [other.clone(), named.clone()]);
        // Again, with a password, and without being found on the network.
        remember(&file, server("192.168.1.5", Some("cat"), 3)).unwrap();
        let again = Server { name: named.name, ..server("192.168.1.5", Some("cat"), 3) };
        assert_eq!(list(&file).unwrap(), [again.clone(), other]);
        forget(&file, "example.org:25000").unwrap();
        assert_eq!(list(&file).unwrap(), [again]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_address_is_the_same_however_it_is_typed() {
        for (typed, listed) in [
            ("Example.org:24543", "example.org"),
            ("192.168.1.5", "192.168.1.5"),
            ("example.org:25000", "example.org:25000"),
            ("fe80::24543", "fe80::24543"),
            ("FE80::1%enP4p65s0", "fe80::1%enP4p65s0"),
            ("[::1]:24543", "[::1]:24543"),
        ] {
            assert_eq!(plain(typed), listed);
        }
    }

    #[test]
    fn what_makes_no_sense_is_left_out() {
        for line in ["", "nonsense", "1", "1\t", "x\texample.org\t\t", "18446744073709551615\texample.org\t\t"] {
            assert_eq!(read(line), None, "{line}");
        }
        // Nobody else's name for a world can add another, or a password.
        let odd = Server { name: Some("a\tb\n9\tc".into()), ..server("example.org", None, 1) };
        assert_eq!(read(written(&odd).trim_end_matches('\n')).unwrap().name.unwrap(), "ab9c");
    }
}
