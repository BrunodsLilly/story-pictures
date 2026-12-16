//! The API key in the Mac's login Keychain. It calls the system directly: the
//! `security` command would put the key in its arguments, where other programs
//! can read it.
//!
//! No test touches the real Keychain, so this crate has none. Keep it this small.
#![cfg(target_os = "macos")]

use domain::ApiKey;
use ports::driven::{KeyStore, PortError, PortResult};
use security_framework::passwords::{get_generic_password, set_generic_password};

/// How the item is listed in the Keychain Access app.
const SERVICE: &str = "story-pictures";
const ACCOUNT: &str = "gemini-api-key";

/// `errSecItemNotFound` in Apple's Security framework.
const NOT_FOUND: i32 = -25300;

pub struct Keychain;

impl KeyStore for Keychain {
    fn save(&self, key: &ApiKey) -> PortResult<()> {
        set_generic_password(SERVICE, ACCOUNT, key.reveal().as_bytes())
            .map_err(|e| PortError::new("saving the key in the Keychain", e))
    }

    fn load(&self) -> PortResult<Option<ApiKey>> {
        const READING: &str = "reading the key from the Keychain";
        let bytes = match get_generic_password(SERVICE, ACCOUNT) {
            Ok(bytes) => bytes,
            Err(e) if e.code() == NOT_FOUND => return Ok(None),
            Err(e) => return Err(PortError::new(READING, e)),
        };
        // Bytes that are not text cannot be a key either.
        let key = ApiKey::parse(&String::from_utf8_lossy(&bytes));
        key.map(Some).map_err(|e| PortError::new(READING, e))
    }
}
