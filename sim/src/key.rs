//! How a player shows who they are: with a secret key that never leaves their computer. What they're known by is made from
//! its public half, so it's safe to share: knowing it isn't enough to join as them.

use crate::players::{PlayerId, UNNAMED};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

/// What's signed starts with this, so that it can't be used for anything else.
const PURPOSE: &[u8] = b"taiga: join as this player";

/// Who plays, and what they were known by before there were keys, if that's known. See `Sim::claim`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Me {
    pub id: PlayerId,
    pub was: PlayerId,
}

impl Me {
    /// What someone is known by now, who's this player if it's either of theirs.
    pub fn now(&self, id: PlayerId) -> PlayerId {
        if id == self.was && id != UNNAMED { self.id } else { id }
    }
}

impl From<PlayerId> for Me {
    fn from(id: PlayerId) -> Self {
        Self { id, was: UNNAMED }
    }
}

/// The secret one.
#[derive(Clone, PartialEq, Debug)]
pub struct Key(SigningKey);

/// What shows a server that someone has the key of an ID. Only for the number that it was made with.
#[derive(Serialize, Deserialize)]
pub(crate) struct Signed {
    public: [u8; 32],
    /// The two halves of the signature.
    signature: [[u8; 32]; 2],
}

impl Key {
    pub fn new() -> io::Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(io::Error::other)?;
        Ok(Self::from_secret(secret))
    }

    /// The same for the same secret.
    pub fn from_secret(secret: [u8; 32]) -> Self {
        Self(SigningKey::from_bytes(&secret))
    }

    pub fn id(&self) -> PlayerId {
        id_of(&self.0.verifying_key().to_bytes())
    }

    /// The one in this file, or a new one if it isn't there yet. If it can't be read, that's an error, and not a new one, as
    /// they'd be someone else.
    pub fn load(file: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(file) {
            Ok(text) => Self::read(&text).ok_or_else(|| io::Error::other(format!("{} is broken", file.display()))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::new(),
            Err(error) => Err(error),
        }
    }

    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut secret = [0; 32];
        for (i, byte) in secret.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(Self::from_secret(secret))
    }

    /// Never over another one, as there's no other copy of that.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if file.exists() {
            let is_same = Self::load(file)? == *self;
            return if is_same { Ok(()) } else { Err(io::Error::other(format!("{} is another", file.display()))) };
        }
        let text: String = self.0.to_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
        keep_secret(file, &(text + "\n"))
    }

    pub(crate) fn sign(&self, with: &[u8; 32]) -> Signed {
        let signature = self.0.sign(&[PURPOSE, with].concat());
        Signed { public: self.0.verifying_key().to_bytes(), signature: [*signature.r_bytes(), *signature.s_bytes()] }
    }
}

impl Signed {
    /// Whose it is. None if it isn't right.
    pub fn by(&self, with: &[u8; 32]) -> Option<PlayerId> {
        let [r, s] = self.signature;
        let key = VerifyingKey::from_bytes(&self.public).ok()?;
        key.verify_strict(&[PURPOSE, with].concat(), &Signature::from_components(r, s)).ok()?;
        Some(id_of(&self.public))
    }
}

/// Short enough to send to someone, and too long to find another key for.
fn id_of(public: &[u8; 32]) -> PlayerId {
    let hash = Sha256::digest(public);
    PlayerId(hash.iter().take(16).fold(0, |id, &byte| id << 8 | u128::from(byte)))
}

/// Have a file say this, all at once, or half of it could be left. Nobody else who uses this computer may read it.
pub fn keep_secret(file: &Path, text: &str) -> io::Result<()> {
    let mut unfinished = file.as_os_str().to_owned();
    unfinished.push(".new");
    let _ = std::fs::remove_file(&unfinished);
    write_secret(Path::new(&unfinished), text)?;
    std::fs::rename(unfinished, file)
}

fn write_secret(file: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(file)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_key_of_an_id_shows_that_its_theirs() {
        let (me, other) = (Key::from_secret([1; 32]), Key::from_secret([2; 32]));
        let (with, later) = ([3; 32], [4; 32]);
        assert!(me.id() != other.id() && !me.id().is_old());
        assert_eq!(me.sign(&with).by(&with), Some(me.id()));
        // Whoever overheard it can't use it again.
        assert_eq!(me.sign(&with).by(&later), None);
        // Nor does it help to say that it's someone else's.
        let forged = Signed { public: me.sign(&with).public, ..other.sign(&with) };
        assert_eq!(forged.by(&with), None);
    }

    #[test]
    fn a_key_is_kept_and_never_replaced() {
        let folder = std::env::temp_dir().join(format!("taiga-key-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("player.key");
        let key = Key::load(&file).unwrap();
        assert_ne!(key, Key::load(&file).unwrap(), "nobody else gets the same");
        key.save(&file).unwrap();
        key.save(&file).unwrap();
        assert_eq!(Key::load(&file).unwrap(), key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(Key::new().unwrap().save(&file).is_err());
        assert_eq!(Key::load(&file).unwrap(), key);
        std::fs::write(&file, "nonsense").unwrap();
        assert!(Key::load(&file).is_err() && key.save(&file).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
