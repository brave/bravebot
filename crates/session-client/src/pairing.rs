// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the phone does with the host's keys: the pin check, the phone's certificate, reading an
//! invitation, and pairing.
//!
//! Each is done with the functions the host checks the same things with, from `bravebot-listener`,
//! so the proof, the confirmation code, the certificate's encoding and the key hash are written once.
//! The platform holds the phone's key and its TLS connection: it hands the core the host's
//! certificate to check, a function that signs with the phone's key, and the value both ends take
//! from the connection's TLS session.

use std::fmt;
use std::net::SocketAddr;

use bravebot_listener::identity::{self, KeyHash};
use bravebot_listener::invitation;
use bravebot_listener::pairing::{self, Exporter, Secret};

use crate::error::ClientError;

pub use bravebot_listener::invitation::spoken;
pub use bravebot_listener::pairing::{BEGIN, EXPORTER_CONTEXT, EXPORTER_LABEL, MAX_LABEL};

/// What the pin check found of the certificate the host showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinCheck {
    /// The host's key is the one the phone pinned.
    Matches,
    /// The host showed another key, as a host that restarted with a new key or a program holding
    /// its port does. The platform ends the handshake.
    Differs,
    /// The certificate does not hold a key the phone reads. The platform ends the handshake.
    Unreadable,
}

/// Compare the key in the certificate the host showed with the phone's pin, using the hash the
/// host names its own key by.
pub fn check_pin(certificate: &[u8], pin: &KeyHash) -> PinCheck {
    match identity::public_key_hash(certificate) {
        Some(hash) if &hash == pin => PinCheck::Matches,
        Some(_) => PinCheck::Differs,
        None => PinCheck::Unreadable,
    }
}

/// The phone's self-signed certificate, built around the public point of the key the platform
/// holds, with the encoding the host reads, and signed by `sign`, which signs with that key and
/// returns the ECDSA signature in DER or `None`. The signature is checked against the point, so a
/// platform that signs with another key is told so here and not by a failed handshake.
pub fn phone_certificate(
    public_point: &[u8],
    sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, ClientError> {
    identity::certificate_for(public_point, "bravebot-phone", sign).map_err(|_| {
        ClientError::Unsupported(
            "no certificate could be made: the key is not a P-256 key, or the platform did not sign with it"
                .into(),
        )
    })
}

/// The hash the host names a key by, of the key in `certificate`, such as the phone's own.
pub fn key_hash(certificate: &[u8]) -> Option<KeyHash> {
    identity::public_key_hash(certificate)
}

/// What an invitation names: the host's key, the addresses it listens on, and the secret that
/// proves the phone was shown it.
#[derive(Clone)]
pub struct Invitation {
    pub host: KeyHash,
    pub addresses: Vec<SocketAddr>,
    secret: Secret,
}

impl fmt::Debug for Invitation {
    /// Holds back the secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Invitation {{ host: {}, addresses: {:?} }}",
            identity::hex(&self.host),
            self.addresses
        )
    }
}

/// Read the link the host shows as an invitation. The app takes it only from its own scanner or
/// from text the person types into it.
pub fn read_invitation(link: &str) -> Result<Invitation, ClientError> {
    let read = invitation::parse_link(link)
        .ok_or_else(|| ClientError::Unsupported("that is not an invitation a host shows".into()))?;
    Ok(Invitation {
        host: read.host,
        addresses: read.addresses,
        secret: read.secret,
    })
}

/// What a paired phone keeps: where the host is, the hash its key must have, the label the phone
/// sent, and the platform's name for the phone's key, never the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingRecord {
    pub address: SocketAddr,
    pub pin: KeyHash,
    pub label: Option<String>,
    pub key_alias: String,
}

/// A send kept before its line was written, so its outcome can be looked up after the app
/// restarts: the message id it went out under, the text the person typed, the run of the host and
/// the session it was sent in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSend {
    pub message_id: String,
    pub text: String,
    pub instance: String,
    pub session: String,
}

/// The platform's protected storage for what a paired phone keeps.
pub trait Storage: Send + Sync {
    /// Keep `record` as the phone's pairing, in place of any other.
    fn keep_pairing(&self, record: &PairingRecord) -> Result<(), String>;
    /// The pairing kept, if one is.
    fn pairing(&self) -> Result<Option<PairingRecord>, String>;
    /// Keep `send`, beside any other kept send, in place of one with its message id.
    fn keep_send(&self, send: &KeptSend) -> Result<(), String>;
    /// Drop the kept send with `message_id`, if there is one.
    fn forget_send(&self, message_id: &str) -> Result<(), String>;
    /// Every kept send.
    fn kept_sends(&self) -> Result<Vec<KeptSend>, String>;
}

/// What the phone sends to pair, and what it keeps once paired.
pub struct PairingRequest<'a> {
    pub invitation: &'a Invitation,
    /// The address of the invitation the connection was made to.
    pub address: SocketAddr,
    /// The value the platform took from this connection's TLS session for [`EXPORTER_LABEL`] and
    /// [`EXPORTER_CONTEXT`].
    pub exporter: Exporter,
    /// The certificate the phone showed on this connection, which names the phone's key.
    pub phone_certificate: &'a [u8],
    /// The certificate the host showed on this connection, which must hold the invitation's key.
    pub host_certificate: &'a [u8],
    pub label: Option<&'a str>,
    /// The platform's name for the phone's key, kept with the pairing.
    pub key_alias: &'a str,
}

/// The line that asks to pair, the code the phone shows, and the record it keeps once paired.
pub(crate) struct Prepared {
    pub(crate) params: serde_json::Value,
    pub(crate) code: String,
    pub(crate) record: PairingRecord,
}

/// Check a request to pair and work out what is sent and shown, with the host's own functions.
pub(crate) fn prepare(request: &PairingRequest<'_>) -> Result<Prepared, ClientError> {
    if !request.invitation.addresses.contains(&request.address) {
        return Err(ClientError::Unsupported(
            "the connection is not to an address the invitation names".into(),
        ));
    }
    if request.label.is_some_and(|label| label.len() > MAX_LABEL) {
        return Err(ClientError::Unsupported(format!(
            "a label is at most {MAX_LABEL} bytes"
        )));
    }
    if check_pin(request.host_certificate, &request.invitation.host) != PinCheck::Matches {
        return Err(ClientError::Unsupported(
            "the host on this connection is not the one the invitation names".into(),
        ));
    }
    let phone_key = key_hash(request.phone_certificate).ok_or_else(|| {
        ClientError::Unsupported("the phone's certificate holds no key the host reads".into())
    })?;
    let secret = &request.invitation.secret;
    let proof = pairing::proof(secret, &request.exporter, &phone_key);
    let mut params = serde_json::json!({ "proof": identity::hex(&proof) });
    if let Some(label) = request.label {
        params["label"] = serde_json::Value::String(label.to_owned());
    }
    Ok(Prepared {
        params,
        code: pairing::confirmation_code(secret, &request.exporter, &phone_key),
        record: PairingRecord {
            address: request.address,
            pin: request.invitation.host,
            label: request.label.map(str::to_owned),
            key_alias: request.key_alias.to_owned(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_listener::identity::Identity;

    fn host() -> Identity {
        Identity::generate("bravebot-host").unwrap()
    }

    /// The pin check names the host's own key by the hash the host shows, and tells a key that is
    /// not the pinned one from a certificate it cannot read.
    #[test]
    fn the_pin_check_tells_the_pinned_key_from_another_and_from_an_unreadable_certificate() {
        let (pinned, other) = (host(), host());
        assert_eq!(
            check_pin(pinned.certificate(), &pinned.key_hash()),
            PinCheck::Matches
        );
        assert_eq!(
            check_pin(other.certificate(), &pinned.key_hash()),
            PinCheck::Differs
        );
        assert_eq!(
            check_pin(b"not a certificate", &pinned.key_hash()),
            PinCheck::Unreadable
        );
        let cut = &pinned.certificate()[..pinned.certificate().len() / 2];
        assert_eq!(check_pin(cut, &pinned.key_hash()), PinCheck::Unreadable);
    }

    /// The phone's certificate holds the key the platform signs with, by the hash the host names
    /// it, and a platform that signs with another key, or not at all, gets no certificate.
    #[test]
    fn the_phones_certificate_names_the_platforms_key_and_needs_its_signature() {
        let phone = Identity::generate_with(|point, sign| {
            phone_certificate(point, sign).map_err(|_| identity::IdentityError::Key)
        })
        .unwrap();
        assert_eq!(key_hash(phone.certificate()), Some(phone.key_hash()));
        let (held, other) = (host(), host());
        let by_other = |message: &[u8]| other.sign(message).ok();
        assert!(phone_certificate(held.public_point(), &by_other).is_err());
        assert!(phone_certificate(held.public_point(), &|_: &[u8]| None).is_err());
        let by_held = |message: &[u8]| held.sign(message).ok();
        let made = phone_certificate(held.public_point(), &by_held).unwrap();
        assert_eq!(key_hash(&made), Some(held.key_hash()));
    }

    /// An invitation is read from the host's own link, and its secret is never written out.
    #[test]
    fn an_invitation_is_read_from_the_hosts_link_and_hides_its_secret() {
        let host = host();
        let address: SocketAddr = "192.0.2.7:4711".parse().unwrap();
        let secret = [9u8; 32];
        let link = invitation::link(&host.key_hash(), &[address], &secret);
        let read = read_invitation(&link).unwrap();
        assert_eq!(
            (read.host, read.addresses.clone()),
            (host.key_hash(), vec![address])
        );
        assert!(!format!("{read:?}").contains(&identity::hex(&secret)));
        for bad in [
            "",
            "https://example.test/",
            "bravebot://pair?v=2&h=x&a=1.2.3.4:5&s=y",
        ] {
            assert!(read_invitation(bad).is_err(), "{bad} was read");
        }
    }

    /// The proof and the code are the host's own, for this connection and this phone's key, and
    /// the record keeps the host's pin and the platform's name for the key.
    #[test]
    fn pairing_sends_the_hosts_proof_and_shows_the_hosts_code() {
        let host = host();
        let address: SocketAddr = "192.0.2.7:4711".parse().unwrap();
        let secret = [9u8; 32];
        let invitation =
            read_invitation(&invitation::link(&host.key_hash(), &[address], &secret)).unwrap();
        let phone = Identity::generate("a-phone").unwrap();
        let (exporter, phone_key) = ([1u8; 32], phone.key_hash());
        let request = PairingRequest {
            invitation: &invitation,
            address,
            exporter,
            phone_certificate: phone.certificate(),
            host_certificate: host.certificate(),
            label: Some("kitchen"),
            key_alias: "alias-1",
        };
        let prepared = prepare(&request).unwrap();
        let proof = identity::unhex(prepared.params["proof"].as_str().unwrap()).unwrap();
        assert!(pairing::proof_is_right(
            &secret, &exporter, &phone_key, &proof
        ));
        assert_eq!(
            prepared.code,
            pairing::confirmation_code(&secret, &exporter, &phone_key)
        );
        assert_eq!(prepared.params["label"], "kitchen");
        assert_eq!(
            prepared.record,
            PairingRecord {
                address,
                pin: host.key_hash(),
                label: Some("kitchen".into()),
                key_alias: "alias-1".into()
            }
        );
        let elsewhere = PairingRequest {
            address: "192.0.2.8:4711".parse().unwrap(),
            ..request
        };
        assert!(
            prepare(&elsewhere).is_err(),
            "an address the invitation does not name was taken"
        );
        let unreadable = PairingRequest {
            phone_certificate: b"not a certificate",
            address,
            ..elsewhere
        };
        assert!(
            prepare(&unreadable).is_err(),
            "a certificate with no key was taken"
        );
        let stranger = Identity::generate("a-stranger").unwrap();
        let impostor = PairingRequest {
            host_certificate: stranger.certificate(),
            phone_certificate: phone.certificate(),
            ..unreadable
        };
        assert!(
            prepare(&impostor).is_err(),
            "a host that is not the invitation's was taken"
        );
        let long = "x".repeat(MAX_LABEL + 1);
        assert!(
            prepare(&PairingRequest {
                label: Some(&long),
                address,
                ..elsewhere
            })
            .is_err()
        );
    }
}
