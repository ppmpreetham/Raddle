use std::{fmt, fs::File, io::Read, path::Path};

use md5::Md5;
use sha1::Sha1;
use sha2::{Sha256, Sha512};

use super::{DIGEST_BUFFER, HEX_DIGITS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

const KINDS: [(Kind, &str); 4] = [
    (Kind::Md5, "md5"),
    (Kind::Sha1, "sha1"),
    (Kind::Sha256, "sha256"),
    (Kind::Sha512, "sha512"),
];

#[derive(Clone, Copy)]
pub struct Digest {
    bytes: [u8; 64],
    len: usize,
}

impl PartialEq for Digest {
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl Digest {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub fn matches(&self, hex: &str) -> bool {
        hex.len() == self.len * 2
            && hex
                .as_bytes()
                .chunks(2)
                .zip(self.as_bytes())
                .all(|(pair, byte)| pair_eq(pair, *byte))
    }
}

fn pair_eq(pair: &[u8], byte: u8) -> bool {
    pair == [HEX_DIGITS[usize::from(byte >> 4)], HEX_DIGITS[usize::from(byte & 0x0f)]]
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_bytes().iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

fn hashed<D: sha2::Digest>(mut file: File) -> Option<Digest> {
    let mut hasher = D::new();
    let mut buffer = [0; DIGEST_BUFFER];
    loop {
        match file.read(&mut buffer).ok()? {
            0 => break,
            read => hasher.update(&buffer[..read]),
        }
    }
    let output = hasher.finalize();
    let mut bytes = [0; 64];
    bytes[..output.len()].copy_from_slice(&output);
    Some(Digest {
        bytes,
        len: output.len(),
    })
}

impl Kind {
    pub fn parse(name: &str) -> Option<Self> {
        KINDS.iter().find(|(_, known)| *known == name).map(|&(kind, _)| kind)
    }

    pub fn name(self) -> &'static str {
        KINDS
            .iter()
            .find(|(known, _)| *known == self)
            .map_or_default(|&(_, name)| name)
    }

    pub fn digest(self, path: &Path) -> Option<Digest> {
        let file = File::open(path).ok()?;
        match self {
            Self::Md5 => hashed::<Md5>(file),
            Self::Sha1 => hashed::<Sha1>(file),
            Self::Sha256 => hashed::<Sha256>(file),
            Self::Sha512 => hashed::<Sha512>(file),
        }
    }
}
