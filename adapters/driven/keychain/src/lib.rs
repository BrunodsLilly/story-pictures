//! The API keys in the Mac's login Keychain. It calls the system directly: the
//! `security` command would put a key in its arguments, where other programs
//! can read it.
//!
//! No test touches the real Keychain, so almost nothing here has one. Keep it
//! this small.
#![cfg(target_os = "macos")]

use domain::{ApiKey, Provider};
use ports::driven::{KeyStore, PortError, PortResult};
use security_framework::passwords::{get_generic_password, set_generic_password};

/// How the item is listed in the Keychain Access app.
const SERVICE: &str = "story-pictures";

/// `errSecItemNotFound` in Apple's Security framework.
const NOT_FOUND: i32 = -25300;

pub struct Keychain;

/// The item's account, such as `acme-api-key`.
fn account(provider: &Provider) -> String {
    format!("{}-api-key", provider.as_str())
}

impl KeyStore for Keychain {
    fn save(&self, provider: &Provider, key: &ApiKey) -> PortResult<()> {
        set_generic_password(SERVICE, &account(provider), key.reveal().as_bytes())
            .map_err(|e| PortError::new("saving the key in the Keychain", e))
    }

    fn load(&self, provider: &Provider) -> PortResult<Option<ApiKey>> {
        const READING: &str = "reading the key from the Keychain";
        let bytes = match get_generic_password(SERVICE, &account(provider)) {
            Ok(bytes) => bytes,
            Err(e) if e.code() == NOT_FOUND => return Ok(None),
            Err(e) => return Err(PortError::new(READING, e)),
        };
        // Bytes that are not text cannot be a key either.
        let key = ApiKey::parse(&String::from_utf8_lossy(&bytes));
        key.map(Some).map_err(|e| PortError::new(READING, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_stored_before_there_were_providers_is_still_found() {
        let gemini = Provider::parse("gemini").unwrap();
        assert_eq!(account(&gemini), "gemini-api-key");
    }
}
