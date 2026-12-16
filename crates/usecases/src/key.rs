use domain::ApiKey;
use ports::driving::{AppResult, KeepKey};

use crate::UseCases;

impl KeepKey for UseCases {
    fn keep(&self, key: &str) -> AppResult<()> {
        Ok(self.keys.save(&ApiKey::parse(key)?)?)
    }
}
