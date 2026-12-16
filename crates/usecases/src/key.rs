use domain::ApiKey;
use person::KeepKey;
use ports::driving::AppResult;

use crate::UseCases;

impl KeepKey for UseCases {
    fn keep(&self, key: &str) -> AppResult<()> {
        Ok(self.keys.save(&ApiKey::parse(key)?)?)
    }
}
