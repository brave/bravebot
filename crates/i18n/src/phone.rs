// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// The phone's messages held to the states that name them.
//
// The session presenter names the message that says each state, by id and by the holes it takes
// (`bravebot_session_presenter::messages`). The catalogs hold the words. Nothing at build time
// joins the two, since the presenter links no catalog and the catalogs link no presenter, so these
// tests do: a state with no message, a message with other holes than the presenter fills, and a
// message nothing names each fail here, before an app is built that would show a blank.

use bravebot_session_presenter::messages::{ALL, Hole};

use crate::catalog::*;
use crate::generate::PHONE_PREFIX as PREFIX;
use crate::generate::load;
use std::collections::BTreeSet;
use std::path::Path;

/// The catalogs the phone ships in. A message the phone says is in each of them: Android shows the
/// default for one a translation leaves out, so a gap here would be English in a French phone.
const SHIPPED: &[&str] = &["en-US", "fr"];

fn catalogs() -> Vec<crate::generate::Catalog> {
    load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("locales"),
        "en-US",
    )
}

/// Every message a state or a label of the presenter names is in the reference with the holes the
/// presenter fills, by name and in order, and a message that selects selects on a hole the
/// presenter fills with a number.
#[test]
fn every_message_the_presenter_names_is_in_the_reference_with_its_holes() {
    let catalogs = catalogs();
    let reference = &catalogs[0];
    for spec in ALL {
        let Some(message) = reference.messages.get(spec.id) else {
            unreachable!("locales/en-US.ftl has no `{}`", spec.id)
        };
        let read = arguments(&message.value);
        assert_eq!(
            read.iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            spec.holes.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            "`{}` reads other holes than the presenter fills",
            spec.id
        );
        for ((name, selects), (_, hole)) in read.iter().zip(spec.holes) {
            assert!(
                !*selects || *hole == Hole::Count,
                "`{}` selects on `{name}`, which the presenter fills with words",
                spec.id
            );
        }
    }
}

/// The reference holds no `phone-` message the presenter does not name: a word nothing says.
#[test]
fn the_reference_holds_no_phone_message_nothing_names() {
    let catalogs = catalogs();
    let named: BTreeSet<&str> = ALL.iter().map(|spec| spec.id).collect();
    let unnamed: Vec<&String> = catalogs[0]
        .messages
        .keys()
        .filter(|id| id.starts_with(PREFIX) && !named.contains(id.as_str()))
        .collect();
    assert!(unnamed.is_empty(), "no state or label names {unnamed:?}");
}

/// The catalogs the phone ships in each say every message the presenter names.
#[test]
fn every_catalog_the_phone_ships_in_says_every_message() {
    let catalogs = catalogs();
    for tag in SHIPPED {
        let Some(catalog) = catalogs.iter().find(|catalog| catalog.tag == *tag) else {
            unreachable!("locales/{tag}.ftl is a catalog the phone ships in")
        };
        let missing: Vec<&str> = ALL
            .iter()
            .map(|spec| spec.id)
            .filter(|id| !catalog.messages.contains_key(*id))
            .collect();
        assert!(missing.is_empty(), "locales/{tag}.ftl lacks {missing:?}");
    }
}

/// Each catalog the phone ships in reads the holes the presenter fills and no others. The generator
/// lets a translation reorder an argument or leave one out, numbering by the reference's order, but
/// a catalog the phone ships in drops none, so a hole is not left unread unseen, and one that
/// invents a hole does not build.
#[test]
fn every_catalog_the_phone_ships_in_reads_the_holes_the_presenter_fills() {
    let catalogs = catalogs();
    for tag in SHIPPED {
        let Some(catalog) = catalogs.iter().find(|catalog| catalog.tag == *tag) else {
            unreachable!("locales/{tag}.ftl is a catalog the phone ships in")
        };
        for spec in ALL {
            let Some(message) = catalog.messages.get(spec.id) else {
                continue;
            };
            let mut read: Vec<String> = arguments(&message.value)
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            let mut filled: Vec<String> = spec
                .holes
                .iter()
                .map(|(name, _)| (*name).to_string())
                .collect();
            read.sort();
            filled.sort();
            assert_eq!(read, filled, "locales/{tag}.ftl `{}`", spec.id);
        }
    }
}
