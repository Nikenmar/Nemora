//! The account and the repository, as both threads of the service need them. A renewal of the token is
//! good once, so whoever finds the token ended renews it while the other waits.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nemora_core::sync::Trouble;

use super::github::{GitHub, Token};
use super::{Home, Problem};

/// A token is renewed this long before it ends.
const RENEWED_BEFORE: i64 = 10 * 60_000;

pub(super) struct Access {
    pub github: GitHub,
    home: Arc<dyn Home>,
    token: Mutex<Option<Token>>,
    /// The address of the repository that is synced with; `None` before the first meeting is over.
    place: Mutex<Option<String>>,
}

impl Access {
    pub fn new(github: GitHub, home: Arc<dyn Home>, place: Option<String>) -> Self {
        let token = home.secret().and_then(|s| serde_json::from_str(&s).ok());
        Self { github, home, token: Mutex::new(token), place: Mutex::new(place) }
    }

    pub fn is_signed_in(&self) -> bool {
        held(&self.token).is_some()
    }

    pub fn place(&self) -> Option<String> {
        held(&self.place).clone()
    }

    pub fn set_place(&self, place: Option<String>) {
        *held(&self.place) = place;
    }

    pub fn keep(&self, token: Option<Token>) {
        self.put(&mut held(&self.token), token);
    }

    fn put(&self, kept: &mut Option<Token>, token: Option<Token>) {
        let secret = token.as_ref().and_then(|t| serde_json::to_string(t).ok());
        if let Err(error) = self.home.keep_secret(secret.as_deref()) {
            // It holds until Nemora is closed.
            log::warn!("cloud sync: the sign-in was not kept: {error}");
        }
        *kept = token;
    }

    /// A token that holds: a new one if this one is about to end or is the one that was `refused`.
    pub fn token(&self, now: i64, refused: Option<&str>) -> Result<String, Problem> {
        let mut kept = held(&self.token);
        let token = kept.clone().ok_or(Problem::SignIn)?;
        let ends = token.until.is_some_and(|until| until - now < RENEWED_BEFORE);
        if !ends && refused != Some(token.access.as_str()) {
            return Ok(token.access);
        }
        let renewal = token.renewal.ok_or(Problem::SignIn)?;
        match self.github.renew(&renewal, now) {
            Ok(token) => {
                let access = token.access.clone();
                self.put(&mut kept, Some(token));
                Ok(access)
            }
            Err(trouble) => {
                if trouble == Trouble::SignIn {
                    self.put(&mut kept, None);
                }
                Err(trouble.into())
            }
        }
    }
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}
