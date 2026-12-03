//! The Google sign-in kept in one file the account owns.
//!
//! `google-account.json` sits in the state directory and is made private to the account, which
//! [`crate::oauth`] does for every sign-in that keeps its tokens in a file. It holds a version, the two
//! tokens, the instant the access token expires and the OAuth client the sign-in was made under: the
//! client id the person registered and, where the client has one, its secret. The program ships
//! neither. The file keeps them with the refresh token, as the connector vault keeps the client id
//! and secret in the credential item of a connection, so a refresh presents the client the sign-in
//! was made under, and no settings layer, `provider` block or environment variable holds one.

use super::Hosts;
use crate::Secret;
use crate::oauth::{self, AccountError, Defect, Kind, Refused, Renewed};
use crate::secret::Document;
use std::path::{Path, PathBuf};

/// The file, in the state directory.
const FILE: &str = "google-account.json";

/// The claim taken while the file is written or removed.
const CLAIM: &str = "google-account.lock";

/// The longest client id or secret that is taken: a longer one is not what Google issues.
const CLIENT_LIMIT: usize = 256;

/// Why a client id or secret was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAClient {
    /// The id is empty, too long, or holds a space or a control character.
    Id,
    /// The secret is empty, too long, or holds a space or a control character.
    Secret,
}

impl std::fmt::Display for NotAClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Id => "client id",
            Self::Secret => "client secret",
        })
    }
}

impl std::error::Error for NotAClient {}

/// Whether `text` is one printable word of a length a client value has.
fn is_client_value(text: &str) -> bool {
    !text.is_empty() && text.len() <= CLIENT_LIMIT && text.bytes().all(|b| b.is_ascii_graphic())
}

/// The OAuth client a person registered in their own Google Cloud project, as a Desktop client.
///
/// The id is not a secret. The secret is, where the client has one: Google issues one to a Desktop
/// client, and a token request under the client sends it.
#[derive(Debug, Clone)]
pub struct Client {
    id: String,
    secret: Option<Secret>,
}

impl Client {
    /// The client `id` names, with `secret` where it has one. Neither is checked against Google.
    pub fn new(id: &str, secret: Option<&str>) -> Result<Self, NotAClient> {
        if !is_client_value(id) {
            return Err(NotAClient::Id);
        }
        let secret = match secret {
            None => None,
            Some(secret) if is_client_value(secret) => Some(Secret::new(secret)),
            Some(_) => return Err(NotAClient::Secret),
        };
        Ok(Self {
            id: id.to_string(),
            secret,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn secret(&self) -> Option<&Secret> {
        self.secret.as_ref()
    }
}

/// A signed-in Google account.
///
/// No equality, which the tokens it holds do not have: see [`Secret`].
#[derive(Debug, Clone)]
pub struct Account {
    /// What a request to Google's Vertex host carries.
    pub access_token: Secret,
    /// What mints another access token.
    pub refresh_token: Secret,
    /// The instant the access token expires, in seconds since 1970-01-01.
    pub expires_at: u64,
    /// The client id the person registered, which the sign-in was made under.
    pub client_id: String,
    /// The secret of that client, where it has one.
    pub client_secret: Option<Secret>,
}

impl Account {
    /// The client the sign-in was made under.
    pub fn client(&self) -> Result<Client, NotAClient> {
        Client::new(
            &self.client_id,
            self.client_secret.as_ref().map(Secret::expose),
        )
    }
}

/// The Google sign-in as the file and the renewer of [`oauth`] state it: which file, what it holds,
/// and what presenting its refresh token looks like.
pub struct Google;

impl Kind for Google {
    type Account = Account;
    type Hosts = Hosts;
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
            client_id: current.client_id.clone(),
            client_secret: current.client_secret.clone(),
        }
    }

    fn renew(agent: &ureq::Agent, hosts: &Hosts, account: &Account) -> Result<Renewed, Refused> {
        // A stored client that is no longer one this version takes is a refresh that cannot be made
        // under it, and the request fails as a refusal that ends nothing.
        let client = account
            .client()
            .map_err(|_| Refused::Failed(oauth::Class::Incomplete))?;
        super::exchange::refresh(agent, hosts, &client, &account.refresh_token)
    }
}

/// Where the sign-in is kept.
pub fn path() -> Result<PathBuf, AccountError> {
    oauth::path::<Google>()
}

impl Account {
    /// The stored sign-in, or `None` where nothing is stored.
    ///
    /// A file that cannot be read, is empty, or holds the fields of another version is an error
    /// that names the remedy, and is not read as an absent sign-in.
    pub fn load() -> Result<Option<Self>, AccountError> {
        load_at(&path()?)
    }

    /// Forget the stored sign-in. Whether there was one is the answer; none is not a failure.
    ///
    /// This removes the copy here and ends nothing at Google.
    pub fn forget() -> Result<bool, AccountError> {
        forget_at(&path()?)
    }

    /// The instant the access token expires, as `2026-10-22T21:05:27Z`.
    pub fn expires(&self) -> String {
        crate::oauth::encoding::utc(self.expires_at)
    }
}

pub(super) fn load_at(path: &Path) -> Result<Option<Account>, AccountError> {
    oauth::load_at::<Google>(path)
}

pub(super) fn save_at(path: &Path, account: &Account) -> Result<(), AccountError> {
    oauth::save_at::<Google>(path, account)
}

pub(super) fn forget_at(path: &Path) -> Result<bool, AccountError> {
    oauth::forget_at::<Google>(path)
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
    let (Some(access), Some(refresh), Some(client_id)) = (
        oauth::text(value, "access_token"),
        oauth::text(value, "refresh_token"),
        oauth::text(value, "client_id"),
    ) else {
        return Err(AccountError::Malformed(Defect::MissingField));
    };
    // Absent is a client with no secret. One that is present must be a usable one.
    let client_secret = match value.get("client_secret") {
        None | Some(serde_json::Value::Null) => None,
        Some(_) => Some(Secret::new(
            oauth::text(value, "client_secret")
                .ok_or(AccountError::Malformed(Defect::MissingField))?,
        )),
    };
    let expires_at = oauth::expiry(value)?;
    Ok(Account {
        access_token: Secret::new(access),
        refresh_token: Secret::new(refresh),
        expires_at,
        client_id,
        client_secret,
    })
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]
    #![expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory that is not there to be removed is not a fault, and a send to a thread that has ended is read as a missing reply where the test waits for it"
    )]
    use super::*;
    use crate::oauth::ABANDONED_AFTER;
    use crate::store::{Claim, write_through};

    fn account() -> Account {
        Account {
            access_token: Secret::new("an-access-token"),
            refresh_token: Secret::new("a-refresh-token"),
            expires_at: 1_792_703_127,
            client_id: "test-client.apps.googleusercontent.com".to_string(),
            client_secret: Some(Secret::new("a-test-client-secret")),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let directory = crate::testutil::scratch_dir(&format!("bravebot-google-account-{name}"));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("a scratch directory");
        directory.join(FILE)
    }

    /// What was stored is what is read back, field for field, the client included. A field written
    /// under another name, or a client that was not stored, would load as another sign-in or would
    /// have a refresh present no client.
    #[test]
    fn a_stored_sign_in_is_read_back_field_for_field() {
        let path = scratch("round-trip");

        save_at(&path, &account()).expect("a write");
        let loaded = load_at(&path).expect("a read").expect("a sign-in");

        assert_eq!(loaded.access_token.expose(), "an-access-token");
        assert_eq!(loaded.refresh_token.expose(), "a-refresh-token");
        assert_eq!(loaded.expires_at, 1_792_703_127);
        assert_eq!(loaded.client_id, "test-client.apps.googleusercontent.com");
        assert_eq!(
            loaded.client_secret.expect("a secret").expose(),
            "a-test-client-secret"
        );
    }

    /// The file holds the fields named and no others: a client with no secret has no
    /// `client_secret` field, and the whole reply is not kept. A file that wrote an empty secret would
    /// have a refresh send a secret the client does not have.
    #[test]
    fn the_file_holds_the_named_fields_and_a_client_with_no_secret_has_no_secret_field() {
        let path = scratch("fields");
        let names_of = |account: &Account| {
            save_at(&path, account).expect("a write");
            let written: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&path).expect("the file"))
                    .expect("JSON");
            let mut names: Vec<String> = written
                .as_object()
                .expect("an object")
                .keys()
                .cloned()
                .collect();
            names.sort_unstable();
            names
        };

        assert_eq!(
            names_of(&account()),
            [
                "access_token",
                "client_id",
                "client_secret",
                "expires_at",
                "refresh_token",
                "version"
            ]
        );
        let without = Account {
            client_secret: None,
            ..account()
        };
        assert_eq!(
            names_of(&without),
            [
                "access_token",
                "client_id",
                "expires_at",
                "refresh_token",
                "version"
            ]
        );
        assert!(
            load_at(&path)
                .expect("a read")
                .expect("a sign-in")
                .client_secret
                .is_none()
        );
    }

    /// Nothing stored is nothing, and is not an error.
    #[test]
    fn no_file_is_no_sign_in() {
        let path = scratch("absent");
        assert!(load_at(&path).expect("a read").is_none());
    }

    /// A file that cannot be used is an error that says what is wrong with it, and is never read as
    /// an absent sign-in. A file with no client id is one: a refresh could present no client.
    #[test]
    fn a_file_that_cannot_be_used_is_an_error_naming_its_defect_and_not_an_absent_sign_in() {
        let path = scratch("unusable");
        for (contents, defect) in [
            ("", Defect::Empty),
            ("not json {", Defect::NotJson),
            ("{\"version\": 2}", Defect::OtherVersion),
            (
                "{\"version\":1,\"access_token\":\"a\",\"refresh_token\":\"r\",\"expires_at\":1}",
                Defect::MissingField,
            ),
            (
                "{\"version\":1,\"access_token\":\"a\",\"refresh_token\":\"r\",\"client_id\":\"\",\"expires_at\":1}",
                Defect::MissingField,
            ),
            (
                "{\"version\":1,\"access_token\":\"a\",\"refresh_token\":\"r\",\"client_id\":\"c\",\"client_secret\":\"\",\"expires_at\":1}",
                Defect::MissingField,
            ),
            (
                "{\"version\":1,\"access_token\":\"a\",\"refresh_token\":\"r\",\"client_id\":\"c\",\"expires_at\":\"1\"}",
                Defect::NoExpiry,
            ),
        ] {
            std::fs::write(&path, contents).expect("a file");

            let failure = load_at(&path).expect_err(contents);

            assert!(
                matches!(failure, AccountError::Malformed(found) if found == defect),
                "{contents:?}: {failure:?}"
            );
        }
    }

    /// A refusal does not quote the file, and the debug form of the account and of the client holds
    /// neither token nor the client secret.
    #[test]
    fn nothing_secret_is_printed_by_a_refusal_or_the_debug_form() {
        let path = scratch("quote");
        std::fs::write(&path, "{\"access_token\": \"a-secret-access-token\" oops").expect("a file");
        let failure = load_at(&path).expect_err("a refusal");
        assert!(!failure.to_string().contains("a-secret-access-token"));
        assert!(!format!("{failure:?}").contains("a-secret-access-token"));

        let printed = format!(
            "{:?} {:?}",
            account(),
            account().client().expect("a client")
        );
        for secret in ["an-access-token", "a-refresh-token", "a-test-client-secret"] {
            assert!(!printed.contains(secret), "{printed}");
        }
    }

    /// A client id and secret are one printable word of a bounded length. An empty value, one with a
    /// space or a control character, and one past the limit are refused, and a secret that is refused
    /// is not an id that is.
    #[test]
    fn a_client_value_is_one_printable_word_of_bounded_length() {
        let id = "test-client.apps.googleusercontent.com";
        assert!(Client::new(id, None).is_ok());
        assert!(Client::new(id, Some("a-test-secret")).is_ok());
        let long = "a".repeat(CLIENT_LIMIT + 1);
        for bad in ["", "a b", "a\nb", "a\u{1b}[2J", "caf\u{e9}", long.as_str()] {
            assert_eq!(
                Client::new(bad, None).expect_err(bad),
                NotAClient::Id,
                "{bad:?}"
            );
            assert_eq!(
                Client::new(id, Some(bad)).expect_err(bad),
                NotAClient::Secret,
                "{bad:?}"
            );
        }
        assert!(Client::new(&"a".repeat(CLIENT_LIMIT), None).is_ok());
    }

    /// The file is created readable by its owner alone, as it is created, and so is what replaces
    /// it. A file made at the process's umask holds both tokens and the client secret for any account
    /// on the machine.
    #[cfg(unix)]
    #[test]
    fn the_file_is_readable_by_its_owner_alone_and_so_is_its_replacement() {
        use std::os::unix::fs::PermissionsExt;

        let path = scratch("mode");
        for _ in 0..2 {
            save_at(&path, &account()).expect("a write");
            let mode = std::fs::metadata(&path)
                .expect("the file")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{mode:o}");
        }
    }

    /// A write that fails partway leaves the last good file in place and no temporary beside it.
    #[test]
    fn a_write_that_stops_part_way_leaves_the_last_good_file_and_no_temporary() {
        use std::io::Write;

        let path = scratch("partway");
        save_at(&path, &account()).expect("a write");
        let before = std::fs::read(&path).expect("the file");

        let failed = write_through(&path, |file| {
            file.write_all(b"{\"version\": 1, \"access_to")?;
            Err(std::io::Error::other("no space left on device"))
        });

        assert!(failed.is_err());
        assert_eq!(std::fs::read(&path).expect("the file"), before);
        let mut left: Vec<String> = std::fs::read_dir(path.parent().expect("a directory"))
            .expect("a listing")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        left.sort();
        assert_eq!(left, [FILE]);
    }

    /// A second sign-in replaces the first, and forgetting removes the file and says whether there
    /// was one. Forgetting where nothing is stored is not an error.
    #[test]
    fn a_second_sign_in_replaces_the_first_and_forgetting_removes_it() {
        let path = scratch("forget");
        save_at(&path, &account()).expect("a write");
        let mut again = account();
        again.access_token = Secret::new("a-newer-access-token");
        save_at(&path, &again).expect("a replacement");

        let loaded = load_at(&path).expect("a read").expect("a sign-in");
        assert_eq!(loaded.access_token.expose(), "a-newer-access-token");

        assert!(forget_at(&path).expect("forgotten"));
        assert!(load_at(&path).expect("a read").is_none());
        assert!(!forget_at(&path).expect("nothing to forget"));
        let left: Vec<_> = std::fs::read_dir(path.parent().expect("a directory"))
            .expect("a listing")
            .collect();
        assert!(left.is_empty(), "left behind: {left:?}");
    }

    /// The sign-in has a file and a claim of its own, named for it and not for another sign-in. A
    /// write that waited on another sign-in's claim would be held up by it, and one that took another's
    /// file name would write the tokens over a sign-in that is not this one.
    #[test]
    fn the_file_and_the_claim_are_this_sign_ins_own() {
        assert_eq!(<Google as Kind>::FILE, "google-account.json");
        assert_eq!(<Google as Kind>::CLAIM, "google-account.lock");
        let path = scratch("claim");
        for other in ["chatgpt-account.lock", "xai-account.lock"] {
            std::fs::File::create(path.with_file_name(other)).expect("another sign-in's claim");
        }

        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn({
            let path = path.clone();
            move || {
                let _ = done.send(save_at(&path, &account()));
            }
        });
        finished
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("another sign-in's claim held up a write of this one")
            .expect("a write");

        let claim = Claim::take_as(&path, CLAIM, ABANDONED_AFTER).expect("a claim");
        let released = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(claim);
        });
        let started = std::time::Instant::now();
        save_at(&path, &account()).expect("a write once the claim is released");
        released.join().expect("the releaser");
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(300),
            "the write did not wait for the claim on its own file"
        );
    }
}
