use std::{
    fmt,
    fs::File,
    io::{self, Read},
    path::Path,
};

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest as _, Sha256, Sha512};

use super::{DIGEST_BUFFER, HEX_DIGITS, VERIFICATION_PGP, VerificationError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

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

    #[must_use]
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

fn finished<D: sha2::Digest>(hasher: D) -> Digest {
    let output = hasher.finalize();
    let mut bytes = [0; 64];
    bytes[..output.len()].copy_from_slice(&output);
    Digest {
        bytes,
        len: output.len(),
    }
}

fn update<D: sha2::Digest>(hasher: &mut Option<D>, chunk: &[u8]) {
    if let Some(hasher) = hasher {
        hasher.update(chunk);
    }
}

impl Kind {
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "md5" => Some(Self::Md5),
            "sha1" => Some(Self::Sha1),
            "sha256" => Some(Self::Sha256),
            "sha512" => Some(Self::Sha512),
            _ => None,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha256 => "sha256",
            Self::Sha512 => "sha512",
        }
    }

    pub fn digests(path: &Path, kinds: impl Iterator<Item = Self>) -> io::Result<impl Fn(Self) -> Option<Digest>> {
        let mut wanted = [false; 4];
        kinds.for_each(|kind| wanted[kind as usize] = true);
        let mut md5 = wanted[Self::Md5 as usize].then(Md5::new);
        let mut sha1 = wanted[Self::Sha1 as usize].then(Sha1::new);
        let mut sha256 = wanted[Self::Sha256 as usize].then(Sha256::new);
        let mut sha512 = wanted[Self::Sha512 as usize].then(Sha512::new);
        let mut file = File::open(path)?;
        let mut buffer = [0; DIGEST_BUFFER];
        loop {
            let chunk = match file.read(&mut buffer)? {
                0 => break,
                read => &buffer[..read],
            };
            update(&mut md5, chunk);
            update(&mut sha1, chunk);
            update(&mut sha256, chunk);
            update(&mut sha512, chunk);
        }
        let digests = [
            md5.map(finished),
            sha1.map(finished),
            sha256.map(finished),
            sha512.map(finished),
        ];
        Ok(move |kind: Self| digests[kind as usize])
    }

    pub fn requested(requested: &[String]) -> Result<impl Iterator<Item = Self> + Clone, VerificationError> {
        let pgp = requested.iter().any(|kind| kind == VERIFICATION_PGP);
        match (pgp, requested.len()) {
            (true, 1) => Err(VerificationError::PgpFallback),
            (true, _) => Err(VerificationError::Pgp),
            (false, _) => Ok(requested.iter().filter_map(|kind| Self::parse(kind))),
        }
    }
}

pub fn encoded<'b>(bytes: &[u8], digits: &[u8; 16], buffer: &'b mut [u8]) -> &'b str {
    assert!(buffer.len() >= bytes.len() * 2, "hex buffer holds every byte");
    let length = bytes.len();
    bytes.iter().zip(buffer.chunks_mut(2)).for_each(|(byte, pair)| {
        pair[0] = digits[usize::from(byte >> 4)];
        pair[1] = digits[usize::from(byte & 0x0f)];
    });
    std::str::from_utf8(&buffer[..length * 2]).expect("hex digits are ascii")
}
