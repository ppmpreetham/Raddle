use std::{
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    str,
};

use pgp::{
    composed::{Deserializable, DetachedSignature, SignedPublicKey},
    packet::Signature,
    types::{Fingerprint, KeyDetails},
};

use super::{HEX_UPPER, Problem};

fn upper<'b>(bytes: &[u8], buffer: &'b mut [u8; 64]) -> &'b str {
    let length = bytes.len().min(32);
    bytes.iter().zip(buffer.chunks_mut(2)).for_each(|(byte, pair)| {
        pair[0] = HEX_UPPER[usize::from(byte >> 4)];
        pair[1] = HEX_UPPER[usize::from(byte & 0x0f)];
    });
    str::from_utf8(&buffer[..length * 2]).expect("hex digits are ascii")
}

fn issuer(signature: &Signature) -> Option<[u8; 8]> {
    let mut id = [0; 8];
    if let Some(key) = signature.issuer_key_id().first() {
        id.copy_from_slice(key.as_ref());
        return Some(id);
    }
    let fingerprint = signature.issuer_fingerprint().into_iter().next()?;
    let bytes = fingerprint.as_bytes();
    let start = match fingerprint {
        Fingerprint::V6(_) => 0,
        _ => bytes.len().checked_sub(8)?,
    };
    id.copy_from_slice(bytes.get(start..start + 8)?);
    Some(id)
}

pub struct Keyring {
    keys: Vec<SignedPublicKey>,
}

impl Keyring {
    pub fn load(path: Option<&Path>) -> Self {
        let mut keyring = Self { keys: Vec::new() };
        if let Some(path) = path {
            keyring.add(path);
        }
        keyring
    }

    fn add(&mut self, path: &Path) {
        let Ok(file) = File::open(path) else {
            return;
        };
        if let Ok((keys, _)) = SignedPublicKey::from_reader_many(BufReader::new(file)) {
            self.keys.extend(keys.filter_map(Result::ok));
        }
    }

    fn find(&self, id: [u8; 8]) -> Option<(&SignedPublicKey, Option<usize>)> {
        self.keys.iter().find_map(|key| {
            if key.primary_key.legacy_key_id().as_ref() == id.as_slice() {
                return Some((key, None));
            }
            key.public_subkeys
                .iter()
                .position(|subkey| subkey.key.legacy_key_id().as_ref() == id.as_slice())
                .map(|index| (key, Some(index)))
        })
    }

    fn located(&mut self, id: [u8; 8], download: &mut impl FnMut(&str) -> Option<PathBuf>) -> bool {
        if self.find(id).is_some() {
            return true;
        }
        let mut buffer = [0; 64];
        if let Some(path) = download(upper(&id, &mut buffer)) {
            self.add(&path);
        }
        self.find(id).is_some()
    }
}

const IGNORED: u8 = 1;
const MISSING: u8 = 2;
const FAILED: u8 = 4;
const TRUSTED: u8 = 8;
const UNTRUSTED: u8 = 16;

pub struct Rules<'r> {
    pub trusted: &'r dyn Fn(&str) -> bool,
    pub ignored: &'r dyn Fn(&str) -> bool,
}

pub fn verify(
    (file, signature): (&Path, &Path),
    keyring: &mut Keyring,
    download: &mut impl FnMut(&str) -> Option<PathBuf>,
    rules: &Rules<'_>,
) -> Option<Problem> {
    let Ok(reader) = File::open(signature) else {
        return Some(Problem::Corrupt);
    };
    let Ok((signatures, _)) = DetachedSignature::from_reader_many(BufReader::new(reader)) else {
        return Some(Problem::Corrupt);
    };
    let mut outcome = 0;
    let mut any = false;
    for parsed in signatures {
        let Ok(DetachedSignature { signature }) = parsed else {
            return Some(Problem::Corrupt);
        };
        any = true;
        let Some(id) = issuer(&signature) else {
            outcome |= MISSING;
            continue;
        };
        let mut buffer = [0; 64];
        if (rules.ignored)(upper(&id, &mut buffer)) {
            outcome |= IGNORED;
            continue;
        }
        if !keyring.located(id, download) {
            outcome |= MISSING;
            continue;
        }
        let Some((key, subkey)) = keyring.find(id) else {
            continue;
        };
        let fingerprint = match subkey {
            Some(index) => key.public_subkeys[index].key.fingerprint(),
            None => key.primary_key.fingerprint(),
        };
        let mut printed = [0; 64];
        let fingerprint = upper(fingerprint.as_bytes(), &mut printed);
        if (rules.ignored)(fingerprint) {
            outcome |= IGNORED;
            continue;
        }
        let Ok(content) = File::open(file) else {
            outcome |= FAILED;
            continue;
        };
        let content = BufReader::new(content);
        let verified = match subkey {
            Some(index) => signature.verify(&key.public_subkeys[index].key, content),
            None => signature.verify(&key.primary_key, content),
        };
        if verified.is_err() {
            outcome |= FAILED;
        } else if (rules.trusted)(fingerprint) || (rules.trusted)(upper(&id, &mut buffer)) {
            outcome |= TRUSTED;
        } else {
            outcome |= UNTRUSTED;
        }
    }
    if !any {
        return Some(Problem::Invalid);
    }
    let errors = outcome & (MISSING | FAILED | UNTRUSTED) != 0;
    if outcome & IGNORED != 0 && !errors && outcome & TRUSTED == 0 {
        return Some(Problem::IgnoredOnly);
    }
    errors.then_some(Problem::Signature {
        untrusted: outcome & UNTRUSTED != 0,
    })
}
