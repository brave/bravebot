//! `bravebot mcp auth <alias>`: signing in to a remote MCP server that asks for OAuth
//! ([SERVERS-30](../../../docs/specs/mcp-servers.md#SERVERS-30)).
//!
//! A person types this at a terminal, so no planner exists and nothing here is reachable from a
//! turn. That is what makes it the one place the endpoints a server published are acted on: the
//! command shows both hosts, as [SERVERS-11](../../../docs/specs/mcp-servers.md#SERVERS-11) shows a
//! destination a reply pointed to, and goes on only on a `y`. The authorization server the metadata
//! names is asked for its endpoints only after the person said yes to that host, and the browser is
//! opened and a code is exchanged only after they said yes to the two endpoints it named. A host the
//! person was not shown is never sent a code, a verifier or a token.
//!
//! Where nobody can be asked (a pipe on either end), nothing is asked of any host past the declared
//! server's own metadata and nothing is stored.

use crate::exit::Ending;
use crate::mcp::{Stopped, drawn_host};
use bravebot_agent::servers::{Home, Person, say};
use bravebot_config::Secret;
use bravebot_config::mcp::{Declaration, Declarations};
use bravebot_i18n::t;
use bravebot_skus::mcp_oauth::{self as sign_in, Client, Endpoints, Target};
use std::io::{BufRead, Write};

/// The steps of a sign-in that reach the network or the terminal, so a test can stand in for them.
pub(crate) trait Steps {
    /// The authorization servers the server at `url` names.
    fn authorization_servers(
        &self,
        url: &str,
    ) -> Result<Vec<String>, bravebot_agent::mcp_oauth::Failed>;
    /// The endpoints the authorization server `issuer` names.
    fn endpoints(
        &self,
        issuer: &str,
    ) -> Result<bravebot_agent::mcp_oauth::Endpoints, bravebot_agent::mcp_oauth::Failed>;
    /// The client secret, typed with nothing drawn, or `None` where there is none.
    fn secret(&self, question: &str) -> std::io::Result<Option<Secret>>;
    /// The sign-in itself: a browser, a listener and the exchange.
    fn sign_in(
        &self,
        endpoints: &Endpoints,
        client: &Client,
        target: &Target<'_>,
        out: &mut dyn Write,
    ) -> Result<sign_in::SignedIn, sign_in::SignInError>;
}

/// The steps as a terminal runs them.
pub(crate) struct Terminal;

impl Steps for Terminal {
    fn authorization_servers(
        &self,
        url: &str,
    ) -> Result<Vec<String>, bravebot_agent::mcp_oauth::Failed> {
        bravebot_agent::mcp_oauth::authorization_servers(url)
    }

    fn endpoints(
        &self,
        issuer: &str,
    ) -> Result<bravebot_agent::mcp_oauth::Endpoints, bravebot_agent::mcp_oauth::Failed> {
        bravebot_agent::mcp_oauth::endpoints(issuer)
    }

    fn secret(&self, question: &str) -> std::io::Result<Option<Secret>> {
        bravebot_tui::hidden::read(question)
    }

    fn sign_in(
        &self,
        endpoints: &Endpoints,
        client: &Client,
        target: &Target<'_>,
        _out: &mut dyn Write,
    ) -> Result<sign_in::SignedIn, sign_in::SignInError> {
        sign_in::sign_in(
            endpoints,
            client,
            target,
            bravebot_net::Transport::shared().agent_config_builder(),
            &sign_in::Limits::default(),
            &sign_in::Pages {
                done: t!(chatgpt_page_done),
                not_found: t!(chatgpt_page_not_found),
            },
            &std::sync::atomic::AtomicBool::new(false),
            announce,
        )
    }
}

/// Show the address and the port, then ask for the browser. The address is written first, whether
/// or not a browser can be opened, and the sign-in waits for the browser either way.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a line that cannot be written to standard error leaves nothing to report it to, and the sign-in waits either way"
)]
fn announce(announcement: &sign_in::Announcement<'_>) {
    let mut shown = std::io::stderr();
    let _ = writeln!(shown, "{}", t!(mcp_auth_open_this));
    let _ = writeln!(shown, "{}", announcement.url);
    let _ = writeln!(shown, "{}", t!(chatgpt_waiting, port = announcement.port));
    let _ = shown.flush();
    bravebot_tui::opener::open_address(announcement.url);
}

/// Whether the person answered the line they were asked with a yes. Only a `y` is one: any other
/// line, and the end of the input, is a no.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a question that cannot be written is answered by the end of the input, which is a no"
)]
fn yes<R: BufRead, W: Write>(person: &mut Person<R, W>) -> bool {
    let _ = write!(person.screen, "  {} ", t!(line_answer));
    let _ = person.screen.flush();
    let mut typed = String::new();
    match person.answers.read_line(&mut typed) {
        Ok(0) | Err(_) => false,
        Ok(_) => typed.trim().to_lowercase() == t!(line_answer_yes),
    }
}

/// A line typed, trimmed, or `None` at the end of the input.
#[expect(
    clippy::let_underscore_must_use,
    reason = "a question that cannot be written is answered by the end of the input, which is none"
)]
fn typed<R: BufRead, W: Write>(person: &mut Person<R, W>, question: &str) -> Option<String> {
    let _ = write!(person.screen, "  {question} ");
    let _ = person.screen.flush();
    let mut line = String::new();
    match person.answers.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

/// Sign in to the server declared as `alias`.
#[expect(
    clippy::too_many_lines,
    reason = "the steps are put to the person in order, and each one that is declined ends the command where it stands"
)]
pub(crate) fn auth<R: BufRead, W: Write>(
    alias: &str,
    home: &Home,
    steps: &dyn Steps,
    person: &mut Person<R, W>,
) -> Result<(), Stopped> {
    let directory = crate::mcp::writable(home, "auth")?;
    let declarations: Declarations = crate::mcp::read(directory)?;
    let entry = declarations
        .get(alias)
        .ok_or_else(|| crate::mcp::not_declared(alias))?;
    let declaration = entry
        .declaration
        .map_err(|found| crate::mcp::unusable(alias, &found))?;
    let Declaration::Http { url, .. } = &declaration else {
        return Err((
            Ending::Argument,
            t!(mcp_auth_not_remote, alias = crate::mcp::shown(alias)),
        ));
    };
    if declaration.oauth_scopes().is_empty() {
        return Err((
            Ending::Argument,
            t!(mcp_auth_not_oauth, alias = crate::mcp::shown(alias)),
        ));
    }
    // Both ends, as `add` asks for them: a question written into a redirected stdout is one nobody
    // read, and a pipe on stdin would be answering for them.
    if !person.present {
        return Err((
            Ending::Refused,
            t!(mcp_auth_nobody_to_ask, alias = crate::mcp::shown(alias)),
        ));
    }
    let digest = declaration.digest().to_string();
    let scopes = declaration.oauth_scopes().to_vec();
    let shown_alias = crate::mcp::shown(alias);

    // What the declared server says about where to sign in is the first thing read from outside, and
    // it is asked of the declared server's own host.
    say(
        person,
        t!(
            mcp_auth_asking_server,
            alias = &shown_alias,
            url = drawn_host(url)
        ),
    );
    let issuers = steps
        .authorization_servers(url)
        .map_err(|failed| (Ending::Failed, said_of(failed, &shown_alias)))?;

    // The authorization server is the host the person is asked about. The server wrote the list, so
    // the person picks from it and is told so, and one that was not offered cannot be chosen.
    let issuer = match issuers.as_slice() {
        [only] => {
            say(
                person,
                t!(
                    mcp_auth_server_names,
                    alias = &shown_alias,
                    issuer = drawn_host(only)
                ),
            );
            if !yes(person) {
                return Err((Ending::Refused, t!(mcp_auth_declined, alias = &shown_alias)));
            }
            only.clone()
        }
        several => {
            say(
                person,
                t!(mcp_auth_server_names_several, alias = &shown_alias),
            );
            for (at, issuer) in several.iter().enumerate() {
                say(person, format!("    {}. {}", at + 1, drawn_host(issuer)));
            }
            let Some(chosen) = typed(person, t!(mcp_auth_which)) else {
                return Err((Ending::Refused, t!(mcp_auth_declined, alias = &shown_alias)));
            };
            match chosen
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| several.get(n))
            {
                Some(issuer) => issuer.clone(),
                None => return Err((Ending::Refused, t!(mcp_auth_declined, alias = &shown_alias))),
            }
        }
    };

    // The endpoints are asked of the authorization server the person agreed to, and shown before
    // anything is sent to either.
    let found = steps
        .endpoints(&issuer)
        .map_err(|failed| (Ending::Failed, said_of(failed, &shown_alias)))?;
    say(
        person,
        t!(
            mcp_auth_endpoints,
            authorize = drawn_host(&found.authorize),
            token = drawn_host(&found.token)
        ),
    );
    say(person, t!(mcp_auth_scopes, scopes = scopes.join(" ")));
    if !yes(person) {
        return Err((Ending::Refused, t!(mcp_auth_declined, alias = &shown_alias)));
    }

    // The client is the person's own, as for the Google sign-in: a client id they registered with the
    // authorization server and its secret where it has one, typed here and kept with the sign-in.
    let Some(id) = typed(person, t!(mcp_auth_client_question)).filter(|id| !id.is_empty()) else {
        return Err((Ending::Failed, t!(mcp_auth_no_client).to_string()));
    };
    let secret = steps
        .secret(t!(mcp_auth_secret_question))
        .map_err(|error| {
            (
                Ending::Failed,
                t!(auth_google_secret_not_read, error = error.to_string()),
            )
        })?;
    let client =
        Client::new(&id, secret.as_ref().map(Secret::expose)).map_err(|refused| match refused {
            sign_in::NotAClient::Id => (
                Ending::Argument,
                t!(auth_google_client_id_refused).to_string(),
            ),
            sign_in::NotAClient::Secret => (
                Ending::Argument,
                t!(auth_google_client_secret_refused).to_string(),
            ),
        })?;

    let endpoints = Endpoints {
        authorize: found.authorize,
        token: found.token,
    };
    let target = Target {
        alias,
        digest: &digest,
        scopes: &scopes,
    };
    let signed = steps
        .sign_in(&endpoints, &client, &target, &mut person.screen)
        .map_err(|stopped| (Ending::Failed, said_of_sign_in(&stopped, &shown_alias)))?;
    say(
        person,
        t!(
            mcp_auth_signed_in,
            alias = &shown_alias,
            expires = signed.expires,
            path = crate::progress::printable_path(&signed.stored_in)
        ),
    );
    Ok(())
}

/// The sentence for why the metadata could not be had, chosen from a closed value.
fn said_of(failed: bravebot_agent::mcp_oauth::Failed, alias: &str) -> String {
    use bravebot_agent::mcp_oauth::Failed;
    match failed {
        Failed::Denied => t!(mcp_auth_failed_denied, alias = alias),
        Failed::Status => t!(mcp_auth_failed_status, alias = alias),
        Failed::Transport => t!(mcp_auth_failed_transport, alias = alias),
        Failed::Unusable => t!(mcp_auth_failed_unusable, alias = alias),
    }
}

/// The sentence for why the sign-in stopped, chosen from the step and the class of a status. None
/// quotes a reply, a request or a callback, and each that leaves nothing stored names this command
/// and not `bravebot auth login`, which signs in to a model service.
fn said_of_sign_in(stopped: &sign_in::SignInError, alias: &str) -> String {
    use sign_in::SignInError;
    let class = |class: &sign_in::Class| match class {
        sign_in::Class::Refused => t!(chatgpt_class_refused),
        sign_in::Class::RateLimited => t!(chatgpt_class_rate_limited),
        sign_in::Class::Unavailable => t!(chatgpt_class_unavailable),
        sign_in::Class::Incomplete => t!(chatgpt_class_incomplete),
        sign_in::Class::Transport => t!(chatgpt_class_transport),
    };
    match stopped {
        SignInError::Endpoint => t!(mcp_auth_failed_endpoint).into(),
        SignInError::Listener => t!(chatgpt_failed_listener).into(),
        SignInError::TimedOut => t!(chatgpt_failed_timed_out).into(),
        SignInError::NoCode => t!(mcp_auth_failed_no_code, alias = alias),
        SignInError::Exchange(failed) => {
            t!(auth_google_own_failed_exchange, reason = class(failed))
        }
        SignInError::NoRefreshToken => t!(mcp_auth_failed_no_refresh_token, alias = alias),
        SignInError::Clock => t!(mcp_auth_failed_clock, alias = alias),
        SignInError::Store(failure) => t!(
            mcp_auth_failed_store,
            detail = match failure {
                sign_in::AccountError::Nowhere { detail }
                | sign_in::AccountError::Unusable { detail }
                | sign_in::AccountError::Unwritable { detail } => {
                    crate::progress::printable(detail)
                }
                sign_in::AccountError::Malformed(_) => String::new(),
            }
        ),
        SignInError::Cancelled => t!(chatgpt_failed_cancelled).into(),
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::expect_used, reason = "a test fails by panicking")]
    #![expect(
        clippy::let_underscore_must_use,
        reason = "a scratch directory that is not there to be removed is not a fault"
    )]

    use super::*;
    use bravebot_agent::mcp_oauth::{Endpoints as Found, Failed};
    use bravebot_config::mcp::Declarations;
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    const SERVER: &str = "https://mail.example/mcp/v1";
    const ISSUER: &str = "https://accounts.example/";
    const SCOPE: &str = "https://mail.example/auth/mail.readonly";

    fn scratch(name: &str) -> PathBuf {
        let path = crate::test_support::scratch_root::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create scratch");
        path
    }

    /// What the stand-in was asked, in order.
    #[derive(Default)]
    struct Log(RefCell<Vec<String>>);

    impl Log {
        fn said(&self) -> Vec<String> {
            self.0.borrow().clone()
        }
    }

    /// The steps with the network and the browser replaced: each call is recorded, and each answer is
    /// what a test says the server wrote.
    struct Standing<'a> {
        log: &'a Log,
        issuers: Result<Vec<String>, Failed>,
        found: Found,
        /// What the person types at the client secret question, or nothing.
        secret: Option<Secret>,
    }

    impl Steps for Standing<'_> {
        fn authorization_servers(&self, url: &str) -> Result<Vec<String>, Failed> {
            self.log.0.borrow_mut().push(format!("servers {url}"));
            self.issuers.clone()
        }

        fn endpoints(&self, issuer: &str) -> Result<Found, Failed> {
            self.log.0.borrow_mut().push(format!("endpoints {issuer}"));
            Ok(self.found.clone())
        }

        fn secret(&self, _: &str) -> std::io::Result<Option<Secret>> {
            self.log.0.borrow_mut().push("secret".to_string());
            Ok(self.secret.clone())
        }

        fn sign_in(
            &self,
            endpoints: &Endpoints,
            client: &Client,
            target: &Target<'_>,
            _: &mut dyn Write,
        ) -> Result<sign_in::SignedIn, sign_in::SignInError> {
            self.log.0.borrow_mut().push(format!(
                "sign-in authorize={} token={} client={} scopes={}",
                endpoints.authorize,
                endpoints.token,
                client.id(),
                target.scopes.join(" ")
            ));
            Ok(sign_in::SignedIn {
                expires: "2030-01-01T00:00:00Z".to_string(),
                stored_in: PathBuf::from("/state/mcp-oauth/x.json"),
            })
        }
    }

    fn standing<'a>(log: &'a Log, issuers: &[&str], authorize: &str, token: &str) -> Standing<'a> {
        Standing {
            log,
            issuers: Ok(issuers.iter().map(|issuer| issuer.to_string()).collect()),
            found: Found {
                issuer: ISSUER.to_string(),
                authorize: authorize.to_string(),
                token: token.to_string(),
            },
            secret: Some(Secret::new("a-client-secret")),
        }
    }

    /// Declare a server in the state directory as `add --http ... --oauth-scope` writes it, and run
    /// `bravebot mcp auth mail` as a person who types `typed`.
    fn authing(
        directory: &Path,
        steps: &dyn Steps,
        declaration: Option<Declaration>,
        typed: &str,
        present: bool,
    ) -> (Result<(), Stopped>, String) {
        let home = Home {
            directory: Some(directory.to_path_buf()),
            writable: true,
        };
        if let Some(declaration) = declaration {
            let mut declarations = Declarations::default();
            declarations.insert("mail", &declaration);
            std::fs::create_dir_all(directory).expect("the state directory");
            crate::mcp::replace(
                &bravebot_config::mcp::declarations_file(directory),
                &declarations.to_text(),
            )
            .expect("the declaration is written");
        }
        let mut person = Person {
            answers: typed.as_bytes(),
            screen: Vec::new(),
            present,
        };
        let outcome = auth("mail", &home, steps, &mut person);
        (outcome, String::from_utf8(person.screen).expect("text"))
    }

    fn signed_in_declaration() -> Declaration {
        Declaration::http(SERVER.to_string())
            .and_then(|declaration| declaration.signing_in(vec![SCOPE.to_string()]))
            .expect("a declaration")
    }

    /// The two answers a person gives to go all the way: yes to the authorization server, yes to the
    /// endpoints, then a client id.
    const ALL_THE_WAY: &str = "y\ny\nmy-client-id\n";

    /// SERVERS-30: a sign-in goes through the steps in order and each is put to the person before the
    /// next: the declared server is asked where it signs in, its authorization server is shown and
    /// agreed to, only then is that server asked for its endpoints, both are shown and agreed to, and
    /// only then is the browser flow started, under the endpoints that were shown, the client the
    /// person typed and the scopes the declaration names.
    ///
    /// The regressions it rejects: asking the authorization server for its endpoints before the
    /// person agreed to its host, which would reach a host chosen by bytes the server wrote; and a
    /// flow started with endpoints other than the ones that were shown.
    #[test]
    fn a_sign_in_asks_each_host_only_after_the_person_agreed_to_it_and_signs_in_under_what_was_shown()
     {
        let directory = scratch("cli-mcp-auth-order");
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://accounts.example/o/auth",
            "https://oauth.example/token",
        );

        let (outcome, screen) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            ALL_THE_WAY,
            true,
        );

        outcome.expect("signed in");
        assert_eq!(
            log.said(),
            [
                format!("servers {SERVER}"),
                format!("endpoints {ISSUER}"),
                "secret".to_string(),
                format!(
                    "sign-in authorize=https://accounts.example/o/auth \
                     token=https://oauth.example/token client=my-client-id scopes={SCOPE}"
                ),
            ]
        );
        // Both hosts and the scope were put to the person before anything was sent to them.
        for shown in [
            ISSUER,
            "https://accounts.example/o/auth",
            "https://oauth.example/token",
            SCOPE,
        ] {
            assert!(screen.contains(shown), "{shown} was not shown:\n{screen}");
        }
        assert!(screen.contains("signed in to mail"), "{screen}");
    }

    /// SERVERS-30 and SERVERS-11: an answer that is not a `y` to the authorization server stops the
    /// command before that host is asked for anything and before anything is stored, whatever the
    /// answer is, including the end of the input. The regression it rejects: a flow that takes any
    /// line, or none, for a yes.
    #[test]
    fn anything_but_a_y_to_the_authorization_server_asks_it_nothing() {
        for typed in ["n\n", "\n", "yes please\n", "yy\n", "ye\n", "", "1\n"] {
            let directory = scratch("cli-mcp-auth-no");
            let log = Log::default();
            let steps = standing(
                &log,
                &[ISSUER],
                "https://a.example/a",
                "https://a.example/t",
            );

            let (outcome, _) = authing(
                &directory,
                &steps,
                Some(signed_in_declaration()),
                typed,
                true,
            );

            let refused = outcome.expect_err(typed);
            assert!(
                matches!(refused.0, Ending::Refused),
                "{typed:?}: {refused:?}"
            );
            assert_eq!(log.said(), [format!("servers {SERVER}")], "{typed:?}");
        }
    }

    /// SERVERS-30, SERVERS-11: a server whose metadata names a
    /// host the person was not told to expect is put to them, and on no nothing is sent to it: the
    /// authorization server named is shown, a no ends the command, and the stand-in was asked only
    /// for the declared server's own metadata. The same when the endpoints it names are another host
    /// than the issuer's and the person says no to them: the browser flow, the secret prompt and the
    /// token host are never reached. The regressions it rejects: a flow that signs in at whatever
    /// host the metadata names without asking, and one that asks for the client secret before the
    /// endpoints were agreed to.
    #[test]
    fn a_server_whose_metadata_names_another_host_is_put_to_the_person_and_nothing_is_sent_on_no() {
        // A different host from the one declared, named by the server.
        let directory = scratch("cli-mcp-auth-other-host");
        let log = Log::default();
        let steps = standing(
            &log,
            &["https://elsewhere.example/"],
            "https://elsewhere.example/auth",
            "https://elsewhere.example/token",
        );
        let (outcome, screen) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            "n\n",
            true,
        );
        assert!(matches!(outcome.expect_err("refused").0, Ending::Refused));
        assert!(screen.contains("https://elsewhere.example/"), "{screen}");
        assert_eq!(log.said(), [format!("servers {SERVER}")]);
        assert!(!directory.join("mcp-oauth").exists());

        // The issuer is agreed to and the endpoints it then names are refused.
        let directory = scratch("cli-mcp-auth-other-endpoints");
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://elsewhere.example/auth",
            "https://elsewhere.example/token",
        );
        let (outcome, screen) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            "y\nn\nmy-client-id\n",
            true,
        );
        assert!(matches!(outcome.expect_err("refused").0, Ending::Refused));
        assert!(
            screen.contains("https://elsewhere.example/token"),
            "{screen}"
        );
        assert_eq!(
            log.said(),
            [format!("servers {SERVER}"), format!("endpoints {ISSUER}")]
        );
    }

    /// Where several authorization servers are named, the person picks one by its number, and a
    /// number that is not on the list, or anything else, stops the command with nothing asked of any
    /// of them. The regression it rejects: a pick that falls back to the first.
    #[test]
    fn a_choice_among_several_servers_is_by_a_number_on_the_list_and_nothing_else_is_taken() {
        for (typed, expected) in [
            ("2\ny\nmy-client-id\n", Some("https://second.example/")),
            ("1\ny\nmy-client-id\n", Some("https://first.example/")),
            ("0\n", None),
            ("3\n", None),
            ("first\n", None),
            ("\n", None),
            ("-1\n", None),
        ] {
            let directory = scratch("cli-mcp-auth-several");
            let log = Log::default();
            let steps = standing(
                &log,
                &["https://first.example/", "https://second.example/"],
                "https://second.example/auth",
                "https://second.example/token",
            );

            let (outcome, _) = authing(
                &directory,
                &steps,
                Some(signed_in_declaration()),
                typed,
                true,
            );

            match expected {
                Some(issuer) => {
                    outcome.expect(typed);
                    assert_eq!(log.said()[1], format!("endpoints {issuer}"), "{typed:?}");
                }
                None => {
                    assert!(matches!(outcome.expect_err(typed).0, Ending::Refused));
                    assert_eq!(log.said(), [format!("servers {SERVER}")], "{typed:?}");
                }
            }
        }
    }

    /// A command typed where nobody can be asked asks nothing of any host, not even the declared
    /// server's own, and stores nothing. The regression it rejects: a sign-in that runs with a pipe
    /// on stdin answering for the person.
    #[test]
    fn where_nobody_can_be_asked_no_host_is_reached() {
        let directory = scratch("cli-mcp-auth-nobody");
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://a.example/a",
            "https://a.example/t",
        );

        let (outcome, _) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            ALL_THE_WAY,
            false,
        );

        assert!(matches!(outcome.expect_err("refused").0, Ending::Refused));
        assert!(log.said().is_empty(), "{:?}", log.said());
    }

    /// A server that is not declared, one that is local, and one declared with no scope are each
    /// refused before any host is asked, with the sentence for it.
    #[test]
    fn a_server_that_cannot_be_signed_in_to_is_refused_before_any_host_is_asked() {
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://a.example/a",
            "https://a.example/t",
        );

        let directory = scratch("cli-mcp-auth-undeclared");
        let (outcome, _) = authing(&directory, &steps, None, ALL_THE_WAY, true);
        assert!(matches!(
            outcome.expect_err("undeclared").0,
            Ending::Argument
        ));

        let directory = scratch("cli-mcp-auth-local");
        let local = Declaration::stdio(vec!["/opt/srv".to_string()], Vec::new(), None)
            .expect("a local declaration");
        let (outcome, _) = authing(&directory, &steps, Some(local), ALL_THE_WAY, true);
        assert!(matches!(outcome.expect_err("local").0, Ending::Argument));

        let directory = scratch("cli-mcp-auth-no-scope");
        let plain = Declaration::http(SERVER.to_string()).expect("a declaration");
        let (outcome, _) = authing(&directory, &steps, Some(plain), ALL_THE_WAY, true);
        assert!(matches!(outcome.expect_err("no scope").0, Ending::Argument));

        assert!(log.said().is_empty(), "{:?}", log.said());
    }

    /// A host a server published is drawn before it is shown: a control character or a character
    /// that draws as nothing is written out, so a metadata document cannot clear the screen or hide
    /// part of an address the person is asked to agree to.
    #[test]
    fn a_host_the_server_wrote_is_drawn_with_its_hidden_characters_written_out() {
        let drawn = crate::mcp::drawn_host("https://a.example/\u{1b}[2J\u{202e}x");

        assert!(!drawn.contains('\u{1b}'), "{drawn:?}");
        assert!(!drawn.contains('\u{202e}'), "{drawn:?}");
    }

    /// SERVERS-30: no client id typed ends the command as failed with the sentence that says one is
    /// needed, before the client secret is asked for and before the browser flow starts, so nothing
    /// is stored. The regression it rejects: an empty id passed on to the sign-in, which would start
    /// a browser flow for a client nobody named.
    #[test]
    fn no_client_id_ends_the_command_before_the_secret_is_asked_for_and_before_any_sign_in() {
        let directory = scratch("cli-mcp-auth-no-client");
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://accounts.example/o/auth",
            "https://oauth.example/token",
        );

        let (outcome, _) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            "y\ny\n\n",
            true,
        );

        let (ending, said) = outcome.expect_err("no client id");
        assert_eq!(ending, Ending::Failed);
        assert_eq!(said, t!(mcp_auth_no_client));
        assert!(
            !log.said()
                .iter()
                .any(|asked| asked == "secret" || asked.starts_with("sign-in")),
            "{:?}",
            log.said()
        );
    }

    /// SERVERS-30: a client id that is not one printable word of at most 256 characters, and a client
    /// secret that is not one either, end the command as an argument error with the sentence for that
    /// value, and no sign-in is started. The regression it rejects: a value the client refuses being
    /// passed on to the sign-in, which would put a browser flow in front of the person for a client
    /// that cannot be used.
    #[test]
    fn a_client_id_or_secret_that_is_refused_ends_the_command_with_no_sign_in() {
        let directory = scratch("cli-mcp-auth-bad-client");
        let log = Log::default();
        let steps = standing(
            &log,
            &[ISSUER],
            "https://accounts.example/o/auth",
            "https://oauth.example/token",
        );
        let too_long = "x".repeat(257);
        for typed_id in ["two words", too_long.as_str()] {
            let (outcome, _) = authing(
                &directory,
                &steps,
                Some(signed_in_declaration()),
                &format!("y\ny\n{typed_id}\n"),
                true,
            );

            let (ending, said) = outcome.expect_err(typed_id);
            assert_eq!(ending, Ending::Argument, "{typed_id:?}");
            assert_eq!(said, t!(auth_google_client_id_refused), "{typed_id:?}");
        }
        assert!(
            !log.said().iter().any(|asked| asked.starts_with("sign-in")),
            "{:?}",
            log.said()
        );

        // A secret the client refuses, with an id it accepts.
        let log = Log::default();
        let mut steps = standing(
            &log,
            &[ISSUER],
            "https://accounts.example/o/auth",
            "https://oauth.example/token",
        );
        steps.secret = Some(Secret::new("a secret with spaces"));
        let (outcome, _) = authing(
            &directory,
            &steps,
            Some(signed_in_declaration()),
            ALL_THE_WAY,
            true,
        );
        let (ending, said) = outcome.expect_err("a refused secret");
        assert_eq!(ending, Ending::Argument);
        assert_eq!(said, t!(auth_google_client_secret_refused));
        assert!(
            !log.said().iter().any(|asked| asked.starts_with("sign-in")),
            "{:?}",
            log.said()
        );
    }

    /// A failure of the metadata is worded from a closed value and quotes nothing the server wrote.
    #[test]
    fn a_failure_to_find_where_to_sign_in_is_worded_without_the_servers_words() {
        let directory = scratch("cli-mcp-auth-failed");
        for failed in [
            Failed::Denied,
            Failed::Status,
            Failed::Transport,
            Failed::Unusable,
        ] {
            let log = Log::default();
            let mut steps = standing(
                &log,
                &[ISSUER],
                "https://a.example/a",
                "https://a.example/t",
            );
            steps.issuers = Err(failed);

            let (outcome, _) = authing(
                &directory,
                &steps,
                Some(signed_in_declaration()),
                ALL_THE_WAY,
                true,
            );

            let (ending, said) = outcome.expect_err("a failure");
            assert!(matches!(ending, Ending::Failed));
            assert!(said.contains("mail"), "{said}");
            assert_eq!(log.said(), [format!("servers {SERVER}")]);
        }
    }

    /// A sign-in that stops with nothing stored for the browser's missing code, the reply's missing
    /// refresh token or a clock before 1970 says so in words that name this command with the alias,
    /// and not `bravebot auth login`, which signs in to a model service and does nothing for this
    /// server. The regression it rejects: the sentences written for the Google sign-in, which send the
    /// person to the wrong command.
    #[test]
    fn a_sign_in_that_stopped_tells_the_person_to_run_this_command_again() {
        for stopped in [
            sign_in::SignInError::NoCode,
            sign_in::SignInError::NoRefreshToken,
            sign_in::SignInError::Clock,
        ] {
            let said = said_of_sign_in(&stopped, "mail");
            assert!(said.contains("bravebot mcp auth mail"), "{stopped}: {said}");
            assert!(!said.contains("auth login"), "{stopped}: {said}");
            assert!(said.contains("nothing was stored"), "{stopped}: {said}");
        }
    }
}
