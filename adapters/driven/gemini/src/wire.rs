//! One request to Google and back, with the key.

use std::{
    io::ErrorKind,
    sync::{Arc, OnceLock},
    time::Duration,
};

use domain::{ApiKey, Provider};
use ports::driven::{KeyStore, PortResult};
use ureq::http::HeaderValue;

const BASE_URL: &str = "https://generativelanguage.googleapis.com";
/// The version of the API that Google's examples ask for.
const API_REVISION: &str = "2026-05-20";
/// Google advises at least this for its slowest pictures.
const TIMEOUT: Duration = Duration::from_secs(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Far above any 2K picture. It only stops a runaway reply.
const LARGEST_REPLY: u64 = 100_000_000;

pub struct Wire {
    keys: Arc<dyn KeyStore>,
    /// Read once, because the Keychain may ask the user each time.
    key: OnceLock<ApiKey>,
    pub base_url: String,
    pub timeout: Duration,
}

pub struct Reply {
    pub status: u16,
    pub text: String,
}

/// Why no reply came.
pub struct NoReply {
    pub why: String,
    /// Only a failure to connect is sure to be free. After that Google may have
    /// done the work, and charged for it, without the reply getting here.
    pub free: bool,
}

impl NoReply {
    pub fn free(why: String) -> Self {
        Self { why, free: true }
    }
}

/// Whose key these adapters use.
pub fn provider() -> Provider {
    Provider::parse("gemini").expect("a valid short name")
}

impl Wire {
    pub fn new(keys: Arc<dyn KeyStore>) -> Self {
        Self {
            keys,
            key: OnceLock::new(),
            base_url: BASE_URL.to_owned(),
            timeout: TIMEOUT,
        }
    }

    /// None if none was stored.
    pub fn key(&self) -> PortResult<Option<&ApiKey>> {
        if self.key.get().is_none()
            && let Some(key) = self.keys.load(&provider())?
        {
            return Ok(Some(self.key.get_or_init(|| key)));
        }
        Ok(self.key.get())
    }

    /// Asks once. `work` is what may have been charged, such as "The picture".
    pub fn post(&self, key: &ApiKey, body: String, work: &str) -> Result<Reply, NoReply> {
        let mut secret =
            HeaderValue::from_str(key.reveal()).map_err(|e| NoReply::free(e.to_string()))?;
        secret.set_sensitive(true);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(self.timeout))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .http_status_as_error(false)
            // The key goes to one address only.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .into();
        let mut response = agent
            .post(format!("{}/v1beta/interactions", self.base_url))
            .header("x-goog-api-key", secret)
            .header("api-revision", API_REVISION)
            .header("content-type", "application/json")
            .send(body)
            .map_err(|e| unanswered(&e, work))?;
        let text = response
            .body_mut()
            .with_config()
            .limit(LARGEST_REPLY)
            .read_to_string()
            .map_err(|e| unanswered(&e, work))?;
        Ok(Reply {
            status: response.status().as_u16(),
            text,
        })
    }
}

fn unanswered(error: &ureq::Error, work: &str) -> NoReply {
    use ureq::{Error, Timeout};
    let free = match error {
        Error::HostNotFound | Error::ConnectionFailed => true,
        Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
        Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::ConnectionRefused
                | ErrorKind::HostUnreachable
                | ErrorKind::NetworkUnreachable
                | ErrorKind::NetworkDown
        ),
        _ => false,
    };
    let why = if free {
        format!("cannot reach Google; check the internet connection ({error}). Nothing was charged")
    } else {
        let what = match error {
            Error::Timeout(_) => "Gemini took too long to answer".to_owned(),
            _ => format!("the connection to Google broke ({error})"),
        };
        format!(
            "{what}. {work} may have been charged, \
             so look at your usage in Google AI Studio before trying again"
        )
    };
    NoReply { why, free }
}
