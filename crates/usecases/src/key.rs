use domain::{ApiKey, Provider};
use person::KeepKey;
use ports::driving::AppResult;

use crate::UseCases;

impl KeepKey for UseCases {
    fn keep(&self, provider: &Provider, key: &str) -> AppResult<()> {
        Ok(self.keys.save(provider, &ApiKey::parse(key)?)?)
    }
}
