//! Local credential files written with owner-only permissions.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::LlmError;
use crate::oauth::OAuthTokens;

/// One `ChatGPT` account registration.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredAccount {
    /// Account email from the ID token, if present.
    pub email: Option<String>,
    /// Issuer.
    pub issuer: String,
    /// Subject.
    pub subject: String,
    /// Issued `oaiapp_...` client id.
    pub client_id: String,
    /// Host id.
    pub ext_agent_host_id: String,
    /// ID token retained for `id_token_hint`.
    pub id_token: String,
    /// Access token.
    pub access_token: String,
    /// Refresh token.
    pub refresh_token: Option<String>,
    /// Token type.
    pub token_type: String,
    /// Lifetime in seconds.
    pub expires_in: u64,
    /// Granted scopes.
    pub scopes: Vec<String>,
    /// When the record was saved (RFC 3339).
    pub saved_at: String,
}

/// Directory of credential JSON files.
#[derive(Clone, Debug)]
pub struct CredentialStore {
    root: PathBuf,
    host_id_path: PathBuf,
}

impl CredentialStore {
    /// Store under `root` (created on demand).
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        let host_id_path = root.join("host_id");
        Self { root, host_id_path }
    }

    /// Load or create the stable `urn:uuid:...` host id.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] on I/O failure.
    pub fn host_id(&self) -> Result<String, LlmError> {
        fs::create_dir_all(&self.root).map_err(|err| LlmError::Store(err.to_string()))?;
        if self.host_id_path.is_file() {
            let text = fs::read_to_string(&self.host_id_path)
                .map_err(|err| LlmError::Store(err.to_string()))?;
            return Ok(text.trim().to_string());
        }
        let id = format!("urn:uuid:{}", uuid::Uuid::new_v4());
        write_private(&self.host_id_path, id.as_bytes())?;
        Ok(id)
    }

    /// Persist issued client id for later sign-in.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] on I/O failure.
    pub fn save_client_id(&self, client_id: &str) -> Result<(), LlmError> {
        fs::create_dir_all(&self.root).map_err(|err| LlmError::Store(err.to_string()))?;
        write_private(&self.root.join("client_id"), client_id.as_bytes())
    }

    /// Load a previously issued client id.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] on I/O failure.
    pub fn client_id(&self) -> Result<Option<String>, LlmError> {
        let path = self.root.join("client_id");
        if !path.is_file() {
            return Ok(None);
        }
        let text = fs::read_to_string(path).map_err(|err| LlmError::Store(err.to_string()))?;
        Ok(Some(text.trim().to_string()))
    }

    /// Save tokens for the current account.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] on I/O failure.
    pub fn save_account(&self, account: &StoredAccount) -> Result<(), LlmError> {
        fs::create_dir_all(&self.root).map_err(|err| LlmError::Store(err.to_string()))?;
        let json =
            serde_json::to_vec_pretty(account).map_err(|err| LlmError::Store(err.to_string()))?;
        write_private(&self.root.join("chatgpt.json"), &json)
    }

    /// Load the saved `ChatGPT` account.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] on I/O or JSON failure.
    pub fn load_account(&self) -> Result<Option<StoredAccount>, LlmError> {
        let path = self.root.join("chatgpt.json");
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = fs::read(path).map_err(|err| LlmError::Store(err.to_string()))?;
        let account =
            serde_json::from_slice(&bytes).map_err(|err| LlmError::Store(err.to_string()))?;
        Ok(Some(account))
    }

    /// Update tokens after refresh.
    ///
    /// # Errors
    ///
    /// Returns [`LlmError::Store`] when no account is stored or I/O fails.
    pub fn update_tokens(&self, tokens: &OAuthTokens) -> Result<(), LlmError> {
        let mut account = self
            .load_account()?
            .ok_or_else(|| LlmError::MissingCredential("no ChatGPT account stored".into()))?;
        account.access_token.clone_from(&tokens.access_token);
        if let Some(refresh) = &tokens.refresh_token {
            account.refresh_token = Some(refresh.clone());
        }
        if let Some(id_token) = &tokens.id_token {
            account.id_token.clone_from(id_token);
        }
        account.expires_in = tokens.expires_in.unwrap_or(account.expires_in);
        if !tokens.scopes.is_empty() {
            account.scopes.clone_from(&tokens.scopes);
        }
        self.save_account(&account)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), LlmError> {
    fs::write(path, bytes).map_err(|err| LlmError::Store(err.to_string()))?;
    set_owner_only(path)
}

#[cfg(unix)]
fn set_owner_only(path: &Path) -> Result<(), LlmError> {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(0o600);
    fs::set_permissions(path, perms).map_err(|err| LlmError::Store(err.to_string()))
}

#[cfg(not(unix))]
fn set_owner_only(_path: &Path) -> Result<(), LlmError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::CredentialStore;

    #[test]
    fn host_id_is_stable_and_file_is_private() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CredentialStore::new(dir.path());
        let first = store.host_id().expect("host id");
        let second = store.host_id().expect("host id reuse");
        assert_eq!(first, second);
        assert!(first.starts_with("urn:uuid:"), "uuid host id format");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join("host_id"))
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "credential files are owner-only");
        }
    }
}
