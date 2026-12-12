//! The sign-in to an MCP server kept in one file the account owns.
//!
//! `mcp-oauth/<alias>.<digest>.json` sits in the state directory and is made private to the account,
//! which [`crate::oauth`] does for every sign-in that keeps its tokens in a file. It holds a version,
//! the two tokens, the instant the access token expires, the token endpoint the person was shown
//! and the client the sign-in was made under, so a refresh presents the client and goes to the host
//! the sign-in was made with. The digest in the name is the declaration's: a declaration that was
//! changed names another file, and has no sign-in.

use crate::Secret;
use crate::oauth::{self, AccountError, Defect, Kind, Refused, Renewed};
use crate::secret::Document;
use std::path::{Path, PathBuf};

/// The directory in the state directory the files are kept in.
const DIRECTORY: &str = "mcp-oauth";

/// The file a [`Kind`] names. The file of a sign-in is [`path`], which is one of many in the
/// directory.
const FILE: &str = "mcp-oauth/sign-in.json";

/// The claim taken while a file of the directory is written or removed.
const CLAIM: &str = "mcp-oauth.lock";

/// A signed-in MCP server.
///
/// No equality, which the tokens it holds do not have: see [`Secret`].
#[derive(Debug, Clone)]
pub struct Account {
    /// What a request to the server carries.
    pub access_token: Secret,
    /// What mints another access token.
    pub refresh_token: Secret,
    /// The instant the access token expires, in seconds since 1970-01-01.
    pub expires_at: u64,
    /// The client the sign-in was made under.
    pub client_id: String,
    /// The secret of that client, where it has one.
    pub client_secret: Option<Secret>,
    /// Where the refresh token is presented: the endpoint the person was shown.
    pub token_endpoint: String,
}

/// The MCP sign-in as the file and the renewer of [`oauth`] state it: which file, what it holds, and
/// what presenting its refresh token looks like.
pub struct McpOauth;

impl Kind for McpOauth {
    type Account = Account;
    type Hosts = ();
    const FILE: &'static str = FILE;
    const CLAIM: &'static str = CLAIM;

    fn encode(account: &Account) -> Secret {
        encode(account)
    }

    fn decode(raw: &str) -> Result<Account, AccountError> {
        decode(raw)
    }

    fn access(account: &Account) -> &Secret {
        &account.access_token
    }

    fn refresh(account: &Account) -> &Secret {
        &account.refresh_token
    }

    fn expires_at(account: &Account) -> u64 {
        account.expires_at
    }

    fn replace(
        current: &Account,
        access: Secret,
        refresh: Option<Secret>,
        expires_at: u64,
    ) -> Account {
        Account {
            access_token: access,
            refresh_token: refresh.unwrap_or_else(|| current.refresh_token.clone()),
            expires_at,
            ..current.clone()
        }
    }

    fn renew(agent: &ureq::Agent, _hosts: &(), account: &Account) -> Result<Renewed, Refused> {
        super::exchange::refresh(agent, account)
    }
}

/// Where the sign-in of `alias` for the declaration digested as `digest` is kept.
///
/// Both words are refused unless they are what the declaration reader makes: an alias of letters,
/// digits, `-` and `_`, and 64 hexadecimal digits. Either goes into a file name, so one that held a
/// separator would name a file outside the directory.
pub fn path(alias: &str, digest: &str) -> Result<PathBuf, AccountError> {
    if !is_name(alias) || !is_digest(digest) {
        return Err(AccountError::Nowhere {
            detail: "the alias or the digest is not one a file can be named for".to_string(),
        });
    }
    crate::store::beside(&format!("{DIRECTORY}/{alias}.{digest}.json")).map_err(|failure| {
        let crate::StoreError::Unusable { detail } = failure;
        AccountError::Nowhere { detail }
    })
}

/// Whether `alias` is what the declaration reader makes: letters, digits, `-` and `_`.
fn is_name(alias: &str) -> bool {
    !alias.is_empty()
        && alias.len() <= 64
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Whether `digest` is 64 hexadecimal digits.
fn is_digest(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Forget the sign-in of `alias` for the declaration digested as `digest`. Whether there was one is
/// the answer; none is not a failure. This removes the copy here and ends nothing at the server.
pub fn forget(alias: &str, digest: &str) -> Result<bool, AccountError> {
    oauth::forget_at::<McpOauth>(&path(alias, digest)?)
}

/// Forget every sign-in of `alias` kept under the state directory `state`, whatever declaration it
/// was made for, and no sign-in of another alias. How many were removed is the answer; none is not a
/// failure. A declaration that was changed names another file, so an alias can have left files behind
/// under earlier digests, and removing the declaration is when they stop being of any use. This ends
/// nothing at the server.
///
/// `state` is the directory [`path`] keeps its files under, which a caller that already holds it
/// passes, so that what is removed is what the caller reads the declarations from.
pub fn forget_every(state: &Path, alias: &str) -> Result<usize, AccountError> {
    let directory = state.join(DIRECTORY);
    let mut removed = 0;
    for digest in digests_of(&directory, alias)? {
        if oauth::forget_at::<McpOauth>(&directory.join(format!("{alias}.{digest}.json")))? {
            removed += 1;
        }
    }
    Ok(removed)
}

/// The digests `alias` has a file for in `directory`, which is what `<alias>.<digest>.json` names.
///
/// The name is read whole: a file of another alias that only starts with these letters, such as
/// `mail-2.<digest>.json` for `mail`, has no digest after `mail.`, and a name whose digest is not 64
/// hexadecimal digits is not a sign-in this module wrote.
fn digests_of(directory: &Path, alias: &str) -> Result<Vec<String>, AccountError> {
    if !is_name(alias) {
        return Ok(Vec::new());
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(AccountError::Unusable {
                detail: format!("{}: {e}", directory.display()),
            });
        }
    };
    let prefix = format!("{alias}.");
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let digest = name
            .to_str()
            .and_then(|name| name.strip_prefix(&prefix))
            .and_then(|rest| rest.strip_suffix(".json"));
        if let Some(digest) = digest.filter(|digest| is_digest(digest)) {
            found.push(digest.to_string());
        }
    }
    Ok(found)
}

impl Account {
    /// The stored sign-in of `alias` for `digest`, or `None` where nothing is stored.
    pub fn load(alias: &str, digest: &str) -> Result<Option<Self>, AccountError> {
        load_at(&path(alias, digest)?)
    }

    /// The instant the access token expires, as `2026-10-22T21:05:27Z`.
    pub fn expires(&self) -> String {
        crate::oauth::encoding::utc(self.expires_at)
    }
}

pub(super) fn load_at(path: &Path) -> Result<Option<Account>, AccountError> {
    oauth::load_at::<McpOauth>(path)
}

pub(super) fn save_at(path: &Path, account: &Account) -> Result<(), AccountError> {
    oauth::save_at::<McpOauth>(path, account)
}

fn encode(account: &Account) -> Secret {
    // Built inside a guard, and the text it serialises to is a secret of its own: both hold both
    // tokens, and the file the caller writes is the only copy meant to outlive this call.
    let mut value = serde_json::json!({
        "version": 1,
        "access_token": account.access_token.expose(),
        "refresh_token": account.refresh_token.expose(),
        "expires_at": account.expires_at,
        "client_id": account.client_id,
        "token_endpoint": account.token_endpoint,
    });
    if let Some(secret) = &account.client_secret {
        value["client_secret"] = secret.expose().into();
    }
    let document = Document::of(value);
    Secret::new(document.read().to_string())
}

fn decode(raw: &str) -> Result<Account, AccountError> {
    let document = oauth::versioned(raw, 1)?;
    let value = document.read();
    let (Some(access), Some(refresh), Some(client_id), Some(token_endpoint)) = (
        oauth::text(value, "access_token"),
        oauth::text(value, "refresh_token"),
        oauth::text(value, "client_id"),
        oauth::text(value, "token_endpoint"),
    ) else {
        return Err(AccountError::Malformed(Defect::MissingField));
    };
    // The endpoint is read back as the one the person was shown, so a file that was edited to
    // another kind of address is not one a refresh token is sent to.
    if !super::is_endpoint(&token_endpoint) {
        return Err(AccountError::Malformed(Defect::MissingField));
    }
    let expires_at = oauth::expiry(value)?;
    Ok(Account {
        access_token: Secret::new(access),
        refresh_token: Secret::new(refresh),
        expires_at,
        client_id,
        client_secret: oauth::text(value, "client_secret").map(Secret::new),
        token_endpoint,
    })
}
