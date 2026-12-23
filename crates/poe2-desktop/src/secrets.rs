//! API keys and the ChatGPT session, encrypted for this Windows account (ADR-0008).
//!
//! One file in the app's data folder, encrypted by Windows (`win::protect`): copied to another
//! computer or account, it cannot be read. The page never receives a secret, only whether there
//! is one.

use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use poe2_ai::chatgpt::{Session, new_host_id};
use serde::{Deserialize, Serialize};

use crate::{
    kept::{read_patiently, write_whole},
    win,
};

/// Name of the file inside the app's data folder.
pub const SECRETS_FILE: &str = "ai-secrets.bin";

/// What the file holds. No `Debug`: nothing here may reach a log.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Secrets {
    /// Claude API key.
    #[serde(default)]
    pub claude: Option<String>,
    /// `OpenAI` API key.
    #[serde(default)]
    pub openai: Option<String>,
    /// Gemini API key.
    #[serde(default)]
    pub gemini: Option<String>,
    /// Signed-in ChatGPT account.
    #[serde(default)]
    pub chatgpt: Option<Session>,
    /// Random identifier of this computer for the ChatGPT sign-in.
    #[serde(default)]
    host_id: Option<String>,
    /// Registration OpenAI gave this computer, kept after a sign-out for the next sign-in.
    #[serde(default)]
    pub chatgpt_client: Option<String>,
}

/// The file. One change at a time.
pub struct SecretStore {
    path: PathBuf,
    writing: Mutex<()>,
}

impl SecretStore {
    /// The store kept at `path`, which may not exist yet.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            writing: Mutex::new(()),
        }
    }

    /// Reads the file; nothing saved yet means no secret.
    ///
    /// # Errors
    ///
    /// The file exists and cannot be read (another Windows account, damaged).
    pub fn read(&self) -> Result<Secrets, String> {
        self.stored()?
            .map_or_else(|| Ok(Secrets::default()), |stored| opened(&stored))
    }

    /// The file as it is; `None`: there is none.
    fn stored(&self) -> Result<Option<Vec<u8>>, String> {
        match read_patiently(&self.path) {
            Ok(stored) => Ok(Some(stored)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("The saved keys cannot be read: {error}")),
        }
    }

    /// The secrets a change starts from. Those this Windows account cannot open any more are of
    /// no use to anyone: they are replaced. A file that is only busy is not.
    fn usable(&self) -> Result<Secrets, String> {
        let stored = self.stored()?;
        Ok(stored
            .and_then(|stored| opened(&stored).ok())
            .unwrap_or_default())
    }

    /// Changes the secrets and writes them.
    ///
    /// # Errors
    ///
    /// Encryption or writing failed; the old file is then intact.
    pub fn change(&self, change: impl FnOnce(&mut Secrets)) -> Result<(), String> {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut secrets = self.usable()?;
        change(&mut secrets);
        let plain =
            serde_json::to_vec(&secrets).map_err(|_| "The keys cannot be saved".to_owned())?;
        let stored = win::protect(&plain)?;
        write_whole(&self.path, &stored)
            .map_err(|error| format!("The keys cannot be saved: {error:#}"))
    }

    /// This computer's identifier for the ChatGPT sign-in, created the first time.
    ///
    /// # Errors
    ///
    /// It cannot be created or saved.
    pub fn host_id(&self) -> Result<String, String> {
        if let Some(id) = self.usable()?.host_id {
            return Ok(id);
        }
        let id = new_host_id().map_err(|error| error.to_string())?;
        self.change(|secrets| secrets.host_id = Some(id.clone()))?;
        Ok(id)
    }
}

fn opened(stored: &[u8]) -> Result<Secrets, String> {
    // No serde detail in the message: it could quote the content.
    serde_json::from_slice(&win::unprotect(stored)?)
        .map_err(|_| "The saved keys cannot be read".to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn keys_survive_a_restart_and_are_not_readable_in_the_file() {
        let folder = std::env::temp_dir().join(format!("poe2-secrets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join(SECRETS_FILE);
        let store = SecretStore::new(path.clone());
        assert!(store.read().expect("empty").claude.is_none());

        store
            .change(|secrets| secrets.claude = Some("sk-secret".to_owned()))
            .expect("saved");
        let host = store.host_id().expect("id");

        let again = SecretStore::new(path.clone());
        assert_eq!(
            again.read().expect("read").claude.as_deref(),
            Some("sk-secret")
        );
        assert_eq!(again.host_id().expect("same"), host);
        let raw = fs::read(&path).expect("file");
        assert!(!raw.windows(9).any(|part| part == b"sk-secret"));

        fs::write(&path, b"damaged").expect("write");
        assert!(again.read().is_err());
        assert!(again.host_id().is_ok(), "a new sign-in stays possible");
        fs::write(&path, b"damaged").expect("write");
        again
            .change(|secrets| secrets.gemini = Some("k".to_owned()))
            .expect("replaced");
        assert!(again.read().is_ok());
        fs::remove_dir_all(&folder).expect("clean up");
    }
}
