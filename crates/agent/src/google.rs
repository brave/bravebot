//! The Google sign-in as the source of a Vertex AI request's bearer token, and the words for what
//! goes wrong with it.
//!
//! A turn that needs a Google access token ([`bravebot_config::provider::Provider::needs_google_cloud_token`])
//! takes it from the account `bravebot auth login google` stored where one is stored, and from the
//! Google Cloud CLI otherwise ([`route_token`]). Which of the two is chosen from whether the account
//! file is there and can be read, never from a byte of a token. The host test is the Provider's and
//! is not repeated here: an entry whose `baseURL` names another host, or that carries its own
//! credential, does not ask for a token at all.
//!
//! Each sentence is chosen from a closed value ([`GoogleFailure`]) made from the step of the renewal
//! that failed and the class of a status. None holds text taken from a reply, a request or a file.

use crate::backend::BackendError;
use crate::gcloud::GcloudError;
use bravebot_aichat::RenewalFailure;
use bravebot_config::Secret;
use bravebot_i18n::t;
use bravebot_net::Transport;
use bravebot_skus::google::{Access, Account, AccountError, Class, Hosts, Renewer, TokenError};
use std::sync::{Mutex, PoisonError};

/// Why the stored Google sign-in gave no access token.
///
/// A closed set chosen from the step and the class of a status: nothing Google wrote is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoogleFailure {
    /// Nothing is stored. Only a renewer that found the file gone says so.
    NotSignedIn,
    /// A refresh was refused as the refresh token no longer being valid, and the file was removed.
    Ended,
    /// The file could not be read or written, or holds a client this version does not take.
    Unusable,
    /// The refresh failed in a way that leaves the file as it is.
    Renewal(RenewalFailure),
}

/// The failure a turn is told of, from the step of the renewal that failed.
pub(crate) fn failure_of(failure: &TokenError) -> GoogleFailure {
    match failure {
        TokenError::NotSignedIn => GoogleFailure::NotSignedIn,
        TokenError::Ended => GoogleFailure::Ended,
        TokenError::Store(_) => GoogleFailure::Unusable,
        TokenError::Refresh(class) => GoogleFailure::Renewal(match *class {
            Class::Refused => RenewalFailure::Refused,
            Class::RateLimited => RenewalFailure::RateLimited,
            Class::Unavailable => RenewalFailure::Unavailable,
            Class::Incomplete => RenewalFailure::Incomplete,
            Class::Transport => RenewalFailure::Transport,
        }),
    }
}

fn said_of_renewal(failure: RenewalFailure) -> &'static str {
    match failure {
        RenewalFailure::Refused => t!(google_class_refused),
        RenewalFailure::RateLimited => t!(google_class_rate_limited),
        RenewalFailure::Unavailable => t!(google_class_unavailable),
        RenewalFailure::Incomplete => t!(google_class_incomplete),
        RenewalFailure::Transport => t!(google_class_transport),
    }
}

/// The sentence for a failure of the stored sign-in, from the message catalog.
///
/// Where signing in again is the remedy it names `bravebot auth login google`: not signed in and a
/// sign-in that has ended. A renewal that failed in another way names none, since the file is left
/// as it is and the next request asks again. A file that could not be read says where to find out
/// why.
pub fn said_of_failure(failure: GoogleFailure) -> String {
    match failure {
        GoogleFailure::NotSignedIn => t!(google_not_signed_in).into(),
        GoogleFailure::Ended => t!(google_ended).into(),
        GoogleFailure::Unusable => t!(google_unusable).into(),
        GoogleFailure::Renewal(class) => {
            t!(google_renewal_failed, reason = said_of_renewal(class))
        }
    }
}

/// The renewer, made at the first request that needs a token. One for the process, for the reason
/// the xAI account has one: a renewal the file could not take is held by it.
static RENEWER: Mutex<Option<Renewer>> = Mutex::new(None);

/// A token from the process's renewer, made first where this is the first request.
fn obtained(
    ask: impl FnOnce(&mut Renewer) -> Result<Access, TokenError>,
) -> Result<Secret, GoogleFailure> {
    let mut held = RENEWER.lock().unwrap_or_else(PoisonError::into_inner);
    if held.is_none() {
        let renewer = Renewer::new(
            Hosts::compiled_in(),
            Transport::shared().agent_config_builder(),
        )
        .map_err(|_| GoogleFailure::Unusable)?;
        *held = Some(renewer);
    }
    let renewer = held.as_mut().ok_or(GoogleFailure::Unusable)?;
    ask(renewer)
        .map(|access| Secret::new(access.token.expose()))
        .map_err(|failure| failure_of(&failure))
}

/// What the account file is on this machine, as far as choosing a route needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// A sign-in is stored and was read.
    Stored,
    /// Nothing is stored, or the state directory is nowhere.
    NotStored,
    /// A file is there and could not be read.
    Unreadable,
}

/// Whether the file is there, from the result of loading it. The token inside is not looked at.
pub(crate) fn held_of(loaded: &Result<Option<Account>, AccountError>) -> Held {
    match loaded {
        Ok(Some(_)) => Held::Stored,
        Ok(None) | Err(AccountError::Nowhere { .. }) => Held::NotStored,
        Err(_) => Held::Unreadable,
    }
}

/// Whether a Google sign-in of the program's own is stored, which is when the Google Cloud CLI is
/// not what signs a turn in.
pub(crate) fn holds_account() -> bool {
    held_of(&Account::load()) != Held::NotStored
}

/// The bearer token of a Vertex AI request: the stored Google sign-in where there is one, and the
/// Google Cloud CLI's token where there is not.
///
/// `held` says what the file is, `from_account` asks the renewer and `from_gcloud` asks the CLI;
/// exactly one is called, so a person with a stored sign-in never starts the CLI and one without
/// never touches the renewer. A file that is there and cannot be read is the sign-in's failure and
/// does not fall back to the CLI, which would hide a damaged file behind another account.
pub(crate) fn route_token(
    held: Held,
    from_account: impl FnOnce() -> Result<Secret, GoogleFailure>,
    from_gcloud: impl FnOnce() -> Result<Secret, GcloudError>,
) -> Result<Secret, BackendError> {
    match held {
        Held::Stored => from_account().map_err(BackendError::GoogleAccount),
        Held::Unreadable => Err(BackendError::GoogleAccount(GoogleFailure::Unusable)),
        Held::NotStored => from_gcloud().map_err(BackendError::GoogleCloud),
    }
}

/// The token a turn sends to the Vertex AI host, from the stored sign-in or the CLI.
pub fn bearer_token() -> Result<Secret, BackendError> {
    route_token(
        held_of(&Account::load()),
        || obtained(Renewer::access_token),
        crate::gcloud::token,
    )
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(clippy::panic, reason = "a test fails by panicking")]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn cli_token() -> Result<Secret, GcloudError> {
        Ok(Secret::new("from-the-cli"))
    }

    fn account_token() -> Result<Secret, GoogleFailure> {
        Ok(Secret::new("from-the-account"))
    }

    /// A stored sign-in is the source and the CLI is not started. The regression it rejects is a route
    /// that always asks the CLI, or asks it first, so a person who signed in with the program is
    /// still sent to `gcloud`.
    #[test]
    fn a_stored_sign_in_is_used_and_the_cli_is_not_asked() {
        let token = route_token(Held::Stored, account_token, || {
            panic!("the CLI was asked although a sign-in is stored")
        })
        .expect("a token");
        assert_eq!(token.expose(), "from-the-account");
    }

    /// With nothing stored the CLI's token is used as before and the renewer is not made. The
    /// regression it rejects is a route that asks the account where there is none, which would make
    /// every `gcloud` user fail with a sentence about a sign-in they never made.
    #[test]
    fn with_no_stored_sign_in_the_cli_is_asked_as_before() {
        let token = route_token(
            Held::NotStored,
            || panic!("the account was asked although none is stored"),
            cli_token,
        )
        .expect("a token");
        assert_eq!(token.expose(), "from-the-cli");

        let refused = route_token(
            Held::NotStored,
            || panic!("the account was asked"),
            || Err(GcloudError::NotInstalled),
        )
        .expect_err("refused");
        assert!(matches!(
            refused,
            BackendError::GoogleCloud(GcloudError::NotInstalled)
        ));
    }

    /// A file that is there and cannot be read is a failure of the sign-in, and neither source is
    /// asked. The regression it rejects is a fall back to the CLI that hides a damaged file.
    #[test]
    fn an_unreadable_file_is_the_sign_ins_failure_and_no_source_is_asked() {
        let refused = route_token(
            Held::Unreadable,
            || panic!("the account was asked"),
            || panic!("the CLI was asked"),
        )
        .expect_err("refused");
        assert!(matches!(
            refused,
            BackendError::GoogleAccount(GoogleFailure::Unusable)
        ));
    }

    /// The route is chosen from whether the file loaded, and the contents of the token never decide
    /// it: an account whose token is empty or odd is still the account.
    #[test]
    fn the_file_decides_the_route_and_not_the_token() {
        let account = |token: &str| Account {
            access_token: bravebot_skus::Secret::new(token),
            refresh_token: bravebot_skus::Secret::new(""),
            expires_at: 0,
            client_id: "test-client.apps.googleusercontent.com".to_string(),
            client_secret: None,
        };
        for token in ["", "Bearer x", "ya29.a0", "\u{0}"] {
            assert_eq!(
                held_of(&Ok(Some(account(token)))),
                Held::Stored,
                "{token:?}"
            );
        }
        assert_eq!(held_of(&Ok(None)), Held::NotStored);
        assert_eq!(
            held_of(&Err(AccountError::Malformed(
                bravebot_skus::google::Defect::MissingField
            ))),
            Held::Unreadable
        );
    }

    /// Each failure of the renewal is told as the closed value for its step and class, and each
    /// sentence that tells a person to sign in again names the command.
    #[test]
    fn each_failure_is_one_closed_value_and_the_remedy_names_the_command() {
        assert_eq!(
            failure_of(&TokenError::NotSignedIn),
            GoogleFailure::NotSignedIn
        );
        assert_eq!(failure_of(&TokenError::Ended), GoogleFailure::Ended);
        for (class, wanted) in [
            (Class::Refused, RenewalFailure::Refused),
            (Class::RateLimited, RenewalFailure::RateLimited),
            (Class::Unavailable, RenewalFailure::Unavailable),
            (Class::Incomplete, RenewalFailure::Incomplete),
            (Class::Transport, RenewalFailure::Transport),
        ] {
            assert_eq!(
                failure_of(&TokenError::Refresh(class)),
                GoogleFailure::Renewal(wanted)
            );
        }
        let named = Cell::new(0);
        for failure in [GoogleFailure::NotSignedIn, GoogleFailure::Ended] {
            assert!(
                said_of_failure(failure).contains("bravebot auth login google"),
                "{failure:?}"
            );
            named.set(named.get() + 1);
        }
        assert_eq!(named.get(), 2);
        assert!(
            !said_of_failure(GoogleFailure::Renewal(RenewalFailure::Transport))
                .contains("auth login"),
            "a renewal that left the file alone should not send the person to sign in again"
        );
    }
}
