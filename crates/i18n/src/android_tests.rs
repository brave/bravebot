// Copyright (c) 2026 The Brave Authors. All rights reserved.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this file,
// You can obtain one at https://mozilla.org/MPL/2.0/.

// What the generator of the phone's Android resources writes, refuses and keeps.

use crate::android::*;
use crate::catalog::*;
use crate::generate::Catalog;
use crate::generate::load;
use std::path::Path;

fn catalog(tag: &str, source: &str) -> Catalog {
    let language = tag.split('-').next().unwrap_or(tag);
    let Ok(parsed) = parse(source) else {
        unreachable!("the fixture parses")
    };
    Catalog {
        tag: tag.to_string(),
        language: language.to_string(),
        variant: camel_case(&tag.to_lowercase()),
        messages: parsed
            .into_iter()
            .map(|message| (message.id.clone(), message))
            .collect(),
    }
}

/// The one resource file of `tag`'s directory the catalogs write.
fn written(catalogs: &[Catalog], directory: &str) -> String {
    let Ok(resources) = android(catalogs, &catalogs[0]) else {
        unreachable!("the catalogs write")
    };
    let Some(resource) = resources
        .into_iter()
        .find(|resource| resource.path == format!("{directory}/{FILE}"))
    else {
        unreachable!("no file for {directory}")
    };
    resource.contents
}

fn refused(catalogs: &[Catalog]) -> String {
    match android(catalogs, &catalogs[0]) {
        Err(problem) => problem,
        Ok(_) => unreachable!("the catalogs are refused"),
    }
}

/// The Android build writes the files from the catalogs on every build, so what it writes must
/// not depend on the run: the same catalogs give the same files, in the same order, each once.
#[test]
fn the_phone_s_messages_are_the_same_on_every_run() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalogs = load(&root.join("locales"), "en-US");
    let first = android(&catalogs, &catalogs[0])?;
    let second = android(&catalogs, &catalogs[0])?;
    assert_eq!(first, second);
    let mut paths: Vec<&str> = first
        .iter()
        .map(|resource| resource.path.as_str())
        .collect();
    let all = paths.len();
    paths.sort_unstable();
    paths.dedup();
    assert_eq!(paths.len(), all, "a file is written twice");
    assert!(paths.contains(&"values/phone_messages.xml"), "{paths:?}");
    Ok(())
}

/// A directory left from an earlier run holds words of a catalog that is gone, which the app
/// would still ship, so writing replaces what the directory holds with what the catalogs say.
#[test]
fn writing_replaces_what_an_earlier_run_left() -> Result<(), String> {
    let res = std::env::temp_dir().join(format!("bravebot-phone-resources-{}", std::process::id()));
    std::fs::remove_dir_all(&res).ok();
    let gone = res.join("values-de");
    std::fs::create_dir_all(&gone).map_err(|error| error.to_string())?;
    std::fs::write(gone.join(FILE), "old words").map_err(|error| error.to_string())?;
    std::fs::write(gone.join("other.xml"), "not ours").map_err(|error| error.to_string())?;
    let resources = vec![Resource {
        path: format!("values/{FILE}"),
        contents: "new words".to_string(),
    }];
    write(&resources, &res)?;
    let kept = std::fs::read_to_string(res.join("values").join(FILE)).unwrap_or_default();
    let stale = gone.join(FILE).exists();
    let other = std::fs::read_to_string(gone.join("other.xml")).unwrap_or_default();
    std::fs::remove_dir_all(&res).ok();
    assert_eq!(kept, "new words");
    assert!(!stale, "the file of a catalog that is gone is left");
    assert_eq!(
        other, "not ours",
        "a file the generator did not write is removed"
    );
    Ok(())
}

/// Only the phone's messages go to the phone, so the terminal's are not shipped twice.
#[test]
fn only_messages_named_for_the_phone_are_written() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-send = Send\nui-theme = Theme\ncli-usage = Usage:\n",
    )];
    let generated = written(&catalogs, "values");
    assert!(
        generated.contains("<string name=\"phone_send\">Send</string>"),
        "{generated}"
    );
    assert!(
        !generated.contains("Theme") && !generated.contains("Usage"),
        "{generated}"
    );
}

/// The reference is the default resource, and a translation goes to the directory Android
/// looks for its language and region in.
#[test]
fn a_translation_goes_to_the_directory_of_its_language() {
    let catalogs = vec![
        catalog("en-US", "phone-send = Send\n"),
        catalog("fr", "phone-send = Envoyer\n"),
        catalog("fr-CA", "phone-send = Expédier\n"),
    ];
    let Ok(resources) = android(&catalogs, &catalogs[0]) else {
        unreachable!("the catalogs write")
    };
    let paths: Vec<String> = resources
        .into_iter()
        .map(|resource| resource.path)
        .collect();
    assert_eq!(
        paths,
        [
            "values/phone_messages.xml",
            "values-fr/phone_messages.xml",
            "values-fr-rCA/phone_messages.xml"
        ]
    );
    assert!(written(&catalogs, "values-fr").contains(">Envoyer<"));
}

/// A message a translation leaves out is left to Android, which shows the default.
#[test]
fn a_message_a_translation_omits_is_left_to_the_default() {
    let catalogs = vec![
        catalog("en-US", "phone-send = Send\nphone-cancel = Cancel\n"),
        catalog("fr", "phone-send = Envoyer\n"),
    ];
    let generated = written(&catalogs, "values-fr");
    assert!(
        generated.contains("phone_send") && !generated.contains("phone_cancel"),
        "{generated}"
    );
}

/// An argument is a numbered placeholder, in the order the message first reads it, and a
/// count a select is made on is a number.
#[test]
fn arguments_are_numbered_by_first_appearance_and_typed() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-preview = Preview, { $shown } of { $lines } lines\n\
         phone-more = { $count ->\n    [one] { $count } line of { $name }\n   *[other] { $count } lines of { $name }\n    }\n",
    )];
    let generated = written(&catalogs, "values");
    assert!(
        generated.contains(">Preview, %1$s of %2$s lines<"),
        "{generated}"
    );
    assert!(
        generated.contains("quantity=\"one\">%1$d line of %2$s<")
            && generated.contains("quantity=\"other\">%1$d lines of %2$s<"),
        "{generated}"
    );
}

/// What Android reads as syntax in a string stays text.
#[test]
fn a_character_android_reads_as_syntax_stays_text() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-quotes = Don't say \"no\" & <stay>\n\
         phone-slash = a \\ b\n\
         phone-at = @ the start\n\
         phone-question = ? at the start\n\
         phone-percent = 50% of { $name }\n\
         phone-plain-percent = 50%\n",
    )];
    let generated = written(&catalogs, "values");
    for expected in [
        ">Don\\'t say \\\"no\\\" &amp; &lt;stay&gt;<",
        ">a \\\\ b<",
        ">\\@ the start<",
        ">\\? at the start<",
        ">50%% of %1$s<",
        "name=\"phone_plain_percent\" formatted=\"false\">50%<",
    ] {
        assert!(generated.contains(expected), "{expected} in {generated}");
    }
}

/// A plural is written with the quantities Android names for its language, and a language
/// that tells no forms apart has only the one.
#[test]
fn a_plural_is_written_with_the_quantities_of_its_language() {
    let rounds = |one: &str, other: &str| {
        format!(
            "phone-rounds = {{ $count ->\n    [one] {{ $count }} {one}\n   *[other] {{ $count }} {other}\n    }}\n"
        )
    };
    let catalogs = vec![
        catalog("en-US", &rounds("round", "rounds")),
        catalog("fr", &rounds("tour", "tours")),
        catalog(
            "ja",
            "phone-rounds = { $count ->\n   *[other] { $count } 回\n    }\n",
        ),
    ];
    let english = written(&catalogs, "values");
    assert!(
        english.contains("quantity=\"one\">%1$d round<")
            && english.contains("quantity=\"other\">%1$d rounds<")
            && !english.contains("quantity=\"many\""),
        "{english}"
    );
    // French counts zero as one, and Android also asks for the form of a million.
    let french = written(&catalogs, "values-fr");
    assert!(
        french.contains("quantity=\"one\">%1$d tour<")
            && french.contains("quantity=\"many\">%1$d tours<")
            && french.contains("quantity=\"other\">%1$d tours<"),
        "{french}"
    );
    let japanese = written(&catalogs, "values-ja");
    assert!(
        japanese.contains("quantity=\"other\">%1$d 回<") && !japanese.contains("quantity=\"one\""),
        "{japanese}"
    );
}

/// Android has no way to say "exactly zero" for a language that has no zero form.
#[test]
fn an_exact_number_variant_is_refused() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-rounds = { $count ->\n    [0] none\n    [one] { $count } round\n   *[other] { $count } rounds\n    }\n",
    )];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("exact"),
        "{problem}"
    );
}

/// A translation that said a plural by its own language's rules is the only way one is formed
/// by them, so a translation without it is refused and not shown with another language's.
#[test]
fn a_plural_a_translation_omits_is_refused() {
    let catalogs = vec![
        catalog(
            "en-US",
            "phone-rounds = { $count ->\n    [one] { $count } round\n   *[other] { $count } rounds\n    }\n",
        ),
        catalog("fr", "phone-other = autre\n"),
    ];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("fr"),
        "{problem}"
    );
}

/// A form the language never chooses would be a word nobody reads.
#[test]
fn a_form_the_language_never_chooses_is_refused() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-rounds = { $count ->\n    [few] { $count } rounds\n   *[other] { $count } rounds\n    }\n",
    )];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("few"),
        "{problem}"
    );
}

/// Android collapses a run of spaces into one, so a message that depends on one is refused.
#[test]
fn spacing_android_would_change_is_refused() {
    let catalogs = vec![catalog("en-US", "phone-spaced = two  spaces\n")];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-spaced") && problem.contains("space"),
        "{problem}"
    );
}

/// A translation may reorder an argument or leave one out, and each placeholder still takes
/// the value the app passes for the argument it names, in the order the reference reads them.
#[test]
fn a_translation_that_reorders_or_drops_an_argument_keeps_the_references_numbers() {
    let catalogs = vec![
        catalog(
            "en-US",
            "phone-counts = { $added } added, { $removed } removed
phone-watch = Watch { $number } on { $path }
",
        ),
        catalog(
            "fr",
            "phone-counts = { $removed } supprimées, { $added } ajoutées
phone-watch = Surveillance de { $path }
",
        ),
    ];
    let generated = written(&catalogs, "values-fr");
    assert!(
        generated.contains(">%2$s supprimées, %1$s ajoutées<")
            && generated.contains(">Surveillance de %2$s<"),
        "{generated}"
    );
}

/// A translation that says a plural as plain words would leave Android to find the default's
/// plural and form it by the person's language.
#[test]
fn a_plural_a_translation_says_plainly_is_refused() {
    let catalogs = vec![
        catalog(
            "en-US",
            "phone-rounds = { $count ->\n    [one] { $count } round\n   *[other] { $count } rounds\n    }\n",
        ),
        catalog("fr", "phone-rounds = { $count } tours\n"),
    ];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("plain"),
        "{problem}"
    );
}

/// A `one` form without the count would read as the number one for every number the person's
/// language puts in `one`, which Android's lint refuses and which is wrong in French and in
/// Filipino, so no catalog's `one` form leaves it out, the English default's included.
#[test]
fn a_one_form_must_read_the_count() {
    for (tag, one) in [("en-US", "A question"), ("fr", "Une question")] {
        let catalogs = vec![catalog(
            tag,
            &format!(
                "phone-asks = {{ $count ->\n    [one] {one}\n   *[other] {{ $count }} questions\n    }}\n"
            ),
        )];
        let problem = refused(&catalogs);
        assert!(
            problem.contains("phone-asks") && problem.contains("count"),
            "{tag}: {problem}"
        );
    }
}

/// Android falls back to `other`, so the form a message is starred on has to be it.
#[test]
fn a_plural_starred_on_a_form_other_than_other_is_refused() {
    let catalogs = vec![catalog(
        "en-US",
        "phone-rounds = { $count ->\n   *[one] { $count } round\n    [other] { $count } rounds\n    }\n",
    )];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("starred"),
        "{problem}"
    );
}

/// Android reads a tab as other whitespace and collapses it, so a message with one is refused.
#[test]
fn a_control_character_is_refused() {
    let catalogs = vec![catalog("en-US", "phone-tabbed = one\ttwo\n")];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-tabbed") && problem.contains("control"),
        "{problem}"
    );
}

/// A language whose plural rules are not written down cannot ship a message that counts.
#[test]
fn a_plural_in_a_language_with_no_rule_is_refused() {
    let catalogs = vec![
        catalog(
            "en-US",
            "phone-rounds = { $count ->\n    [one] { $count } round\n   *[other] { $count } rounds\n    }\n",
        ),
        catalog(
            "xx",
            "phone-rounds = { $count ->\n   *[other] { $count } b\n    }\n",
        ),
    ];
    let problem = refused(&catalogs);
    assert!(
        problem.contains("phone-rounds") && problem.contains("xx") && problem.contains("rule"),
        "{problem}"
    );
}

/// The app looks each message up by the id the presenter names, and the build fails where a string
/// is missing, because the generated Kotlin names each message's resource itself. A message that
/// counts is chosen by the first value the presenter gives for it.
#[test]
fn the_kotlin_maps_each_message_to_its_resource_and_a_plural_to_the_value_it_counts() {
    let catalogs = [catalog(
        "en-US",
        "phone-send = Send\n\
         phone-watch = Watch { $number } on { $path }\n\
         phone-write-counts = { $added ->\n    [one] { $added } line added, { $kept } kept\n   *[other] { $added } lines added, { $kept } kept\n    }\n\
         ui-theme = Theme\n",
    )];
    let kotlin = kotlin(&catalogs[0]);
    assert!(
        kotlin.contains(r#""phone-send" -> PhoneResource.Text(R.string.phone_send)"#),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(r#""phone-watch" -> PhoneResource.Text(R.string.phone_watch)"#),
        "{kotlin}"
    );
    assert!(
        kotlin.contains(
            r#""phone-write-counts" -> PhoneResource.Plural(R.plurals.phone_write_counts)"#
        ),
        "{kotlin}"
    );
    assert!(!kotlin.contains("ui-theme"), "{kotlin}");
}

/// The Kotlin is written the same on every run, for every message the phone has, and the file the
/// build adds is replaced, not added to.
#[test]
fn the_kotlin_names_every_phone_message_the_same_on_every_run() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalogs = load(&root.join("locales"), "en-US");
    let first = kotlin(&catalogs[0]);
    assert_eq!(first, kotlin(&catalogs[0]));
    let phone_messages = catalogs[0]
        .messages
        .keys()
        .filter(|id| id.starts_with(PREFIX))
        .count();
    assert!(phone_messages > 150, "{phone_messages}");
    assert_eq!(first.matches("PhoneResource.").count(), phone_messages);
    let directory =
        std::env::temp_dir().join(format!("bravebot-phone-kotlin-{}", std::process::id()));
    std::fs::remove_dir_all(&directory).ok();
    write_kotlin(&first, &directory)?;
    write_kotlin(&first, &directory)?;
    let written = std::fs::read_to_string(directory.join(KOTLIN_FILE)).unwrap_or_default();
    std::fs::remove_dir_all(&directory).ok();
    assert_eq!(written, first);
    Ok(())
}
