---
id: NET
title: Network egress
status: normative
governs:
  - crates/net/src/address.rs
  - crates/net/src/lib.rs
  - crates/net/src/transport.rs
  - crates/net/src/websocket.rs
documented-by: docs/website/docs/security/security.md
---

## Scope

Every request this process makes to the network: what has to be true before one leaves, and what
comes back. What the returned bytes are labelled, and what may then be done with them, is
[labels.md](labels.md).

The listener of the ChatGPT sign-in ([CHATGPT-4](chatgpt-sign-in.md#CHATGPT-4)) makes no request, so
no clause here applies to it. It binds `127.0.0.1` and accepts a connection from any program on this
machine, and each answer is a fixed status and a fixed page that repeats nothing from the request.
[NET-10](#NET-10) lets a stream to a server on this machine be waited on without a bound, and says
nothing about a port this process listens on. What the listener accepts is the ChatGPT spec's.

The listener of `bravebot trigger serve` ([TRIGGER-6](triggers.md#TRIGGER-6)) makes no request either,
so no clause here applies to it. It binds `127.0.0.1`, and each answer is a fixed status and a fixed
page that repeats nothing from the request. What it accepts is the trigger spec's.

The daily usage ping ([PING-9](usage-ping.md#PING-9)) is a request this process makes on its own
behalf, not on a turn's. It goes through the one call like any other, with only its own address
routed and no credential, and its reply's body is never read. What it holds and when it goes is the
usage ping spec's.

A crate that drives a turn for a surface elsewhere is under these clauses without being named by
them. It builds no client of its own, so it is not a second egress and needs no clause here; what it
does instead is [layering.md](layering.md)'s, and it is narrower than "reaches the network through
the one call": a front end composes no request at all. Asking a service what it serves is the crate
that speaks to that service's job, and a front end asks that crate. Two front ends wanting different
fields out of one answer is a reason to widen what that crate returns, never a reason for either to
assemble the request itself.

**Why it matters here rather than only in the layering.** A front end that composes its own request
decodes its own reply, and decoding a reply off the network is a declassification. So the cost of
the shorter road is a guarded site in a crate that should hold none, and it is paid in
[labels.md](labels.md) rather than here, which is why a reader of this document would not otherwise
see it.

## Clauses

<a id="NET-1"></a>
### NET-1: this process has one way out, and it is not optional

Every outbound request this process makes goes through a single call. The HTTP client is private to
that module and no other crate depends on it, so there is no second path that could skip the gate. A
`web_search` call sends its request through this call as a `fetch_url` call does
([WEBSEARCH-7](tools/web-search.md#WEBSEARCH-7)).

A `Request` formats with `{:?}` as the names of its headers and the length of its body, and never
their values or the bytes, because a header carries a credential: the key of a search, the
`authorization` of a model backend.

**Why.** This is the whole property, and it is structural rather than a matter of discipline. In
the design this replaces, using the hardened helper was optional and two of three fetchers
bypassed the redirect check.

`verified-by: bravebot_core::policy::network_egress_requires_the_fetch_capability`
`verified-by: bravebot_net::egress::a_successful_fetch_returns_a_labelled_body`
`verified-by: bravebot_net::egress::a_fetch_without_the_capability_is_refused`
`verified-by: bravebot_agent::web_search::a_search_returns_a_reference_sends_the_key_in_one_header_and_asks_about_the_query`
`verified-by: bravebot_net::lib::a_request_prints_its_header_names_and_never_their_values`

<a id="NET-2"></a>
### NET-2: a redirect is revalidated on every hop

Redirects are followed by hand and each new URL is put to the gate before it is fetched. The chain
is bounded, so a loop ends rather than running forever.

**Why.** Following redirects automatically would mean the gate only ever saw the first URL, and a
permitted host could hand off to a denied one.

Revalidating is what makes a hop checkable; what the check consists of depends on why the request is
being made. For a `fetch_url` call it is [FETCH-4](tools/fetch-url.md#FETCH-4), which holds the
chain to the host a person approved. For a `web_search` call it is
[WEBSEARCH-7](tools/web-search.md#WEBSEARCH-7), which refuses a hop to any host but the search host
whatever rules allow, and asks nobody. For this program's own connection to its endpoint it is the
capability and nothing more, for the reason that clause gives. Whichever it is, the hop is also held
to the transport the hop before it used, by [NET-9](#NET-9), and for a `fetch_url` or a `web_search`
call to the address its host resolves to, by [FETCH-8](tools/fetch-url.md#FETCH-8).

A request may instead refuse redirects (`Request::refusing_redirects`). A redirect in answer to it is
returned as the failure it is, with the status it came with, and nothing is sent to the address it names,
so there is no hop to revalidate. It is for a request that carries a credential to a destination fixed by the
program or by the person's own configuration, such as the serving host of a ChatGPT account
([CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2)) and of an xAI account ([XAI-16](xai-sign-in.md#XAI-16)), and Brave's
premium host, which the premium key is presented to ([PREM-10](premium-credentials.md#PREM-10)).

A request carries a purpose (`Request::for_purpose`), one of a list fixed in `bravebot-net` and chosen by
its caller. It is written on the diagnostic log line of a failure of the request
([DIAG-7](diagnostic-log.md#DIAG-7)) and decides nothing else. A request whose caller states none has the
purpose `unlabelled`. The purpose belongs to the request and not to a hop, so a failure after a redirect is
written with the caller's purpose and against the host the caller asked, never one a redirect named.

`verified-by: bravebot_net::egress::every_redirect_hop_is_revalidated`
`verified-by: bravebot_core::policy::a_fetch_cannot_be_redirected_to_a_host_nobody_approved`
`verified-by: bravebot_core::policy::a_search_cannot_be_redirected_to_another_host_and_the_host_is_not_asked_about`
`verified-by: bravebot_net::egress::a_redirect_loop_is_bounded`
`verified-by: bravebot_net::lib::redirect_status_codes_are_recognised`
`verified-by: bravebot_net::lib::absolute_redirects_are_used_as_given`
`verified-by: bravebot_net::lib::path_absolute_redirects_keep_the_authority`
`verified-by: bravebot_aichat::client::a_gateway_client_refusing_redirects_goes_nowhere_a_reply_names`
`verified-by: bravebot_aichat::client::a_redirect_in_answer_to_the_xai_listing_is_a_failure_and_goes_nowhere`
`verified-by: bravebot_aichat::client::a_redirect_from_the_premium_host_is_a_failure_and_goes_nowhere`
`verified-by: bravebot_net::lib::relative_redirects_resolve_against_the_parent_path`
`verified-by: bravebot_net::lib::scheme_relative_redirects_keep_the_scheme`
`verified-by: bravebot_net::lib::a_request_refusing_redirects_is_answered_with_the_redirects_status_and_goes_no_further`
`verified-by: bravebot_net::lib::a_failure_after_a_redirect_keeps_the_callers_purpose_and_host`
`verified-by: bravebot_net::lib::a_request_with_no_purpose_is_written_with_the_unlabelled_word`

<a id="NET-3"></a>
### NET-3: only http and https ever reach the network

Any other scheme is refused before a connection is attempted, rather than handed to a library to
interpret.

**Why.** A URL is routing, and a scheme this code does not understand is a destination nobody
decided on.

`verified-by: bravebot_net::lib::only_http_schemes_are_permitted`
`verified-by: bravebot_net::egress::non_http_schemes_never_reach_the_network`

<a id="NET-4"></a>
### NET-4: a body is capped, and a truncated one says so

Past the cap the body is cut, and the result reports that it was. A body that stops partway is a
failure rather than a short success, and a read that fails is not reported as a short body.

**Why.** Silence would let a caller treat half an answer as the whole one. This is resource
hygiene, not content inspection: the bytes are never parsed to decide anything.

`verified-by: bravebot_net::lib::bodies_are_capped`
`verified-by: bravebot_net::lib::small_bodies_are_not_reported_as_truncated`
`verified-by: bravebot_net::lib::a_failed_read_is_not_a_short_body`
`verified-by: bravebot_net::egress::a_body_that_stops_partway_is_a_failure_rather_than_a_short_body`
`verified-by: bravebot_net::lib::a_streamed_body_that_ends_at_the_cap_is_not_truncated`
`verified-by: bravebot_net::lib::a_streamed_body_past_the_cap_is_cut_and_says_so`

<a id="NET-5"></a>
### NET-5: each phase of a request is bounded separately

Connecting, starting to reply, and continuing to reply are timed apart. A reply that is still
arriving is not cut off for having taken a while to start, and one that stops arriving is given
up on rather than waited for indefinitely.

A request that knows how long its reply can run says so, and is given that long and no longer in
place of the bound on a reply of unstated length. A reply written in full before any of it is sent
is given it for the wait and again for the whole. A stream, which begins at once, is given it from
the moment it begins, and waits to begin no longer than any other reply. The gap allowed between
two pieces of a reply is the same however long the request says its reply may take. A stream from
this machine that asks is the one exception ([NET-10](#NET-10)).

A request may state a gap of its own where the person it is made for chose one
([BACKEND-55](backends.md#BACKEND-55)). That gap replaces the default, longer or shorter, and moves
no other bound: the wait for a reply to begin and the time the whole of it may take stay as the
request and this clause set them, so a gap longer than those leaves the reply to be ended by them.
A stream waited on through any silence ([NET-10](#NET-10)) is held to no gap, stated or not.

A reply cut at the end of its time is reported as out of time and is not worth another attempt. It
was still being written when it was cut, and asked for again it is written as long again and billed
again. A reply that stopped arriving is not cut at the end of its time: it is worth another attempt
([NET-6](#NET-6)). A reply asked for whole within a time its request stated is out of time too when
that time runs out before any of it arrives, since it is written before any of it is sent. Any other
reply that never began is a connection that gave out.

**Why.** One timeout over the whole call cannot tell a slow answer from a dead connection, and
choosing a single number makes one of those two cases wrong. The same holds between replies: a
model writing 128,000 tokens takes about half an hour, and a bound that long on every reply would
leave a request nothing is answering waiting as long. A stream's first bytes come at once, so
waiting longer for them buys nothing. A connection that has gone quiet is the same connection
however long its reply was going to be.

`verified-by: bravebot_net::egress::a_reply_still_arriving_is_not_cut_off_for_taking_longer_than_it_took_to_start`
`verified-by: bravebot_net::egress::a_reply_that_takes_longer_than_the_send_bound_to_start_is_not_a_failed_send`
`verified-by: bravebot_net::egress::a_reply_that_never_comes_gives_up`
`verified-by: bravebot_net::egress::a_reply_that_stops_arriving_is_given_up_on`
`verified-by: bravebot_net::egress::a_request_stating_how_long_its_reply_may_take_is_given_that_long`
`verified-by: bravebot_net::egress::a_reply_outlasting_the_time_its_request_stated_is_given_up_on`
`verified-by: bravebot_net::egress::a_reply_written_before_any_of_it_is_sent_is_waited_on_as_long_as_its_request_stated`
`verified-by: bravebot_net::egress::a_reply_written_before_any_of_it_is_sent_is_out_of_time_when_it_outlasts_its_stated_bound`
`verified-by: bravebot_net::egress::a_stream_is_waited_on_to_begin_no_longer_whatever_its_request_said`
`verified-by: bravebot_net::egress::a_reply_that_stops_arriving_is_given_up_on_however_long_its_request_said_it_may_take`
`verified-by: bravebot_net::egress::a_request_stating_a_longer_gap_between_pieces_is_waited_on_that_long`
`verified-by: bravebot_net::egress::a_request_stating_a_shorter_gap_gives_up_on_a_quiet_reply_sooner`
`verified-by: bravebot_net::egress::a_stated_gap_does_not_end_a_stream_from_this_machine_that_asks_to_be_waited_on`

<a id="NET-6"></a>
### NET-6: a failure that means "not now" may be retried, and nothing else may

A connection that gave out is worth another attempt: a timeout, a socket that went away, a name that
did not resolve, and a network that is down or unreachable. A refusal is not, and only the statuses
that mean the server is temporarily unable are treated as retryable: 408, 429, 500, 502, 503 and
504, and 520 to 524, which a proxy in front of the service answers when the service behind it
fails, closes the connection, does not answer in time or cannot be reached. 525 and 526, a
certificate the proxy cannot accept, are not, since a second request meets the same one.

A reply that stopped arriving, meaning the gap allowed between two pieces of it ran out
([NET-5](#NET-5)), is a timeout of the connection and is worth another attempt, whether the failure
was met while the body was read whole or in pieces. The transport reports that timeout inside an I/O
error whose kind names nothing, so it is read from the transport's error variant and never from its
text. A reply cut at the end of its time stays out of time and is not worth another attempt. An I/O
error that names no kind of failure and wraps no transport error is not worth another attempt.

A `Retry-After` header on such an answer is read as whole seconds or an IMF-fixdate HTTP date and
carried on the failure as a duration of at most one hour. A value that is neither, a date already
past aside, is absent. It is a number that only sets a timer ([BACKEND-54](backends.md#BACKEND-54)):
the header's text is never kept or shown, and the retryable set above is decided from the status
alone. A 429 that carries no wait, because the header is absent, is neither of those forms or asks
for zero seconds, is sent again on a longer schedule than the failures above
([BACKEND-54](backends.md#BACKEND-54)). That schedule is decided from the status and the parsed
figure, and no other header is read as a wait.

A request that presents a client certificate ([NET-11](#NET-11)) is also sent once more after a
connection-level failure on its first hop (for example a reset or a TLS handshake failure), and only when reading
the certificate and key files again found a different pair than the one that failed. This adds to the
rules above. It changes nothing about which failures are retryable, a refusal by status is still not
sent again, and the extra send is made at most once for a request, on its first hop and never on the
hop of a redirect.

**Why.** Retrying a refusal turns one denied request into several. A failed name lookup is retried
whatever it failed on, because a name that does not exist and a network that is not up yet cannot be
told apart by the failure ([Known costs](#known-costs)).

`verified-by: bravebot_net::lib::a_connection_that_gave_out_is_worth_another_attempt_and_a_refusal_is_not`
`verified-by: bravebot_net::lib::a_network_that_is_down_is_worth_another_attempt`
`verified-by: bravebot_net::lib::a_body_that_went_quiet_is_worth_another_attempt`
`verified-by: bravebot_net::egress::a_reply_that_stops_arriving_is_given_up_on`
`verified-by: bravebot_net::egress::a_reply_that_stops_arriving_is_given_up_on_however_long_its_request_said_it_may_take`
`verified-by: bravebot_net::lib::a_request_whose_name_did_not_resolve_is_worth_another_attempt`
`verified-by: bravebot_net::lib::a_lookup_that_failed_another_way_is_reported_as_it_failed`
`verified-by: bravebot_net::lib::the_systems_own_failed_lookup_is_reported_as_a_host_not_found`
`verified-by: bravebot_net::lib::only_the_statuses_that_mean_not_now_are_worth_another_attempt`
`verified-by: bravebot_net::lib::a_changed_pair_is_sent_once_more_after_a_refused_handshake`
`verified-by: bravebot_net::lib::an_unchanged_pair_is_not_sent_again`
`verified-by: bravebot_net::lib::a_half_written_rotation_keeps_the_pair_in_use_and_is_not_sent_again`
`verified-by: bravebot_net::lib::a_refusal_by_status_does_not_read_the_pair_again`
`verified-by: bravebot_net::lib::a_retry_after_is_read_as_seconds_or_a_date_and_bounded`
`verified-by: bravebot_net::lib::a_status_carries_the_wait_the_server_asked_for_and_nothing_it_wrote`
`verified-by: bravebot_net::egress::a_non_success_status_is_an_error`

<a id="NET-7"></a>
### NET-7: what a handshake is validated against is the machine's answer, not this build's alone

A build ships a set of certificate authorities, and the environment may name others in their place:
`SSL_CERT_FILE` for a bundle, `SSL_CERT_DIR` for a directory of them. What they name replaces the
shipped set rather than adding to it. The two paths are read independently, so one that yields no
certificate does not discard what the other held; where neither held anything, nothing is trusted
rather than the shipped set coming back. Which roots are in force, and any named path that yielded
nothing, are reported by `doctor` ([CLI-7](cli.md#CLI-7)), each such path rather than the first of
them.

Where the environment names neither path, a settings file may: `SSL_CERT_FILE` and `SSL_CERT_DIR` in
the `env` block of the person's own layers ([BACKEND-33](backends.md#BACKEND-33)), which are read
once, before the first connection, by whatever entry point goes on to connect. The pair comes whole
from one place: an exported variable naming either path means the file's are not consulted, so a
bundle in a file is never added to an exported directory. `doctor` names the file the roots came
from.

**Why.** A network that inspects TLS presents a certificate from an authority whoever set the
machine up has already installed, and every other client on it honours these two variables. A
program that read neither would refuse every connection over an authority its user had already
decided to trust, and nothing in any diagnostic would point at the cause.

Replacing rather than adding is the decision the rest of the machine makes with these variables: a
bundle is the whole of what to trust, and somebody pinning a private authority has ruled the public
ones out on purpose. Returning to the shipped set when a named path yields nothing would undo that
in silence, and would leave the connection they were trying to fix failing for a reason nothing
states.

Reading the two paths independently is the other side of the same bargain. A machine that names both
commonly has only one of them, and discarding the certificates it does have because a second path
was missing would cost every connection this process makes to save a line in a report. The line is
still owed, because the set in force is then not the set that was asked for. Two paths that yield
nothing are two lines, since the two variables are two decisions: a report naming one of them has
whoever fixes that path run `doctor` again to be told about the other, and the roots line says only
that nothing is trusted.

`verified-by: bravebot_net::transport::an_environment_that_names_no_certificates_leaves_the_built_in_roots_in_force`
`verified-by: bravebot_net::transport::a_certificate_file_the_environment_names_is_what_is_trusted`
`verified-by: bravebot_net::transport::a_certificate_directory_is_read_alongside_a_file`
`verified-by: bravebot_net::transport::a_variable_that_is_set_but_empty_names_nothing`
`verified-by: bravebot_net::transport::the_named_certificates_replace_the_built_in_roots`
`verified-by: bravebot_net::transport::a_certificate_file_that_cannot_be_read_trusts_nothing_and_says_which_path`
`verified-by: bravebot_net::transport::a_certificate_file_holding_no_certificate_is_refused`
`verified-by: bravebot_net::transport::a_certificate_directory_holding_none_is_refused`
`verified-by: bravebot_net::transport::a_directory_entry_that_is_not_a_certificate_is_skipped`
`verified-by: bravebot_net::transport::a_path_that_yields_nothing_does_not_discard_one_that_does`
`verified-by: bravebot_net::transport::every_named_path_that_yields_nothing_is_reported_rather_than_the_first`
`verified-by: bravebot_cli::doctor::the_network_section_names_every_path_that_yielded_nothing`
`verified-by: bravebot_net::transport::a_certificate_file_a_settings_file_names_is_what_is_trusted`
`verified-by: bravebot_net::transport::exported_roots_replace_the_files_rather_than_joining_them`
`verified-by: bravebot_net::transport::a_client_gets_the_built_in_roots_when_nothing_names_others`
`verified-by: bravebot_net::transport::a_client_built_from_named_certificates_trusts_exactly_those`
`verified-by: bravebot_net::lib::named_roots_decide_who_a_handshake_trusts`
`verified-by: bravebot_net::lib::the_one_way_out_is_built_against_the_stated_transport_rather_than_a_default_client`

<a id="NET-8"></a>
### NET-8: a proxy is configured on purpose, and named in the report

The proxy every client in this process uses is read once, from `ALL_PROXY`, `HTTPS_PROXY` and
`HTTP_PROXY` in that order and in either case, with `NO_PROXY` naming the hosts that bypass it, and
is then set on each client explicitly rather than left to a library's default. A proxy whose
protocol this build cannot connect through is not carried at all. `doctor` names the proxy by
protocol, host and port, the hosts it is not used for, and whether it requires a credential, or says
that a proxy was named and is not the route; the credential itself is never printed.

Where the environment names none of the three, the person's settings file may
([BACKEND-33](backends.md#BACKEND-33)), for a process a launcher or a service started with no shell
profile. The answer comes whole from the environment when it names any of them, whether or not that
value parses, so a file's `ALL_PROXY` never outranks an exported `HTTPS_PROXY` by the order the
variables are read in and an exported variable that names no route is reported rather than replaced.
`NO_PROXY` is the one name read on its own: an exported one applies to a route a file stated and the
file's is not consulted beside it, and the file's applies when nothing was exported. A project or
local file's value is never used. `doctor` names the file that stated the proxy, and a checkout's
file that stated one as read and not used, neither with the value.

A variable that is set and non-empty and whose value cannot be read as a proxy address is named too,
one line each, in the order the variables are read and in either case. That covers a value that is
not a uri at all, one naming no authority, and one whose scheme no proxy speaks: the report says the
value could not be read as a proxy rather than that it is not a uri, since `gopher://proxy.corp` is a
uri and naming it as one would send a reader after a typo that is not there. Only the name: the value is withheld on the
same terms the credential is. One line each counts variables and not spellings: where the
environment matches a name without regard to case, as Windows does, both spellings answer with the
one value somebody set and it is named once, under the spelling read first. Two spellings holding
two different values are two variables and are named separately. The reader passes over such a value and goes on to the next variable,
so a later variable may still be the route, and every unparseable variable is named whether or not
one of them was: a variable naming no route is a statement about this machine the program is not
honouring, and `doctor` ends on a configuration error for it as it does for a path that holds no
certificate.

**Why.** Honouring the variables is right: they are how whoever set the machine up states the only
route off it, and a program that ignored them would not connect at all. Inheriting them is not.
Behaviour inherited from a default is a property of a dependency's version rather than a decision
here, and a release that changed that default would silently start or stop routing every request
this process makes through somebody else's machine, with no test to notice.

What a proxy is trusted with is what the person who configured it decided to trust it with. It
carries request bodies, which for this process means conversation content, and it can read them only
where it also terminates TLS, which takes an authority this process trusts and therefore
[NET-7](#NET-7): a second statement by the same person, on the same machine, that every other client
on it is held to as well. A proxy nobody stated sees nothing, and one somebody stated sees what they
already let it see.

A protocol that cannot be connected through is dropped rather than held, because holding it would
make the report name a route no request takes: the transport library answers a proxy it has no
support for by connecting directly, and, for one set rather than read from the environment, by
ending the process at the first connection. Saying that one was named and is not the route is what a
person can act on.

The credential is withheld for the reason every other secret in that report is: a proxy uri carries
a username and password on the networks that require one, and a diagnostic that printed one is a
diagnostic people paste into issues. That one is in use is still said, because a proxy refusing an
unauthenticated request is among the failures the report exists to explain. `NO_PROXY` is named for
the same reason in the other direction: it decides whether a proxy in force applies to the host that
is failing, and `NO_PROXY=*` leaves one configured and used for nothing.

A value that cannot be read as a proxy address is named for the reason an unusable protocol is. The reader's answer to one
is to try the next variable, so the route it settles on and the route somebody wrote down are two
different things and the report otherwise states only the first: a machine whose one way out is a
mistyped `HTTPS_PROXY` says that no proxy was named, or names a lower-priority variable as the route,
and either reads as a denial of the thing that was set. The name alone is enough to act on, and is
all that is printed: a value that failed to parse is as likely to carry a credential as one that
did, since the usual mistake is a uri missing its scheme and the username stays where it was.

`verified-by: bravebot_net::transport::the_proxy_a_client_gets_is_the_one_stated_rather_than_a_library_default`
`verified-by: bravebot_net::transport::a_proxy_is_named_without_the_credential_it_carries`
`verified-by: bravebot_net::transport::a_proxy_without_a_credential_is_not_reported_as_having_one`
`verified-by: bravebot_net::transport::a_proxy_protocol_this_build_cannot_connect_through_is_not_the_route`
`verified-by: bravebot_net::transport::a_proxy_variable_that_cannot_be_parsed_is_named`
`verified-by: bravebot_net::transport::the_values_a_proxy_variable_cannot_hold_are_each_named`
`verified-by: bravebot_net::transport::a_proxy_variable_naming_a_bare_host_is_not_a_problem_to_report`
`verified-by: bravebot_net::transport::a_proxy_variable_that_cannot_be_parsed_is_named_without_its_value`
`verified-by: bravebot_net::transport::a_proxy_variable_that_parses_or_is_empty_is_not_named`
`verified-by: bravebot_net::transport::every_proxy_variable_that_cannot_be_parsed_is_named_in_the_order_they_are_read`
`verified-by: bravebot_net::transport::a_lower_case_proxy_variable_that_cannot_be_parsed_is_named`
`verified-by: bravebot_net::transport::a_proxy_variable_a_case_folding_lookup_answers_twice_is_named_once`
`verified-by: bravebot_net::transport::two_spellings_of_a_proxy_variable_holding_different_values_are_both_named`
`verified-by: bravebot_cli::doctor::the_network_section_names_a_proxy_variable_that_cannot_be_parsed`
`verified-by: bravebot_cli::doctor::the_network_section_names_every_proxy_variable_that_cannot_be_parsed`
`verified-by: bravebot_cli::running::doctor_ends_on_the_configuration_status_for_a_proxy_variable_that_names_no_route`
`verified-by: bravebot_cli::doctor::a_proxy_this_build_cannot_connect_through_is_reported_as_not_the_route`
`verified-by: bravebot_cli::doctor::the_network_section_names_the_hosts_a_proxy_is_not_used_for`
`verified-by: bravebot_cli::doctor::the_network_section_names_the_roots_in_force_and_the_proxy`
`verified-by: bravebot_cli::doctor::the_network_section_never_prints_a_proxy_credential`
`verified-by: bravebot_net::transport::a_proxy_a_settings_file_states_is_the_one_a_client_carries`
`verified-by: bravebot_net::transport::an_exported_proxy_beats_the_file_whatever_names_each_used`
`verified-by: bravebot_net::transport::an_exported_proxy_that_does_not_parse_is_not_replaced_by_the_file`
`verified-by: bravebot_net::transport::a_proxy_in_the_file_that_does_not_parse_is_named_and_is_not_the_route`
`verified-by: bravebot_net::transport::a_file_proxy_honours_the_no_proxy_it_is_given_and_keeps_its_credential`
`verified-by: bravebot_net::transport::an_exported_no_proxy_applies_to_a_file_proxy_in_place_of_the_files`
`verified-by: bravebot_net::transport::a_settings_file_hands_over_the_six_names_and_nothing_else`
`verified-by: bravebot_net::transport::no_proxy_matches_wildcard_domains_and_cidr_blocks`
`verified-by: bravebot_cli::doctor::the_network_section_names_the_file_that_stated_the_proxy_and_the_one_that_was_ignored`
`verified-by: bravebot_cli::doctor::the_network_section_names_no_file_when_the_environment_decided`

<a id="NET-9"></a>
### NET-9: a redirect may not take an https chain into cleartext

A hop from an https URL to a cleartext http one is refused, on every request that goes out the one
way [NET-1](#NET-1) describes and whatever asked for it. Each hop is held to the transport the hop
before it used, so a chain with no TLS to lose continues and one that picks TLS up part way through
cannot put it down again: what is refused is leaving https, not a hop that changes scheme.

**Why.** Every hop re-sends the whole request, headers and body alike, so a chain that lost TLS would
put on the wire in the clear what the hop before it carried under TLS: this program's credential and
the conversation on its own connection, and on a `fetch_url` call a page a person approved after
reading `https` in the prompt. Checking a hop's host and not its transport passes a downgrade,
because the host is the one that was approved, which leaves an endpoint able to turn its own traffic
into plaintext and hand a third party what only it had.

`verified-by: bravebot_net::lib::a_redirect_may_not_take_an_https_chain_into_cleartext`

<a id="NET-10"></a>
### NET-10: a stream from this machine may take as long as it takes

A request that asks is waited on without the bounds [NET-5](#NET-5) sets from the moment it is sent:
not on its start, its length, or the gaps in it. The ask is honoured only on a stream whose caller
passed a way to stop it, and only where the URL the caller named is on this machine, meaning
`localhost` or a loopback address, and no proxy carries it. Resolving and connecting keep their
bounds, and so does every hop past a redirect. The chat client asks on every streamed reply and on
nothing else, so a chat request that nothing can stop keeps its bounds.

**Why.** Every bound on a reply is there to tell a slow answer from a connection that died without
saying so, and a connection to this machine does not die that way: when the server goes, the socket
says it has. A local model can be silent for a long time. Ollama 0.33, asked for a tool call by a
model writing an image as SVG, sent nothing at all, not even its headers, for 540 seconds, and then
sent the whole call at once. Cut at the gap bound, the turn failed with the call half written. The
bounds a model on this machine would need are those of the slowest machine it runs on, and no one
number is that.

A redirect is named by a server, and how long its target is waited on is not a server's to
lengthen. A proxy is another machine, so a request through one is another machine's request. With
no bound, the only end to a wait on a server that took the request and hung is somebody stopping
it, so a request nobody can stop is not waited on this way. A whole reply is always one of those,
because its body is read to the end and a stop pressed meanwhile is not acted on.

`verified-by: bravebot_net::egress::a_stream_from_this_machine_that_asks_is_waited_on_through_any_silence`
`verified-by: bravebot_net::egress::a_redirect_from_this_machine_keeps_the_bounds`
`verified-by: bravebot_net::egress::a_wait_that_nobody_can_stop_keeps_the_bounds`
`verified-by: bravebot_net::lib::only_this_machine_is_this_machine`
`verified-by: bravebot_net::lib::a_request_through_a_proxy_keeps_its_bounds_when_it_asks_to_be_patient`
`verified-by: bravebot_aichat::client::a_model_on_this_machine_that_goes_quiet_while_it_writes_is_waited_for`
`verified-by: bravebot_aichat::client::a_quiet_local_model_is_not_waited_on_without_bound_by_a_client_nobody_can_stop`

<a id="NET-11"></a>
### NET-11: a client certificate is presented when one is named, and a request is refused when it cannot be

`BRAVEBOT_CLIENT_CERT` names a file holding a certificate (with its chain, where there is one) and
`BRAVEBOT_CLIENT_KEY` a file holding its private key, unencrypted or encrypted as PKCS#8
(`BEGIN ENCRYPTED PRIVATE KEY`), both in the environment and read with the other transport settings.
An encrypted key is opened with the passphrase in `BRAVEBOT_CLIENT_KEY_PASSPHRASE`.

Where the environment names neither path, a settings file may: all three names in the `env` block of
the person's own layers ([BACKEND-33](backends.md#BACKEND-33)), the user's settings file and the file
the command line named, wherever it sits. A project or local file states none of the three. The pair
comes whole from one place, as the roots and the proxy do ([NET-7](#NET-7), [NET-8](#NET-8)): an
exported `BRAVEBOT_CLIENT_CERT` or `BRAVEBOT_CLIENT_KEY` means the file's three names are not
consulted at all, so a file's key is never paired with an environment-named certificate, or the
reverse. This is read once, when settings are applied to the process, ahead of the first connection,
the same moment the roots and the proxy are (NET-7, NET-8); the other trigger that reads the pair
again is a connection-level failure on the request's first hop, below. The passphrase is held to a
further rule than the layer restriction above: once stated, its value is in no `Debug` text, no
`doctor` line, no trace and no error.

The pair is presented only on a request marked `Request::with_client_certificate`, which the requests
to a model provider or its gateway are, and only to the socket (scheme, host and port) of that
request's own URL. A redirect to another socket is sent on an agent that holds no certificate. The
comparison is the one that decides which headers a hop carries (`Request::socket_headers` and
`authorization`, in `send`): a URL with no socket, on either side, is never on the request's socket,
so neither the pair nor those headers are sent to it. A
client that is not marked presents none, so the ChatGPT and xAI sign-in clients of `bravebot-skus`
and every other request go out without it. A server that asks for a certificate during the handshake
on the request's own socket is given this one.

Naming one file without the other, a file that cannot be read, one holding no certificate or no key,
an encrypted key with no passphrase or with one that does not open it, a key in OpenSSL's legacy
encrypted form (`Proc-Type: 4,ENCRYPTED`), which is refused with advice to convert it with `openssl
pkcs8 -topk8`, and a key that is not the one that belongs to the certificate are each a problem
reported by path, every one of them rather than the first. While there is one, every TLS handshake
is refused, as it is when [NET-7](#NET-7) leaves nothing trusted, instead of the request going to a
server that would have been given the certificate without it. The pair is checked against itself
when it is read, by asking the TLS library whether the key signs for the certificate, so a pair that
disagree is refused by the key's path and does not panic. `doctor` ([CLI-7](cli.md#CLI-7)) names the
two paths and says they loaded, says whether a passphrase was given (never its value), or names each
path that did not load and why, and ends on a configuration error. It never prints the key. Where
the environment named neither path and a settings file named both, `doctor` also names that file, on
the same terms it names the file a root or a proxy came from (NET-7, NET-8).

After a connection-level failure on the first hop of a request that presents the certificate
([NET-6](#NET-6)), the egress reads both files again together and loads them as one pair. It sends
the request once more only when that pair differs from the one in use, so a certificate rotated under
a running process is picked up without a restart. A reading that cannot be used keeps the pair in
use, and the diagnostic log says which of the two files, by role (`certificate` or `key`) and never by
path or contents, could not be used. This is the second of the two moments the pair is read: the
first is when settings are applied, above, and this one does not wait for that to happen again.

**Why.** A gateway or proxy that requires mutual TLS fails at the handshake with nothing to say
which end refused, and a program that had no way to name a certificate cannot be used behind one.
Refusing rather than connecting without it is the same bargain NET-7 makes for a named authority: a
setting that fails open is one whose failure looks like the server's.

The certificate identifies this machine to the host a person configured it for. Offering it to a
host reached through a redirect, or to a service that was never configured to ask for it, tells that
host who is calling, so the pair follows the request's own socket and nothing else.

The key and the passphrase are secrets for the reason a proxy credential is under [NET-8](#NET-8):
the report exists to be pasted into an issue, so it holds the paths, the fact that they loaded and
whether a passphrase was given.

`verified-by: bravebot_net::lib::a_client_certificate_is_presented_to_a_server_that_requires_one`
`verified-by: bravebot_net::lib::a_client_certificate_is_not_sent_on_a_request_that_does_not_ask_for_it`
`verified-by: bravebot_net::lib::a_client_certificate_is_not_sent_to_another_socket_on_a_redirect`
`verified-by: bravebot_net::lib::a_changed_pair_is_sent_once_more_after_a_refused_handshake`
`verified-by: bravebot_net::lib::an_unchanged_pair_is_not_sent_again`
`verified-by: bravebot_net::lib::a_half_written_rotation_keeps_the_pair_in_use_and_is_not_sent_again`
`verified-by: bravebot_net::lib::a_mismatched_pair_is_refused_with_the_key_path_and_presents_nothing`
`verified-by: bravebot_net::transport::a_debug_print_of_the_transport_says_a_passphrase_was_given_and_not_what_it_was`
`verified-by: bravebot_net::transport::a_certificate_and_key_that_agree_are_what_a_client_presents`
`verified-by: bravebot_net::transport::naming_no_client_certificate_presents_none`
`verified-by: bravebot_net::transport::a_key_that_does_not_belong_to_the_certificate_is_refused_with_its_path`
`verified-by: bravebot_net::transport::a_certificate_file_that_cannot_be_read_is_refused_with_its_path`
`verified-by: bravebot_net::transport::every_client_file_that_cannot_be_used_is_reported`
`verified-by: bravebot_net::transport::a_certificate_named_without_a_key_is_refused_and_so_is_a_key_without_a_certificate`
`verified-by: bravebot_net::transport::an_encrypted_key_with_no_passphrase_is_refused_naming_the_variable`
`verified-by: bravebot_net::transport::a_wrong_passphrase_is_refused_without_repeating_it`
`verified-by: bravebot_net::transport::the_right_passphrase_opens_an_encrypted_key_and_the_pair_is_presented`
`verified-by: bravebot_net::transport::a_decrypted_key_that_does_not_belong_to_the_certificate_is_refused`
`verified-by: bravebot_net::transport::a_legacy_openssl_encrypted_key_is_reported_as_encrypted_and_named_by_path`
`verified-by: bravebot_net::transport::a_debug_print_of_the_transport_holds_the_paths_and_none_of_the_key`
`verified-by: bravebot_cli::doctor::the_network_section_names_a_client_certificate_that_loaded_and_never_its_key`
`verified-by: bravebot_cli::doctor::the_network_section_names_each_client_file_that_cannot_be_used`
`verified-by: bravebot_cli::doctor::the_network_section_says_whether_a_passphrase_was_given_and_never_its_value`
`verified-by: bravebot_cli::doctor::the_network_section_tells_the_reasons_a_client_key_cannot_be_used_apart`
`verified-by: bravebot_net::transport::a_settings_file_cannot_state_the_client_pair_or_its_passphrase`
`verified-by: bravebot_net::transport::a_settings_file_states_the_client_pair_and_its_passphrase`
`verified-by: bravebot_net::transport::the_client_channel_hands_over_the_three_names_and_nothing_else`
`verified-by: bravebot_config::settings::the_client_certificate_names_are_person_only`
`verified-by: bravebot_config::settings::a_checkouts_file_never_wins_a_client_certificate_name`
`verified-by: bravebot_agent::transport::the_settings_and_the_transport_name_the_same_client_certificate_variables`
`verified-by: bravebot_agent::transport::a_client_certificate_in_the_persons_file_reaches_the_transport_and_a_checkouts_does_not`
`verified-by: bravebot_cli::running::doctor_names_the_settings_file_that_states_a_client_certificate_and_ignores_a_checkouts`

<a id="NET-12"></a>
### NET-12: a request may ask for the whole body of a refusal, and nothing here reads it

A request that asks (`Request::reading_a_refusal`) is answered a non-success status with the body as well,
where the body is no longer than 16 KiB: all of it, labelled as the call labels its replies, in the failure
beside the status and the wait the server asked for. A longer body is not handed over cut, since half of it
would be read as if it were whole, and neither is one that could not be read because the connection broke or
went quiet past [NET-5](#NET-5)'s gap. The failure is then the status alone. A request that does not ask is
answered a non-success status with no body, and a success is answered the same whatever the request asked.

The body is read with the reply, under the bounds of NET-5. A body that goes quiet is given up on at the gap.
Where the request is made with a way to stop it, the read is on the thread a stop abandons, so the caller is
answered at once. A read that fails is written to the diagnostic log as the body failing, beside the status
that is the failure, unless the request was stopped.

This crate does not look at the body. What decides anything from it is the caller, which compares one field
of it with a list of its own, as [CHATGPT-8](chatgpt-sign-in.md#CHATGPT-8) does, and no text made from the
failure (its words, its debug form, the diagnostic log) holds any of it. Only the body of the URL the caller
asked for is handed over. A refusal after a redirect is reported against the URL that was asked for, as
[NET-2](#NET-2) says of a status, and carries no body, so a server's redirect cannot speak for the host the
caller asked. A request that waits on its reply without bound (`Request::patient_on_this_machine`) is handed
none either, since a stop would leave the read blocked with no bound to end it.

**Why.** The status alone cannot say whether asking again will help. A service may refuse a request with
the same 401 for a token that a replacement fixes and for an account that no token reaches, and writes
which in the body. The body is untrusted bytes, so it is handed back under the label the request's call
gave, like any other body, and the one place that reads it states its comparison. It is a request's
choice because a caller that decides nothing from the body has no use for a read of up to 16 KiB on every
failed request.

`verified-by: bravebot_net::egress::a_request_that_asks_is_handed_a_refusals_body_and_one_that_does_not_is_told_the_status_alone`
`verified-by: bravebot_net::egress::a_streamed_request_that_asks_is_handed_a_refusals_body`
`verified-by: bravebot_net::egress::a_refusals_body_is_handed_over_whole_up_to_the_cap_and_not_at_all_past_it`
`verified-by: bravebot_net::egress::a_success_is_not_changed_by_asking_for_a_refusals_body`
`verified-by: bravebot_net::egress::a_refusal_whose_body_stops_partway_is_the_status_alone`
`verified-by: bravebot_net::egress::a_refusal_whose_body_goes_quiet_is_the_status_alone_after_the_gap_bound`
`verified-by: bravebot_net::egress::a_stop_while_a_refusals_body_is_awaited_is_acted_on`
`verified-by: bravebot_net::egress::a_refusal_whose_body_fails_while_it_is_read_is_written_to_the_diagnostic_log`
`verified-by: bravebot_net::egress::a_refusal_after_a_redirect_carries_no_body_and_names_the_url_that_was_asked_for`
`verified-by: bravebot_net::egress::a_request_that_waits_without_bound_is_not_handed_a_refusals_body`
`verified-by: bravebot_net::lib::a_refusals_body_is_in_no_text_made_from_the_failure`
`verified-by: bravebot_net::egress::a_key_the_service_repeats_in_a_refusals_body_is_in_no_failure_text_event_or_log_line`

<a id="NET-13"></a>
### NET-13: a plain ws connection stays on this machine, whatever the name resolves to and whatever proxy is set

A plain `ws` connection is permitted only where the host is loopback by name or by literal address, and a name is
not enough: every address the host resolves to has to be loopback as well, with an IPv4 address carried
in an IPv6 one judged as the IPv4 address it carries. One address that is not loopback refuses the
connection, wherever it sits in the list, and no connection is attempted to any of them. A plain `ws`
connection is dialed directly and never through a proxy, whatever `NO_PROXY` holds, empty included,
because a proxy would be sent a cleartext request meant to stay here. A `wss://` connection keeps the
proxy of [NET-8](#NET-8) and is not held to the resolved-address rule.

The request that mints the voice secret carries the long-lived API key, and for a plain `ws` endpoint it
is a plain `http://` request, so it is held to the same rule. `Egress::direct_loopback` makes it: the
request is sent direct and never through a proxy, whatever the environment or a settings file names
and whatever `NO_PROXY` holds, empty included, and the host is resolved by this crate and refused
before any connection unless every address it resolves to is loopback, a host written as an address
included. That refusal is the same one a plain `ws` dial makes, and the key is not written. A mint
request to an `https://` endpoint, which a `wss://` endpoint uses, keeps the proxy of
[NET-8](#NET-8) and is not held to the rule.

`NO_PROXY` entries are read as `*` (every host), a CIDR block such as `10.0.0.0/8` or `fd00::/8` (every
IP literal in it of the same family), or a host name, with a leading `*` or `.` dropped and any port
ignored, matching the name and its subdomains. A block that does not parse matches nothing.

`WebSocket::accept_loopback`, the stand-in server the voice tests connect to, and the check it makes of
its peer exist only in this crate's tests and in a build that turns on the `test-server` feature. Only a
dev-dependency of another crate does, so a build that ships cannot accept a WebSocket connection.

`verified-by: bravebot_net::websocket::a_ws_host_that_resolves_off_loopback_is_refused_without_connecting`
`verified-by: bravebot_net::websocket::a_ws_host_that_resolves_partly_off_loopback_is_refused_whole`
`verified-by: bravebot_net::websocket::resolved_loopback_addresses_are_accepted_in_every_spelling`
`verified-by: bravebot_net::websocket::a_ws_target_that_resolves_off_loopback_is_refused_on_the_connection_path`
`verified-by: bravebot_net::websocket::a_wss_host_may_resolve_off_loopback`
`verified-by: bravebot_net::websocket::a_ws_connection_never_uses_a_proxy`
`verified-by: bravebot_net::websocket::a_wss_connection_still_uses_the_configured_proxy`
`verified-by: bravebot_net::websocket::the_stand_in_server_is_compiled_only_for_tests_and_the_test_server_feature`
`verified-by: bravebot_net::transport::no_proxy_matches_wildcard_domains_and_cidr_blocks`
`verified-by: bravebot_net::lib::a_direct_loopback_request_goes_to_its_host_and_never_to_a_proxy`
`verified-by: bravebot_net::lib::a_direct_loopback_request_to_a_host_off_loopback_is_refused_before_a_connection`
`verified-by: bravebot_net::lib::a_direct_loopback_request_reaches_a_name_that_resolves_to_loopback`
`verified-by: bravebot_voice::voice_proxy::a_ws_voice_connection_sends_nothing_to_a_configured_proxy`

<a id="NET-14"></a>
### NET-14: the voice connection is made under the session's rules and recorded in the session's trace

`OpenAiRealtime::connect` takes the session's `Permissions` and the session's trace sink, and builds no
policy or sink of its own. A `deny` rule for `WebFetch` that covers the host of the endpoint refuses
the connection before the secret is requested and before any socket is opened, for the request that
mints the secret and for the realtime socket alike. An `ask` rule that covers the host refuses it the
same way, because the connection is made on a thread that cannot put a question to a person: the
refusal names the host and says an ask rule covers it, and it is recorded as a fetch that was not
approved. A rule that allows the host, or an `ask` rule for another host, changes nothing.
`Policy::before_network` leaves a `WebFetch` rule out of
a program's own request, so the connection asks `Policy::before_fetch_rules` for both addresses as well.
Each gate decision, the connection's host included, goes to the sink the caller gave, so a person reading
the trace sees where the voice session connected. The terminal interface hands the connection the rules
the session answers under and a sink that the session reads back into its trail. The rules are those the
session held when the person started voice, and a change to them after that is not seen by a connection
that is already made.

The permission mode, the hooks and the capability set of the session are not consulted. That is
recorded under Known costs.

`verified-by: bravebot_voice::realtime_e2e::a_session_that_denies_web_fetch_refuses_the_voice_connection_before_anything_is_dialed`
`verified-by: bravebot_voice::realtime_e2e::a_session_with_an_ask_rule_for_the_host_refuses_the_voice_connection_before_anything_is_dialed`
`verified-by: bravebot_voice::realtime_e2e::an_allow_rule_for_the_host_and_an_ask_rule_for_another_host_leave_the_connection_made`
`verified-by: bravebot_voice::realtime_e2e::the_voice_connection_is_recorded_in_the_sessions_trace_with_its_host`
`verified-by: bravebot_tui::state::voice::a_voice_connection_gets_the_sessions_rules_and_writes_to_the_sessions_trail`

<a id="NET-15"></a>
### NET-15: a voice connection that ends says why, answers a close, is kept alive, and is reopened where a new one may succeed

A close frame the server sends is read for its status code and reason (RFC 6455 section 7.4). The reason is
cut to 123 bytes and has control characters removed, so a server cannot move the cursor or set colours on
the terminal that shows it. The frame is answered with the code it carried, and the socket is closed. A
connection that ends with no close frame is a different outcome from a close frame and is reported as one:
the person is told the connection ended with no close message, and is not told the server closed it.

The session reports why it ended as an error before it stops, for every ending but the person's own stop:
the close code and reason, a network failure, a server that stopped answering, or a session that reached
its time limit. The words are the program's, built from the code and the cut reason and from nothing else
the server sent.

The writer sends a keepalive ping once nothing has been read for 15 seconds, and treats a ping that
nothing has followed for 10 seconds as a server that is gone. Any frame read counts as a sign of life, not
only the pong, so a server that is sending audio is never pinged. This ends a connection to a silent peer
sooner than the 15 second mid-frame deadline, which is the only other thing that notices one.

A connection that ended for a reason a new one may fix is reopened: a network failure, a drop, a silent
server, a session that reached its time limit, and a close with a code that is not one of 1002, 1003, 1007,
1008, 1009, 1010, 1015 or 3000 to 4999. Those codes say the request was wrong or is refused, so another
connection would be refused the same way, and the session stops with the code shown. A frame the server
sends that RFC 6455 does not allow ([NET-16](#NET-16)) is a protocol error and is not reopened for the same
reason: the session stops with the cause shown. Each attempt waits
1, 2, 4 and 8 seconds, and a stop typed while waiting ends the session at once and makes no further attempt.
The attempts are counted again once a connection has stayed up for 30 seconds, so a server that accepts a
connection and closes it at once is tried a bounded number of times. The new connection is a new mint request
and a new upgrade, under the same rules as the first ([NET-14](#NET-14)).

What the person and the voice model said is sent into the new session as conversation items: the last 40
lines, each cut to 4000 characters, as the voice model's own transcripts of the person and of itself. The
lines the person typed and the session sent ([CMD-40](commands.md#CMD-40)) are among them, as the
person's. A
delegated task's result is not among them, because it passed the release gate once, to the session it was
sent to, and a replay is not a release. A task the voice model handed over before the connection ended is
not answered into the new session, whose model never made the call: the person is told that the result was
not spoken. That holds for a result the session had already taken from its command queue and was holding
until no response was being generated, as for one still in the queue. An answer to a `cancel_task` call of the
lost session is not sent to the new one either, for the same reason: the new session never made the call. The
flag that the person is speaking is cleared on reconnect, since the speech-stopped event of the lost connection
never arrives and a stale flag would hold every status sentence on the new one. The replay asks for no reply, so the
new session does not speak before the person does.

`verified-by: bravebot_net::websocket::a_close_frame_reaches_the_caller_with_its_code_and_reason`
`verified-by: bravebot_net::websocket::the_end_of_the_connection_with_no_close_frame_is_not_a_close_frame`
`verified-by: bravebot_net::websocket::a_close_frame_is_echoed_with_its_status_code`
`verified-by: bravebot_net::websocket::a_close_payload_is_read_without_trusting_its_length_or_characters`
`verified-by: bravebot_net::websocket::a_silent_connection_is_pinged_and_a_recently_heard_one_is_not`
`verified-by: bravebot_net::websocket::an_unanswered_ping_is_a_keepalive_timeout_once_the_timeout_has_passed`
`verified-by: bravebot_net::websocket::a_peer_that_answers_pings_is_never_timed_out`
`verified-by: bravebot_voice::openai::a_server_that_answers_no_ping_is_reported_unresponsive`
`verified-by: bravebot_voice::openai::the_session_expired_error_is_its_own_error_and_other_codes_are_not`
`verified-by: bravebot_voice::openai::a_replay_is_one_message_item_per_line_and_asks_for_no_reply`
`verified-by: bravebot_voice::session::a_server_close_with_a_refusing_code_is_shown_with_its_code_and_is_not_retried`
`verified-by: bravebot_voice::session::a_dropped_connection_is_reopened_and_the_conversation_is_replayed_into_it`
`verified-by: bravebot_voice::session::a_task_result_for_a_replaced_session_is_not_sent_to_the_new_one`
`verified-by: bravebot_voice::session::a_task_result_held_back_by_a_response_is_not_sent_to_the_replacement_session`
`verified-by: bravebot_voice::session::an_answer_to_a_cancel_call_of_a_replaced_session_is_not_sent_to_the_new_one`
`verified-by: bravebot_voice::session::a_status_sentence_is_said_on_a_new_connection_after_a_drop_mid_speech`
`verified-by: bravebot_voice::heard::answers_held_for_a_replaced_session_are_dropped_and_task_results_counted`
`verified-by: bravebot_voice::session::a_session_that_cannot_reconnect_gives_up_after_its_attempts_and_says_so`
`verified-by: bravebot_voice::session::a_stop_while_waiting_to_reconnect_ends_the_session_without_another_attempt`
`verified-by: bravebot_voice::session::the_attempt_count_starts_again_after_a_connection_stays_up`
`verified-by: bravebot_voice::session::a_connection_that_drops_at_once_each_time_is_still_limited`
`verified-by: bravebot_voice::session::only_closes_that_a_new_connection_may_fix_are_recoverable`
`verified-by: bravebot_voice::realtime_e2e::a_frame_the_protocol_does_not_allow_ends_the_session_with_its_cause_and_is_not_reopened`
`verified-by: bravebot_voice::realtime_e2e::a_server_close_is_shown_with_its_code_and_reason_and_is_answered`
`verified-by: bravebot_voice::realtime_e2e::an_abrupt_tcp_close_is_shown_as_a_drop_and_not_as_a_server_close`
`verified-by: bravebot_voice::realtime_e2e::a_dropped_voice_connection_is_reopened_and_the_conversation_is_sent_into_the_new_session`

<a id="NET-16"></a>
### NET-16: a frame that RFC 6455 does not allow ends the connection

A WebSocket frame is refused, and the connection closed with an error that names the cause, when it
sets any of the three reserved bits (no extension is negotiated), when it uses an opcode that RFC 6455
reserves (3 to 7 and 11 to 15, [section 5.2](https://www.rfc-editor.org/rfc/rfc6455#section-5.2)),
when a client reads a frame the
server masked, when the stand-in server reads a frame a client did not mask
([RFC 6455 section 5.1](https://www.rfc-editor.org/rfc/rfc6455#section-5.1)), when a control frame is
fragmented, or when a control frame states a payload longer than 125 bytes. These are decided from the
two header bytes, so the length such a frame states is never read, allocated or waited for. A text or
binary frame that begins while a fragmented message is open, and a continuation frame with no message
open, are refused the same way. The stand-in server keeps reading the masked frames a client sends.

The refusal is `WsError::Protocol`, a variant of its own and not `WsError::Io`, with the text
`WebSocket protocol error: <cause>`. The voice connection reads it as `VoiceError::Protocol`, which is
not recoverable ([NET-15](#NET-15)): a new connection to the same server would be refused the same
way, so the session ends with the cause shown and is not reopened. Any other read failure is a
network error and is reopened. The voice reader chooses by the variant and never by the error text.

A message is held to 4 MiB (`MAX_MESSAGE_BYTES`) by default, below the 16 MiB (`MAX_FRAME_BYTES`) hard
limit of one frame. `WebSocket::set_max_message_bytes` sets the cap for one connection and lowers any
value above 16 MiB to 16 MiB. A text or binary frame whose stated length would take the message past
the cap, counting the fragments already held, is refused from its header, before any of its payload
is allocated or read, and a fragment is appended only after the sum is checked, both with
`bravebot_core::paging::within`. A message of exactly the cap is read. A payload is read in pieces of
at most 64 KiB, so a frame that states 15 MiB and sends nothing allocates one piece. The voice
connection uses the default.

The HTTP head of the handshake is read a byte at a time, never past `\r\n\r\n`, within one deadline
for the whole head, `HANDSHAKE_HEAD_DEADLINE` (15 seconds, the same as `MID_FRAME_DEADLINE` and
`WRITE_DEADLINE`, since no handshake constant existed), started at the first read and checked after
each. The socket's read timeout restarts at every byte, so a peer that sends a byte inside it would
otherwise hold the handshake until 32 KiB had arrived. A head that is not complete at the deadline
is refused with an error that says so. For a `wss://` target the whole client handshake has one more
bound, `HANDSHAKE_DEADLINE` (15 seconds), that covers the TLS handshake, the upgrade request and the
head of the answer. It is enforced on the socket: a timer thread shuts the connection down at the
deadline, because a TLS read keeps reading until a record is whole and the socket's read timeout
restarts at each read, so a peer that sends a byte now and then would never let control reach a
check between reads. The refusal says the handshake was not complete within the deadline. A handshake
that finishes first is not cut off. The client, the proxy's answer to CONNECT and the stand-in
server's `accept_loopback` all read a head with `read_http_head`. A 101 answer is accepted only
with the right `Sec-WebSocket-Accept`, `Upgrade: websocket` and a `Connection` header that lists
`upgrade` ([RFC 6455 section 4.1](https://www.rfc-editor.org/rfc/rfc6455#section-4.1)). Header
names, the `Upgrade` value and the `Connection` tokens are compared without case, and `Connection`
is a comma separated list.

**Why.** A peer that sends a frame no conforming peer sends has left the byte stream in a state the
reader cannot interpret, and the length it states comes from outside. Reading on would give it a
chosen allocation or a wait, and joining the frames into a message would pass off what is not one.

`verified-by: bravebot_net::websocket::a_frame_the_peer_may_not_send_is_refused_from_its_header`
`verified-by: bravebot_net::websocket::a_frame_sequence_that_breaks_the_protocol_ends_the_session_and_closes_the_socket`
`verified-by: bravebot_net::websocket::a_protocol_violation_is_its_own_error_and_reads_as_before`
`verified-by: bravebot_net::websocket::a_wss_peer_that_dribbles_a_tls_record_is_cut_off_at_the_handshake_deadline`
`verified-by: bravebot_net::websocket::a_handshake_that_finishes_in_time_leaves_the_socket_open`
`verified-by: bravebot_voice::realtime_e2e::a_frame_the_protocol_does_not_allow_ends_the_session_with_its_cause_and_is_not_reopened`
`verified-by: bravebot_net::websocket::a_fragmented_message_with_a_ping_between_its_fragments_is_read_whole`
`verified-by: bravebot_net::websocket::a_binary_message_in_three_fragments_is_joined_with_a_ping_between_them_answered`
`verified-by: bravebot_net::websocket::a_character_split_across_text_fragments_is_decoded_after_the_fragments_are_joined`
`verified-by: bravebot_net::websocket::a_wss_connection_to_a_tls_server_it_trusts_carries_frames_both_ways`
`verified-by: bravebot_net::websocket::a_wss_connection_to_a_certificate_it_does_not_trust_is_refused_before_the_upgrade`
`verified-by: bravebot_net::websocket::the_stand_in_server_reads_a_masked_client_frame_and_refuses_an_unmasked_one`
`verified-by: bravebot_net::websocket::a_frame_that_states_more_than_the_message_may_hold_is_refused_before_its_payload_is_read`
`verified-by: bravebot_net::websocket::fragments_whose_sum_is_over_the_message_cap_are_refused_at_the_one_that_crosses_it`
`verified-by: bravebot_net::websocket::a_message_of_exactly_the_cap_is_read`
`verified-by: bravebot_net::websocket::the_message_cap_setter_is_clamped_to_the_frame_limit`
`verified-by: bravebot_net::websocket::a_payload_is_read_in_pieces_that_grow_with_what_arrived`
`verified-by: bravebot_net::websocket::a_head_that_dribbles_in_past_the_deadline_is_refused_and_one_in_time_is_read_to_its_end`
`verified-by: bravebot_net::websocket::a_101_without_upgrade_websocket_and_connection_upgrade_is_refused`
`verified-by: bravebot_net::websocket::the_client_refuses_an_upgrade_answered_without_a_connection_header`

## Known costs

- **A voice connection is not asked about, and the session's mode, hooks and capabilities do not reach
  it** ([NET-14](#NET-14)). The person starts voice with `/voice on` or F7, and the connection is made on
  a thread, so no question can be put to them there: a `deny` rule and an `ask` rule both refuse it, and
  nothing offers to approve it once. A person who wants voice on a host an `ask` rule covers has to
  change the rule. The permission mode (plan, accepting edits, auto and the rest) governs a fetch the
  model chose, and this connection is not the model's, so no mode applies to it. A hook is bound to a
  moment in [HOOK-2](hooks.md#HOOK-2), none of which is a connection started by a person, so no hook
  fires for it. The capability set is the model session's and the terminal interface does not hold it
  where voice starts, so the connection is made with `WebFetch` and does not check that the session
  holds it. A session that withholds `WebFetch` from the model still lets the person start voice. Each
  of these is a change to what voice starts from, and none is built.

- **A refusal's body is read before its failure is returned** ([NET-12](#NET-12)). A server that sends the
  headers of a refusal and then goes quiet holds the failure for [NET-5](#NET-5)'s gap, two minutes by
  default, and a token replacement or a backoff waits behind it. A stop ends the wait where the request was
  made with a way to stop it, and a request made without one waits it out.
- **`bravebot-net` is not the only crate that opens a socket.** `bravebot-skus` builds HTTP clients
  of its own: one for each of the ChatGPT and xAI sign-ins. That traffic carries an authorization
  code, a device code and tokens, never workspace content or model output, so no labelled value
  escapes the gate. NET-1 is about everything carrying labelled
  content. A second egress in this process that ever carried content would be a violation. Its
  clients are its own; its transport is not. The ChatGPT and xAI sign-ins and the renewal of an
  access token are handed the transport configuration this module resolved, by a caller that
  depends on both crates, so NET-7 and NET-8 hold of them too and a machine whose authority
  or route off it is stated in the environment reaches each service on the terms it reaches
  everything else. They present no client certificate ([NET-11](#NET-11)). What stays separate is the
  policy gate, which those clients have nothing to put
  to, and the redirect loop, so NET-9 does not reach them either. Neither follows a redirect. A
  redirect in answer to a ChatGPT request that carries an authorization code, a verifier or a token
  is a failure, and nothing is sent to the address it names
  ([CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2)). The xAI client follows none either, for a request
  that carries a device code or a refresh token ([XAI-1](xai-sign-in.md#XAI-1)).

  This bullet is the register, and it is read rather than only written: `make check-security` takes
  the crates it names out of it and fails on any manifest under `crates/` that declares a network
  client and is not one of them. So a third client is a red build rather than a paragraph in the
  gate crate assuring a reviewer that it cannot exist, which is what it used to be.

- **A ChatGPT sign-in reaches OpenAI's hosts, each a constant of the source, and
  [CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2) names them.** This spec holds no copy of the addresses. What
  this layer does differs by request. The browser is opened at the authorization page by the sign-in
  command, and this process makes no request to that page. The code exchange, the fetch of the key set
  and the renewal of an access token are made by the `bravebot-skus` clients above, over the shared
  transport, with no redirect followed. A turn's request and the listing of the account's models go
  through the one way out of NET-1 as any model request does, and each refuses redirects
  ([NET-2](#NET-2)) and is handed the body of a refusal ([NET-12](#NET-12)). Which destination takes
  which credential is [CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2)'s, and so is the seam by which a
  debug build with the `test-hosts` feature sends the flow to a stand-in, which a build that ships
  cannot.

- **An xAI sign-in reaches xAI's hosts, each a constant of the source, and [XAI-1](xai-sign-in.md#XAI-1)
  names them.** The code request, the poll and the renewal of an access token are made by the
  `bravebot-skus` clients above, over the shared transport, with no redirect followed. A turn's request
  and the listing of the account's models go through the one way out of NET-1 as any model request does,
  and each refuses redirects ([NET-2](#NET-2)): the request carries the access token and a conversation,
  and a person did not choose the host. Neither asks for the body of a refusal, so none of it is read
  ([XAI-18](xai-sign-in.md#XAI-18)). Which destination takes which token is
  [XAI-1](xai-sign-in.md#XAI-1)'s and [XAI-16](xai-sign-in.md#XAI-16)'s, and so is the seam by which a debug
  build with the `test-hosts` feature sends the flow to a stand-in, which a build that ships cannot.

- **The machine's own trust store is not read.** `SSL_CERT_FILE` and `SSL_CERT_DIR` are, so on a
  machine where neither is set an authority installed into the platform store is invisible here.
  Consulting that store takes a dependency reaching a different system library on each platform,
  and the cross-builds that produce the released binaries compile for platforms they are not
  running on. What the variables cost instead is a line in a shell profile, which is what every
  other client on such a machine already asks for, and `doctor` names them so that the remedy is in
  the report rather than in this document.

- **A certificate directory is read whole, rather than by the links OpenSSL follows.** OpenSSL
  consults `<subject hash>.<n>` in a `CApath` and ignores everything else, so a file left behind
  after its link was removed is no longer trusted there and is still trusted here. Following the
  links means computing a subject hash, which means parsing X.509, which this crate does not do and
  should not start doing to read a directory. Reading every file is what the Rust clients that read
  these variables do.

- **A program this agent starts makes its own requests, and they do not come through here.** `run`
  ([tools/run.md](tools/run.md)) executes programs, and a line the user typed in shell mode
  ([shell-mode.md](shell-mode.md)) goes to a real shell with nothing asked first, so an approved
  `curl`, `git push` or package install reaches the network without passing this gate. Unlike
  `bravebot-skus`, this path can carry the user's own data: a program reads what its profile reaches
  (everything the account can on Windows), so it can read a file in the session and send it. Nothing routes or inspects those
  requests, and the host rules a `fetch_url` call is held to do not reach them. What stands in front
  of the path is the prompt that asks before a program runs and a `Bash` deny rule
  ([permissions.md](permissions.md)), both of which refuse a command rather than govern its traffic.
  Operating-system confinement can govern traffic. A program somebody asked for is confined by
  [sandboxing.md](sandboxing.md) ([SANDBOX-17](sandboxing.md#SANDBOX-17)) as a bound on the paths it
  may reach and not on its egress, because a profile cannot tell an approved `git push` from an
  exfiltration, so this cost stands either way.

- **Within https, a hop on this program's own connection may go to any host.** Every hop re-sends the
  whole request, which on those connections means the `authorization` header the aichat and gateway
  backends carry (`x-goog-api-key` for a Google Vertex service), the `authorization` and `x-amz-security-token` pair a Bedrock request is signed
  with, which goes to the host the person's own `amazon-bedrock` entry states in place of the regional
  one where it states one ([BACKEND-78](backends.md#BACKEND-78)), the `mcp-session-id` an HTTP MCP server issued, and a body holding the conversation. A Bedrock request sent with `AWS_BEARER_TOKEN_BEDROCK` is not among them: it carries `Authorization: Bearer` and no signature headers, is not redirected, and sends the key to the `endpoint` the person's entry states, or to the regional host where it states none ([BACKEND-77](backends.md#BACKEND-77), [BACKEND-78](backends.md#BACKEND-78)). The
  `api-key` an Azure OpenAI service takes is not among them: an Azure request does not follow a
  redirect, so the key goes to the host the request names ([BACKEND-79](backends.md#BACKEND-79)). The
  `x-api-key` an Anthropic service takes is not among them: it is attached as a socket header, so a
  hop that leaves the endpoint's own scheme, host and port is sent the conversation and not the key. The
  per-hop check there is the capability and nothing more, for the reason NET-2 gives, so an endpoint
  somebody configured can name any https host in a `Location` header and be sent all of it. NET-9
  bounds what a downgrade costs, not where a hop may land. What stands in front of this is that the
  endpoint is one a person chose and already sends every request to; what would bound it is holding
  those chains to a host as well, which is a decision about which hosts a configured endpoint may
  redirect to and is not made here. A request to the serving host of a ChatGPT account or of an xAI
  account is the exception: it carries the access token, and a person did not choose that host, so it
  refuses redirects ([NET-2](#NET-2), [CHATGPT-2](chatgpt-sign-in.md#CHATGPT-2),
  [XAI-16](xai-sign-in.md#XAI-16)).

- **Two pairs of phases share a bound rather than having one each.** The transport gives a phase
  the earliest of its own deadline and those of the phases before it, so a bound tight enough to
  time one phase precisely cuts the phase after it short as well. Each number it is given
  therefore covers every phase it governs: resolving a name is allowed as long as connecting, and
  writing a request body as long as the send and reply bounds together. Both are resolved in
  favour of the later phase, because that is what the clause is for. A slow answer must not be
  read as a dead connection, and timing the phase before it precisely at the price of cutting the
  answer short would be exactly the failure this clause forbids.

- **The bound on a whole reply can be overrun by a second at a time.** The transport ends a reply
  when its deadline passes during a read. A read that begins after the deadline is given one more
  second instead of none, so a reply whose pieces come less than a second apart, and whose deadline
  passes between two reads rather than during one, runs on. A reply streamed by a model is waiting
  on its next piece almost all the time, so its deadline nearly always passes during a read. What
  would close it is checking the deadline between reads here, which is not done.

- **A server on this machine that never answers is waited on until somebody stops it.** A stream
  under [NET-10](#NET-10) has no bound after it is sent, so a local server that took the request and
  then hung holds the turn until a person presses stop, and the thread reading it until the server
  lets go. So does a port on this machine forwarded to another one, a tunnel for instance, whose far
  end went away without the forward noticing. A bound long enough for the slowest local model would
  still be a guess, and one that ran out would cut a working reply, which is the failure the clause
  is there to remove.

- **A request that cannot succeed is sent again when its failure looks like a network that is down.**
  Nothing readable from a failed lookup says whether the name does not exist or the network is not
  up yet, since `std` reports the lookup's own error code as a kind that cannot be matched, and a
  machine without a network can fail a lookup the way it fails one for a name that does not exist.
  So a mistyped host is sent again, after pauses that double from one second to a minute, until
  the window of [BACKEND-55](backends.md#BACKEND-55) has passed, and is then reported. The window
  is five minutes where neither it nor a count is stated, and where only a count is stated the
  count alone decides. A lookup that failed for a cause of its own, a descriptor limit for example,
  is reported as a host that could not be found, and so is a proxy that does not resolve, since
  ureq resolves its host through the same lookup. `NetworkUnreachable` and `HostUnreachable` name
  one route as well as a whole network, and the transport stops at the first address that fails
  other than by being refused, so a name whose first address is IPv6, on a network with no IPv6
  route, fails the same way on each attempt. A request that fails for any of these reasons ends
  when the window does, or when the count does where only a count is stated, with the same failure
  it would have ended with on the first attempt.

- **The pair is checked with the TLS library's own key check, which refuses a kind of key it cannot sign
  with.** Whether the key belongs to the certificate is asked of `CertifiedKey::keys_match`, which
  returns an error and does not panic, so a pair that disagree is refused by the key's path and does not
  end a release build, which aborts on a panic. The same check refuses a key of a kind the signing
  provider does not support, and reports it as a key that does not match the certificate or is a kind
  this build cannot use.

- **The files are read again after any failed connection, and only then.** The failure a handshake
  refusal produces is not told apart from a reset or a timeout, so each of them on the first hop of a
  request that presents the certificate reads both files again. The request is sent once more only if
  the pair differs, so a failure that is not the certificate's costs two file reads. A certificate
  replaced while no request fails is not noticed until one does, and `doctor` reports the pair read
  when the process started. The paths and the passphrase are not asked of the environment or a
  settings file again here: both are already settled, from whichever of the two named them when
  settings were applied, and this reread opens only the two files those paths name.
