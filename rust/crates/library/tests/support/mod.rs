use resona_library::{Error, Keychain, Result};

/// Same deterministic stand-in as tests/local-library.test.ts.
pub struct TestKeychain;
impl Keychain for TestKeychain {
    fn encrypt_string(&self, value: &str) -> Result<Vec<u8>> {
        Ok(value.bytes().rev().collect())
    }
    fn decrypt_string(&self, bytes: &[u8]) -> Result<String> {
        String::from_utf8(bytes.iter().rev().copied().collect()).map_err(|_| Error::Locked)
    }
}
