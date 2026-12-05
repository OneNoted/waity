//! The protocol's AES/CFB8 stream encryption and Minecraft's signed SHA-1 server hash.

use std::io::{self, Read, Write};

use aes::Aes128;
use cfb8::cipher::generic_array::GenericArray;
use cfb8::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use sha1::{Digest, Sha1};

/// Encrypts everything written to `W`. The shared secret is both key and IV.
pub struct Encrypt<W> {
    inner: W,
    cipher: cfb8::Encryptor<Aes128>,
}

impl<W> Encrypt<W> {
    pub fn new(inner: W, secret: &[u8; 16]) -> Self {
        Encrypt { inner, cipher: cfb8::Encryptor::new(&(*secret).into(), &(*secret).into()) }
    }

    pub fn get_ref(&self) -> &W {
        &self.inner
    }
}

impl<W: Write> Write for Encrypt<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut data = buf.to_vec();
        for byte in &mut data {
            self.cipher.encrypt_block_mut(GenericArray::from_mut_slice(std::slice::from_mut(byte)));
        }
        self.inner.write_all(&data)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Decrypts everything read from `R`.
pub struct Decrypt<R> {
    inner: R,
    cipher: cfb8::Decryptor<Aes128>,
}

impl<R> Decrypt<R> {
    pub fn new(inner: R, secret: &[u8; 16]) -> Self {
        Decrypt { inner, cipher: cfb8::Decryptor::new(&(*secret).into(), &(*secret).into()) }
    }
}

impl<R: Read> Read for Decrypt<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        for byte in &mut buf[..n] {
            self.cipher.decrypt_block_mut(GenericArray::from_mut_slice(std::slice::from_mut(byte)));
        }
        Ok(n)
    }
}

/// The hash Mojang's session server expects: the SHA-1 of `parts` read as a signed
/// big-endian integer and written in hex without leading zeros.
pub fn server_hash(parts: &[&[u8]]) -> String {
    let mut sha = Sha1::new();
    for part in parts {
        sha.update(part);
    }
    let mut digest: [u8; 20] = sha.finalize().into();
    let negative = digest[0] & 0x80 != 0;
    if negative {
        let mut carry = true;
        for byte in digest.iter_mut().rev() {
            *byte = !*byte;
            if carry {
                *byte = byte.wrapping_add(1);
                carry = *byte == 0;
            }
        }
    }
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let hex = hex.trim_start_matches('0');
    format!("{}{}", if negative { "-" } else { "" }, if hex.is_empty() { "0" } else { hex })
}
