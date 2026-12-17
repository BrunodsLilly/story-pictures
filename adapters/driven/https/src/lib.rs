//! What the paid adapters share: one request to a provider with the person's key,
//! asked once, and what may be said about it when it fails. Not an adapter
//! itself, and it knows no provider.

pub mod json;
#[cfg(any(test, feature = "testing"))]
pub mod stand_in;
#[cfg(test)]
mod tests;

use std::{
    io::ErrorKind,
    sync::{Arc, OnceLock},
    time::Duration,
};

use domain::{ApiKey, Provider};
use ports::driven::{KeyStore, PortError, PortResult, ThinkError};
use ureq::http::HeaderValue;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Far above any 2K picture. It only stops a runaway reply.
const LARGEST_REPLY: u64 = 100_000_000;

/// One provider, and what to call it.
pub struct Service {
    /// The short name that its key is kept under, as in `story key set gemini`.
    pub id: &'static str,
    /// Such as "Gemini".
    pub product: &'static str,
    /// Such as "Google".
    pub company: &'static str,
    /// Where a person sees what was charged.
    pub usage: &'static str,
    pub base_url: &'static str,
    /// The header that carries the key, and what stands before the key in it.
    pub key_header: (&'static str, &'static str),
    pub headers: &'static [(&'static str, &'static str)],
    pub timeout: Duration,
}

impl Service {
    /// Whose key it uses.
    pub fn provider(&self) -> Provider {
        Provider::parse(self.id).expect("a valid short name")
    }
}

pub struct Wire {
    service: &'static Service,
    keys: Arc<dyn KeyStore>,
    /// Read once, because the Keychain may ask the user each time.
    key: OnceLock<ApiKey>,
    base_url: String,
    timeout: Duration,
}

pub struct Reply {
    pub status: u16,
    pub text: String,
}

/// Why no reply came.
pub struct NoReply {
    pub why: String,
    /// Only a failure to connect is sure to be free. After that the provider may
    /// have done the work, and charged for it, without the reply getting here.
    pub free: bool,
}

impl NoReply {
    /// `doing` is what it was for, such as "thinking with Gemini".
    pub fn while_thinking(self, doing: &str) -> ThinkError {
        let error = PortError::new(doing, self.why);
        if self.free {
            ThinkError::Free(error)
        } else {
            ThinkError::MaybeCharged(error)
        }
    }
}

impl Wire {
    pub fn new(service: &'static Service, keys: Arc<dyn KeyStore>) -> Self {
        Self {
            service,
            keys,
            key: OnceLock::new(),
            base_url: service.base_url.to_owned(),
            timeout: service.timeout,
        }
    }

    /// Sends requests, and the key with them, somewhere other than the provider.
    pub fn at(mut self, base_url: &str) -> Self {
        self.base_url = base_url.trim_end_matches('/').to_owned();
        self
    }

    /// For the whole request, until the last byte of the reply.
    pub fn waiting(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Fails if none was stored, and says how to store one.
    pub fn key(&self, doing: &str) -> PortResult<&ApiKey> {
        if let Some(key) = self.key.get() {
            return Ok(key);
        }
        let Service { id, product, .. } = self.service;
        let key = self.keys.load(&self.service.provider())?.ok_or_else(|| {
            let why = format!(
                "there is no {product} API key yet; on a Mac, store one with: story key set {id}"
            );
            PortError::new(doing, why)
        })?;
        Ok(self.key.get_or_init(|| key))
    }

    /// Asks once. `work` is what may have been charged, such as "The picture".
    pub fn post(
        &self,
        path: &str,
        key: &ApiKey,
        body: String,
        work: &str,
    ) -> Result<Reply, NoReply> {
        let (header, before) = self.service.key_header;
        let mut secret = HeaderValue::from_str(&format!("{before}{}", key.reveal()))
            // Without the cause, which is about the key.
            .map_err(|_| NoReply {
                why: "the API key has letters that cannot be sent; store it again".into(),
                free: true,
            })?;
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
        let mut request = agent
            .post(format!("{}{path}", self.base_url))
            .header(header, secret)
            .header("content-type", "application/json");
        for (name, value) in self.service.headers {
            request = request.header(*name, *value);
        }
        let mut response = request.send(body).map_err(|e| self.unanswered(&e, work))?;
        let text = response
            .body_mut()
            .with_config()
            .limit(LARGEST_REPLY)
            .read_to_string()
            .map_err(|e| self.unanswered(&e, work))?;
        Ok(Reply {
            status: response.status().as_u16(),
            text,
        })
    }

    fn unanswered(&self, error: &ureq::Error, work: &str) -> NoReply {
        use ureq::{Error, Timeout};
        let Service {
            product,
            company,
            usage,
            ..
        } = self.service;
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
            format!(
                "cannot reach {company}; check the internet connection ({error}). \
                 Nothing was charged"
            )
        } else {
            let what = match error {
                Error::Timeout(_) => format!("{product} took too long to answer"),
                _ => format!("the connection to {company} broke ({error})"),
            };
            format!(
                "{what}. {work} may have been charged, \
                 so look at your usage in {usage} before trying again"
            )
        };
        NoReply { why, free }
    }
}

/// The other side's own words: one short line, without the key if it was echoed.
/// It starts with a colon, or is empty.
pub fn detail(message: &str, key: &ApiKey) -> String {
    const LONGEST: usize = 200;
    let hidden = message.replace(key.reveal(), "[key]");
    let line = hidden.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = line.chars().take(LONGEST).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    let short = short.trim_end_matches('.');
    if short.is_empty() {
        String::new()
    } else {
        format!(": {short}")
    }
}
