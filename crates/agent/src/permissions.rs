//! Reading the `permissions` block out of the settings file.
//!
//! The kernel owns the rule language and this owns finding the file, because reading a rule needs
//! to know where `~` and the settings file are, which is I/O the kernel does not do. What crosses
//! the boundary is rule text and two directory names.
//!
//! # Why the anchors are what they are
//!
//! A `~/` rule points at the user's home directory. A `/` rule that reaches this module as written
//! points at the directory the person's settings file sits in, which is `~/.bravebot`; the settings
//! crate has already respelled one from any other layer (PERM-3). Claude Code anchors a single
//! leading slash at the settings source rather than at the filesystem root, so a rule written in a
//! user-level file means something inside that file's own directory. That is a trap worth
//! reproducing rather than improving on, because somebody who has read those docs will write `//`
//! when they mean the root, and quietly meaning something else here would be worse than agreeing.

use crate::granted::Proposed;
use bravebot_config::{PermissionLists, Settings};
use bravebot_core::permissions::{Anchors, Permissions, Rejected, Rule, Unreadable};
use bravebot_i18n::t;

/// The rules a settings file carried, and any of its lines that were not rules.
///
/// The rejects are returned rather than logged so a caller can report them where a person will
/// read them. A rule nobody can act on is worth saying out loud: a misspelled deny rule reads as
/// protection that is not there.
/// `profile` is the user's home directory ([`crate::home::profile`]) and never the state
/// directory: [`anchors`] joins `.bravebot` onto it itself to reach the settings file, and a
/// caller that passed the state directory would anchor a `~/` rule one segment too deep and a
/// `/` rule two.
/// `workspace` is the directory the session works in, whose volume answers whether two spellings of
/// a path that differ only in case are one file ([`crate::workspace::volume_folds_case`]).
pub fn from_settings(
    settings: &Settings,
    profile: Option<&std::path::Path>,
    workspace: &std::path::Path,
) -> (Permissions, Vec<Rejected>) {
    with_granted(settings, &[], profile, workspace)
}

/// The entries the settings layer could not hand over as rule text, as rejects.
///
/// An entry that is not a line never reaches [`Permissions::parse`], so the list that call builds
/// cannot hold it, and this is where the two halves of one report are put back together. Here
/// rather than in the settings crate because `Rejected` belongs to the kernel, which layering.md
/// puts above the crate that reads the file.
fn entries_that_are_not_lines(lists: &PermissionLists) -> impl Iterator<Item = Rejected> + '_ {
    lists
        .unreadable
        .iter()
        .map(|text| Rejected::not_a_line(text))
}

/// The `permissions` blocks and rule lists a layer spelled as another shape, as rejects that name
/// the file each came from.
///
/// None of them set or removed a rule, so nothing in [`Settings::permissions`] holds them: the
/// weaker layers' lists stand in their place, and only the layer that wrote one can say it was
/// ignored ([PERM-11]).
///
/// [PERM-11]: ../../../docs/specs/permissions.md
fn values_that_are_not_lists(settings: &Settings) -> impl Iterator<Item = Rejected> + '_ {
    settings
        .misshapen_rule_lists()
        .map(|(path, text)| Rejected::not_a_list(text, &path.display().to_string()))
}

/// The capability classes the person declared (SERVERS-34). One that cannot be read is left out,
/// so a definition naming it holds its delegate to no tool at all.
fn mcp_classes(settings: &Settings) -> Vec<bravebot_core::mcp_class::McpClass> {
    settings
        .mcp_classes()
        .iter()
        .filter_map(|class| {
            let (tools, ask) = class.lists.as_ref()?;
            bravebot_core::mcp_class::McpClass::read(&class.name, tools, ask)
        })
        .collect()
}

/// One dropped entry as the person reading about it sees it, in their own language.
///
/// The kernel names what was wrong and this says it, because a person reads it and what a person
/// reads comes from a catalog (LOCALE-1), which the kernel neither holds nor prints through. Every
/// reporting site goes through here, so `doctor` and a session cannot come to word it differently.
///
/// The entry is quoted in the spelling the file used: a line of three spaces and a line of none
/// are two entries somebody has to find, and a report that trimmed both names neither.
///
/// The entry and the file are put in as they are. A caller that writes the result straight to a
/// terminal hands it a `Rejected` whose text has had its control characters replaced (LAYER-3).
pub fn describe(rejected: &Rejected) -> String {
    let problem = problem(rejected.reason);
    match &rejected.file {
        Some(path) => t!(
            permission_rule_unreadable_in,
            rule = &rejected.text,
            path = path,
            problem = problem
        ),
        None => t!(
            permission_rule_unreadable,
            rule = &rejected.text,
            problem = problem
        ),
    }
}

/// Why an entry of one of the four filesystem lists is not in force, in the words `doctor` and a
/// window share.
pub fn filesystem_reason(reason: bravebot_sandbox::rules::Reason) -> &'static str {
    use bravebot_sandbox::rules::Reason;
    match reason {
        Reason::NoHome => t!(sandbox_rule_no_home),
        Reason::Climbs => t!(sandbox_rule_climbs),
        Reason::GlobOnAWrite => t!(sandbox_rule_glob_on_a_write),
        Reason::ConfinesNothing => t!(sandbox_rule_confines_nothing),
        Reason::PrivateKey => t!(sandbox_rule_private_key),
        Reason::StateDirectory => t!(sandbox_rule_state_directory),
        Reason::HoldsCredentials => t!(sandbox_rule_holds_credentials),
        Reason::TooBroad => t!(sandbox_rule_too_broad),
        Reason::NamesAVariable => t!(sandbox_rule_names_a_variable),
        Reason::NamesANetworkPath => t!(sandbox_rule_names_a_network_path),
        Reason::Overridden => t!(sandbox_rule_overridden),
    }
}

/// The line a session says about an entry of a permissions list, around `described`, which is
/// [`describe`] of it as its front end spells it.
///
/// An entry the rule language dropped is ignored, and one it kept ([`Unreadable::keeps_the_rule`])
/// is in force as written, so the two are not said as one sentence.
pub fn said_in_a_session(rejected: &Rejected, described: String) -> String {
    match rejected.reason.keeps_the_rule() {
        true => t!(session_permission_rule_partly_read, problem = described),
        false => t!(session_permission_rule_ignored, problem = described),
    }
}

/// The sentence for the file `--settings` named where it is read as a checkout's file because this
/// platform's sandbox cannot hold it back from a directory a stage may write (#2599), or `None`
/// where it is read as the person's own. Every client says the same words: `doctor`, the plain and
/// terminal openings, the desktop's rules report and an editor's session.
#[must_use]
pub fn named_withheld_said(settings: &Settings) -> Option<String> {
    settings.named_withheld().map(|path| {
        t!(
            session_settings_named_withheld,
            path = crate::confirm::shown_path(path)
        )
    })
}

/// Every entry of the four filesystem lists with why it is not in force, or `None` where it is.
///
/// An entry that resolved is still not in force where the backend cannot subtract from a grant and
/// the entry is a denial beneath `directory`, which every stage is granted, or beneath an allowance
/// of the person's: each such stage is refused. `capabilities` is `None` where no backend is available, and then nothing starts at all.
pub fn filesystem_standing<'a>(
    rules: &'a bravebot_sandbox::rules::Rules,
    directory: &std::path::Path,
    capabilities: Option<&bravebot_sandbox::policy::Capabilities>,
) -> Vec<(&'a bravebot_sandbox::rules::Item, Option<&'static str>)> {
    use bravebot_sandbox::rules::State;
    let unsubtractable = match capabilities {
        Some(capabilities) if !capabilities.subtracts_from_a_grant => {
            rules.denials_beneath_a_grant(directory)
        }
        _ => Vec::new(),
    };
    rules
        .items()
        .iter()
        .map(|item| {
            let why = match item.state {
                State::Refused(reason) => Some(filesystem_reason(reason)),
                State::InForce(_)
                    if unsubtractable.iter().any(|held| std::ptr::eq(*held, item)) =>
                {
                    Some(t!(sandbox_rule_cannot_subtract))
                }
                State::InForce(_) => None,
            };
            (item, why)
        })
        .collect()
}

/// What was wrong, as a clause to follow the entry.
///
/// One arm per reason and no catch-all, so a reason added to the kernel does not compile until it
/// has words: a rule silently reported as nothing is the drop PERM-11 exists to prevent.
fn problem(reason: Unreadable) -> &'static str {
    match reason {
        Unreadable::NotALine => t!(permission_rule_not_a_line),
        Unreadable::Empty => t!(permission_rule_empty),
        Unreadable::UnclosedBracket => t!(permission_rule_unclosed_bracket),
        Unreadable::UnknownFamily => t!(permission_rule_unknown_family),
        Unreadable::EmptyBrackets => t!(permission_rule_empty_brackets),
        Unreadable::EmptyQuotedName => t!(permission_rule_empty_quoted_name),
        Unreadable::WhitespaceAtAnEnd => t!(permission_rule_whitespace_at_an_end),
        Unreadable::UnclosedQuote => t!(permission_rule_unclosed_quote),
        Unreadable::TrailingBackslash => t!(permission_rule_trailing_backslash),
        Unreadable::Unanchored => t!(permission_rule_unanchored),
        Unreadable::Climbs => t!(permission_rule_climbs),
        Unreadable::NotADomainRule => t!(permission_rule_not_a_domain_rule),
        Unreadable::NoDomainNamed => t!(permission_rule_no_domain_named),
        Unreadable::NotAHost => t!(permission_rule_not_a_host),
        Unreadable::NotAToolRule => t!(permission_rule_not_a_tool_rule),
        Unreadable::NotAnEventRule => t!(permission_rule_not_an_event_rule),
        Unreadable::NotASearchRule => t!(permission_rule_not_a_search_rule),
        Unreadable::NotAList => t!(permission_rule_not_a_list),
    }
}

/// The same rules for a run with nobody at it, which is every list but the one that allows.
///
/// An allow rule answers a prompt in advance. Where nobody can be asked there is no prompt for it
/// to answer, so honouring one would not be saving somebody a keystroke: it would be letting a
/// line in a settings file write, run a program or fetch a URL in a run nobody is watching, beside
/// the command-line flag that is meant to be the only way that happens.
///
/// The other two carry over, because both still say something such a run can act on. A deny rule
/// refuses before there is anything to prompt about, and an ask rule turns a write that would have
/// gone through silently into one there is nobody to approve.
/// `profile` is the user's home directory, for the reason [`from_settings`] states, and `workspace`
/// is the directory whose volume decides whether case is folded.
pub fn for_an_unattended_run(
    settings: &Settings,
    profile: Option<&std::path::Path>,
    workspace: &std::path::Path,
) -> (Permissions, Vec<Rejected>) {
    let lists = settings.permissions();
    let anchors = anchors(
        profile,
        Some(workspace),
        crate::workspace::case_answer(workspace),
    );
    let (mut permissions, mut rejected) =
        Permissions::parse(&lists.deny, &lists.ask, &[], &anchors);
    permissions = permissions.with_private_values(
        bravebot_core::private_values::PrivateValues::new(settings.private_values().iter()),
    );
    permissions = permissions.with_auto_environment(settings.auto_environment().to_vec());
    permissions = permissions.with_mcp_classes(mcp_classes(settings));
    explain(&mut permissions, settings);
    follow_links(&mut permissions, workspace);
    // Read for its rejects and then dropped, rather than not read at all. A line the person
    // believes is in force and that nothing can act on is worth saying out loud wherever it was
    // written, and an allow rule that is silently unreadable here reads to them as one that holds.
    let (_, unreadable) = Permissions::parse(&[], &[], &lists.allow, &anchors);
    rejected.extend(unreadable);
    rejected.extend(entries_that_are_not_lines(lists));
    rejected.extend(values_that_are_not_lists(settings));
    // And the entries a layer that cannot grant wrote, for the same reason again: an unreadable
    // one is not a rule anybody could have granted, so it is named here rather than left to the
    // report about grants (PERM-14) that this run has none of.
    let (_, unreadable) = dropped_allow_entries(settings, &anchors);
    rejected.extend(unreadable);
    (permissions, rejected)
}

/// Put the reason the person wrote beside each rule onto the rule (PERM-1).
///
/// The settings crate answers, and it answers only for the person's own file: a `reason` written in
/// a project, local or `--settings` layer is not read at all, because the sentence would be text a
/// checkout wrote and the places a reason is shown present it as the person's own words. That is
/// the same layering `summaryModel` and the `provider` block have, and it is what keeps a
/// checkout's sentence out of the refusal the planner is given.
///
/// The reason reaches nothing that decides. It is carried on the rule and handed to a report, and
/// [`Permissions::explain`] states the half of that the kernel is responsible for.
fn explain(permissions: &mut Permissions, settings: &Settings) {
    permissions.explain(|list, written| settings.rule_reason(list, written).map(str::to_string));
}

/// What a leading `~` and a leading `/` in a rule are resolved against.
///
/// Both come from the user's home directory, the settings one by joining `.bravebot` onto it. So
/// what this takes is the home directory itself and not the state directory that sits inside it
/// (PERM-3), which is the same distinction a `~` in a command line turns on (CMDLINE-4).
fn anchors(
    profile: Option<&std::path::Path>,
    workspace: Option<&std::path::Path>,
    folds_case: Option<bool>,
) -> Anchors {
    let home = profile.map(|profile| profile.display().to_string());
    Anchors {
        // The settings file lives in the global state directory, so a `/` rule is anchored there.
        settings_dir: home.as_ref().map(|home| format!("{home}/.bravebot")),
        home,
        // The place a relative rule holding `..` climbs out of (PERM-3), spelled as the workspace
        // resolves to, since a path reaches the gates by that name.
        workspace: workspace
            .and_then(|workspace| workspace.canonicalize().ok())
            .map(|workspace| workspace.display().to_string()),
        // The host's answer, which this crate is the lowest one that may ask for: the kernel has
        // no filesystem and takes it as data (PERM-3).
        backslash_separates: crate::workspace::BACKSLASH_SEPARATES,
        // Asked of the workspace's volume by the caller. Where that could not be told a rule that
        // grants compares bytes, so a failed probe never widens a grant, and a rule that restricts
        // folds, so it never leaves open a file a folding volume opens under another spelling.
        folds_case: folds_case == Some(true),
        case_unknown: folds_case.is_none(),
        // Asked per directory where there is a workspace; the two bools above stay for the code
        // that has not moved to it.
        case: match workspace {
            Some(workspace) => crate::workspace::volume_case(workspace),
            None => Default::default(),
        },
    }
}

/// Have the `deny` and `ask` path rules cover the file each one's spelling reaches (PERM-7).
///
/// The links are followed as the rules are read, so a link made or repointed later in the session
/// is not followed until they are read again (PERM-12). Where `workspace` cannot be resolved, a
/// rule about the workspace is left as written. A rule about a full path that passes through no
/// link is also given the workspace-relative spelling where the path is inside the workspace, since
/// the file tools ask about a project file by that name.
fn follow_links(permissions: &mut Permissions, workspace: &std::path::Path) {
    let root = workspace.canonicalize().ok();
    // A rule's full path is spelled `C:/..`, and Windows canonicalizes the root to `\\?\C:\..`,
    // whose first component never equals the rule's, so the two are compared without the prefix.
    let ordinary_root = root
        .clone()
        .map(bravebot_sandbox::rules::without_verbatim_prefix);
    // Only rules that restrict are followed, so a directory that could not be asked is read as yes.
    // Each name is compared under the answer for the directory it is looked up in, which a
    // directory below the workspace can differ from the workspace's own.
    let case = crate::workspace::volume_case(workspace);
    let folds_case = |directory: &std::path::Path| {
        case.folding_in(&crate::workspace::key_of(directory))
            .restricts()
    };
    permissions.follow_links(|prefix| {
        let named = match bravebot_core::trust::is_absolute_key(prefix) {
            true => std::path::PathBuf::from(
                host_spelling(prefix, crate::workspace::BACKSLASH_SEPARATES).as_ref(),
            ),
            false => root.as_ref()?.join(prefix),
        };
        let through_a_link = named.ancestors().any(|place| {
            place
                .symlink_metadata()
                .is_ok_and(|entry| entry.is_symlink())
        });
        if !through_a_link {
            // A full path to a place inside the project is also that place under the name the
            // file tools ask by, so a rule about `~/.ssh` covers `.ssh` in a session opened in
            // the home directory.
            return match (
                &ordinary_root,
                bravebot_core::trust::is_absolute_key(prefix),
            ) {
                (Some(root), true) => beneath(&named, root, &folds_case),
                _ => None,
            };
        }
        let reached = crate::workspace::destination(&named)?;
        // Named as a gate holds it: relative to the root for a file in the project, in full for one
        // outside (PERM-3).
        let held = match root.as_ref().map(|root| reached.strip_prefix(root)) {
            Some(Ok(relative)) => relative.to_path_buf(),
            _ => reached,
        };
        Some(held.to_string_lossy().into_owned())
    });
    // A rule about a place above the workspace, such as `~/**` in a session opened in `~/proj`,
    // covers the workspace's files, which the file tools ask about by their relative names.
    if let Some(root) = &root {
        permissions.cover_workspace(&root.to_string_lossy());
    }
}

/// `path` relative to `root` where it lies at or under it, with the names after the root spelled as
/// `path` has them. Names are compared as text in the form every canonically equivalent spelling
/// shares ([`bravebot_core::trust::canonical_key`]), so `cafe\u{301}` is `caf\u{e9}` whether or
/// not the volume folds case. A name that is not UTF-8 is compared as the OS holds it, except where
/// the volume folds case, since folding takes text.
///
/// Where the volume folds case, two names are one where either fold joins them: the full one
/// ([`bravebot_core::trust::fold_case`]), which joins `cla\u{df}` with `class`, and the one-letter
/// one ([`bravebot_core::trust::fold_simple`]), which joins `cla\u{df}` with `cla\u{1e9e}`. That is
/// the direction a refusal reads (TRUST-2): only `deny` and `ask` rules are given to
/// [`follow_links`], so a rule about a place under `cla\u{df}` also covers it under a root spelled
/// `class` or `cla\u{1e9e}`, and nothing is granted by it.
fn beneath(
    path: &std::path::Path,
    root: &std::path::Path,
    folds_case: &dyn Fn(&std::path::Path) -> bool,
) -> Option<String> {
    use bravebot_core::trust::{canonical_key, fold_simple};
    fn text(name: &std::ffi::OsStr, folds_case: bool) -> Option<std::borrow::Cow<'_, str>> {
        match folds_case {
            true => Some(name.to_string_lossy()),
            false => name.to_str().map(std::borrow::Cow::Borrowed),
        }
    }
    // Two names are one where they are one by canonical form alone, or where the directory they
    // are looked up in folds case and a fold joins them. That directory is asked only where the
    // names differ by more than their form, so a path under a root spelled as it is costs nothing.
    let same = |one: &std::ffi::OsStr, other: &std::ffi::OsStr, directory: &std::path::Path| {
        let under = |folds_case: bool| match (text(one, folds_case), text(other, folds_case)) {
            (Some(one), Some(other)) => {
                canonical_key(&one, folds_case) == canonical_key(&other, folds_case)
                    || folds_case
                        && canonical_key(&fold_simple(&one), true)
                            == canonical_key(&fold_simple(&other), true)
            }
            _ => one == other,
        };
        under(false) || (one != other && folds_case(directory) && under(true))
    };
    let mut names = path.components();
    let mut directory = std::path::PathBuf::new();
    for held in root.components() {
        let name = names.next()?;
        if !same(name.as_os_str(), held.as_os_str(), &directory) {
            return None;
        }
        directory.push(name.as_os_str());
    }
    Some(tail(names))
}

/// The names left after the root, joined with `/` as a rule's own string spells them.
fn tail<'a>(names: impl Iterator<Item = std::path::Component<'a>>) -> String {
    let names: Vec<_> = names
        .map(|name| name.as_os_str().to_string_lossy())
        .collect();
    names.join("/")
}

/// A full path keyed from `/` spelled as the host opens it: `/C:/x` is `C:/x` where a backslash
/// separates, and every other key is already a name the host opens. `/C:` is `C:/`, since `C:` alone
/// is wherever the process last was on that drive.
fn host_spelling(key: &str, backslash_separates: bool) -> std::borrow::Cow<'_, str> {
    let from_the_drive = key.strip_prefix('/').filter(
        |rest| matches!(rest.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()),
    );
    match from_the_drive {
        Some(drive) if backslash_separates && drive.len() == 2 => format!("{drive}/").into(),
        Some(rest) if backslash_separates => rest.into(),
        _ => key.into(),
    }
}

/// The rules a checkout proposed and a person granted, added to the ones a settings file could
/// write on its own.
///
/// [`from_settings`] is every rule that took effect on being read, which is `deny` and `ask` from
/// every layer and `allow` from the person's own file alone ([PERM-14]). A checkout's `allow` entry
/// is dropped there and reported, and this is the other half of the route: an entry the person was
/// shown and accepted is a rule they wrote, so it is parsed with the rest and decides what any of
/// them decides.
///
/// `granted` is the rule text as the file spelled it, which is what the question showed. So a rule
/// nobody can read is dropped and reported here exactly as one in the person's own file is
/// ([PERM-11]): granting it was granting a line, and what a line means is still the rule language's
/// to say.
///
/// Takes the text rather than a [`crate::granted::Proposed`] because what reaches the rule parser is
/// a line: which file proposed it decided whether to ask, and that question is answered by the time
/// this is called. `profile` is the user's home directory, for the reason [`from_settings`] states,
/// and `workspace` is the directory whose volume decides whether case is folded.
///
/// [PERM-11]: ../../../docs/specs/permissions.md
/// [PERM-14]: ../../../docs/specs/permissions.md
pub fn with_granted(
    settings: &Settings,
    granted: &[String],
    profile: Option<&std::path::Path>,
    workspace: &std::path::Path,
) -> (Permissions, Vec<Rejected>) {
    let lists = settings.permissions();
    // Appended rather than prepended, and it decides nothing either way: PERM-2 puts `deny` before
    // `ask` before `allow` and the first match in a list wins, so a granted rule cannot outrank a
    // narrowing one however the list is ordered. The order the person read them in is the order they
    // were proposed in, which is the order to report a bad one in.
    let allow: Vec<String> = lists.allow.iter().chain(granted).cloned().collect();
    let anchors = anchors(
        profile,
        Some(workspace),
        crate::workspace::case_answer(workspace),
    );
    let (mut permissions, mut rejected) =
        Permissions::parse(&lists.deny, &lists.ask, &allow, &anchors);
    permissions = permissions.with_private_values(
        bravebot_core::private_values::PrivateValues::new(settings.private_values().iter()),
    );
    permissions = permissions.with_auto_environment(settings.auto_environment().to_vec());
    permissions = permissions.with_mcp_classes(mcp_classes(settings));
    explain(&mut permissions, settings);
    follow_links(&mut permissions, workspace);
    rejected.extend(entries_that_are_not_lines(lists));
    rejected.extend(values_that_are_not_lists(settings));
    let (_, unreadable) = dropped_allow_entries(settings, &anchors);
    rejected.extend(unreadable);
    (permissions, rejected)
}

/// The `allow` entries a layer that could not grant them wrote, as the rules among them and the
/// entries that are not rules at all.
///
/// Both halves are reported and under different clauses. A rule is [PERM-14]'s: dropped, named
/// with the file it was written in, and put to the person at the question [PERM-15] describes. An
/// entry that is not a rule is [PERM-11]'s whatever layer wrote it, and is not also reported as a
/// grant that was withheld, because a rule nothing can act on is nobody's grant: being told to
/// grant a line that can never decide anything sends somebody to the wrong fix, where the same
/// line in their own file is named for what is wrong with it.
///
/// Split here rather than in the settings crate for [`entries_that_are_not_lines`]'s reason: what
/// a line means is the kernel's to say, and layering.md puts the kernel above the crate that reads
/// the file.
///
/// [PERM-11]: ../../../docs/specs/permissions.md
/// [PERM-14]: ../../../docs/specs/permissions.md
/// [PERM-15]: ../../../docs/specs/permissions.md
fn dropped_allow_entries(settings: &Settings, anchors: &Anchors) -> (Vec<Proposed>, Vec<Rejected>) {
    let mut proposed = Vec::new();
    let mut rejected = Vec::new();
    for (path, rule) in settings.allow_ignored() {
        match Rule::parse(rule, anchors) {
            Ok(_) => proposed.push(Proposed::new(path, rule)),
            Err(reject) => rejected.push(reject),
        }
    }
    (proposed, rejected)
}

/// The `allow` rules a checkout proposed: every dropped entry that is a rule at all.
///
/// What the question [PERM-15] describes offers, and what [PERM-14] reports as dropped or as
/// granted. The entries left out of it are reported as unreadable instead, by whichever of
/// [`from_settings`], [`with_granted`] and [`for_an_unattended_run`] the same caller builds its
/// rules with, so no surface has to remember the other half of the report.
///
/// `profile` is the user's home directory, for the reason [`from_settings`] states.
///
/// [PERM-14]: ../../../docs/specs/permissions.md
/// [PERM-15]: ../../../docs/specs/permissions.md
pub fn proposed(settings: &Settings, profile: Option<&std::path::Path>) -> Vec<Proposed> {
    dropped_allow_entries(settings, &anchors(profile, None, Some(false))).0
}

/// The rules `proposed` holds as an `allow` list of their own, read as [`with_granted`] reads one.
///
/// Not in force wherever they are used: it is what a report matches a call against to say that a
/// rule a checkout wrote would have allowed it once granted ([PERM-15]).
///
/// [PERM-15]: ../../../docs/specs/permissions.md
pub fn as_allow_list(
    proposed: &[Proposed],
    profile: Option<&std::path::Path>,
    workspace: &std::path::Path,
) -> Permissions {
    let allow: Vec<String> = proposed.iter().map(|rule| rule.rule.clone()).collect();
    let anchors = anchors(
        profile,
        Some(workspace),
        crate::workspace::case_answer(workspace),
    );
    Permissions::parse(&[], &[], &allow, &anchors).0
}

/// The directories a settings file asked to have opened, in the order it named them.
///
/// Names only, and a name is a request: a file that arrived with a checkout must not be able to
/// make a path outside the project reachable and vouched for. Putting each to the person and
/// opening what they accept is the caller's to do, through the same path `/add-dir` takes, so that
/// a directory a file named and a directory a person typed are reachable on identical terms and
/// neither has a route the other lacks.
pub fn additional_directories(settings: &Settings) -> &[String] {
    &settings.permissions().additional_directories
}

#[cfg(test)]
mod tests {
    use super::*;
    use bravebot_core::permissions::{Decision, Ruling, Subject};
    use std::path::{Path, PathBuf};

    /// A backend that reports whether it can hold a path back from a directory it grants.
    fn backend(subtracts_from_a_grant: bool) -> bravebot_sandbox::policy::Capabilities {
        bravebot_sandbox::policy::Capabilities {
            level: bravebot_sandbox::policy::ConfinementLevel::Partial,
            mechanisms: vec!["a mechanism"],
            network_denial_enforced: true,
            egress_limited_to_a_port: false,
            grants_paths_that_do_not_exist: false,
            subtracts_from_a_grant,
            governs_sockets_with_a_path: true,
        }
    }

    /// Every reason an entry is refused is told to the planner as a sentence of the catalog's, since
    /// a refused `denyRead` or `denyWrite` entry of a checkout is named by its reason and not by its
    /// spelling (SANDBOX-25). A reason with no sentence, or one that gave the same sentence as
    /// another, would leave the planner told nothing about why. The match has no wildcard arm, so a
    /// reason added to the sandbox crate stops this test compiling until it is listed.
    #[test]
    fn every_reason_an_entry_is_refused_for_has_its_own_sentence() {
        use bravebot_sandbox::rules::Reason;
        let all = [
            Reason::NoHome,
            Reason::Climbs,
            Reason::GlobOnAWrite,
            Reason::ConfinesNothing,
            Reason::PrivateKey,
            Reason::StateDirectory,
            Reason::HoldsCredentials,
            Reason::TooBroad,
            Reason::NamesAVariable,
            Reason::NamesANetworkPath,
            Reason::Overridden,
        ];
        for reason in all {
            match reason {
                Reason::NoHome
                | Reason::Climbs
                | Reason::GlobOnAWrite
                | Reason::ConfinesNothing
                | Reason::PrivateKey
                | Reason::StateDirectory
                | Reason::HoldsCredentials
                | Reason::TooBroad
                | Reason::NamesAVariable
                | Reason::NamesANetworkPath
                | Reason::Overridden => {}
            }
        }
        let sentences: Vec<&str> = all
            .iter()
            .map(|reason| filesystem_reason(*reason))
            .collect();
        for (reason, sentence) in all.iter().zip(&sentences) {
            assert!(
                !sentence.trim().is_empty(),
                "{reason:?} has no sentence: {sentence:?}"
            );
            assert_eq!(
                sentences.iter().filter(|other| *other == sentence).count(),
                1,
                "{reason:?} shares its sentence with another reason: {sentence}"
            );
        }
    }

    /// A denial inside the session directory is not in force where the backend cannot hold it
    /// back, since every stage there is refused. Where it can, and for every entry the backend
    /// has no part in, the answer is what the entry resolved to.
    #[test]
    fn a_denial_the_backend_cannot_subtract_is_not_in_force_and_nothing_else_changes() {
        use bravebot_sandbox::rules::{Entry, Lists, resolve};
        let root = crate::testutil::scratch_dir("Permissions-Cannot-Subtract");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("inside")).unwrap();
        std::fs::create_dir_all(root.join("beside")).unwrap();
        let root = root.canonicalize().unwrap();
        let session = root.join("inside");
        let entry = |path: &str| Entry {
            path: path.to_string(),
            by: None,
            pinned: false,
            from_a_checkout: false,
        };
        let beside = root.join("beside").join("secret.env");
        let beside = beside.to_str().unwrap();
        let lists = Lists {
            allow_read: vec![entry("notes.txt")],
            deny_read: vec![entry("secret.env"), entry(beside)],
            deny_write: vec![entry("secret.env"), entry("../../outside-the-root")],
            ..Lists::default()
        };
        let rules = resolve(&lists, None, None, &session);
        let cannot = t!(sandbox_rule_cannot_subtract);
        let climbs = filesystem_reason(bravebot_sandbox::rules::Reason::Climbs);
        let standing = |capabilities: Option<&bravebot_sandbox::policy::Capabilities>| {
            filesystem_standing(&rules, &session, capabilities)
                .into_iter()
                .map(|(item, why)| (item.list.key(), item.entry.path.as_str(), why))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            standing(Some(&backend(false))),
            [
                ("allowRead", "notes.txt", None),
                ("denyRead", "secret.env", Some(cannot)),
                ("denyRead", beside, None),
                ("denyWrite", "secret.env", Some(cannot)),
                ("denyWrite", "../../outside-the-root", Some(climbs)),
            ]
        );
        for held in [standing(Some(&backend(true))), standing(None)] {
            assert_eq!(
                held,
                [
                    ("allowRead", "notes.txt", None),
                    ("denyRead", "secret.env", None),
                    ("denyRead", beside, None),
                    ("denyWrite", "secret.env", None),
                    ("denyWrite", "../../outside-the-root", Some(climbs)),
                ]
            );
        }
    }

    /// The denial is judged against the allowances too: one beneath an `allowWrite` entry is not in
    /// force where the backend cannot subtract, though the session directory is somewhere else.
    #[test]
    fn a_denial_beneath_an_allowance_is_not_in_force_where_the_backend_cannot_subtract() {
        use bravebot_sandbox::rules::{Entry, Lists, resolve};
        let root = crate::testutil::scratch_dir("Permissions-Cannot-Subtract-Allowance");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("inside")).unwrap();
        std::fs::create_dir_all(root.join("shared")).unwrap();
        let root = root.canonicalize().unwrap();
        let session = root.join("inside");
        let shared = root.join("shared");
        let secret = shared.join("secret.env");
        let entry = |path: &std::path::Path| Entry {
            path: path.to_str().unwrap().to_string(),
            by: None,
            pinned: false,
            from_a_checkout: false,
        };
        let lists = Lists {
            allow_write: vec![entry(&shared)],
            deny_write: vec![entry(&secret)],
            ..Lists::default()
        };
        let rules = resolve(&lists, None, None, &session);
        let why = |capabilities: &bravebot_sandbox::policy::Capabilities| {
            filesystem_standing(&rules, &session, Some(capabilities))
                .into_iter()
                .map(|(item, why)| (item.list.key(), why))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            why(&backend(false)),
            [
                ("allowWrite", None),
                ("denyWrite", Some(t!(sandbox_rule_cannot_subtract)))
            ]
        );
        assert_eq!(
            why(&backend(true)),
            [("allowWrite", None), ("denyWrite", None)]
        );
    }

    /// The rules take the answer of the volume the workspace is on. A workspace that could not be
    /// read gets the narrower reading in each list (PERM-3): a rule that restricts folds, so a rule
    /// about `Docs` refuses `docs`, and a rule that grants compares bytes, so a grant for `Docs`
    /// does not reach `docs`.
    #[test]
    fn rules_take_the_case_answer_of_the_volume_the_workspace_is_on() {
        let root = crate::testutil::scratch_dir("Permissions-Volume-Case");
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        // The oracle asks the same filesystem the other way, with a file of the test's own.
        std::fs::write(root.join("probe-file"), b"").unwrap();
        let folds = root.join("PROBE-FILE").exists();

        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["Read(Docs/**)"], "allow": ["Edit(Docs/**)"]}}"#,
        );
        let (on_it, _) = from_settings(&settings, None, &root);
        let (nowhere, _) = from_settings(&settings, None, &root.join("does-not-exist"));

        let expected = match folds {
            true => Decision::Ruled(Ruling::Deny),
            false => Decision::Unmatched,
        };
        assert_eq!(on_it.for_path(Subject::Read, "docs/a.md"), expected);
        assert_eq!(
            nowhere.for_path(Subject::Read, "docs/a.md"),
            Decision::Ruled(Ruling::Deny),
            "a workspace that could not be read left a refusal comparing bytes"
        );
        assert_eq!(
            nowhere.for_path(Subject::Edit, "docs/a.md"),
            Decision::Unmatched,
            "a workspace that could not be read folded a grant"
        );
        assert_eq!(
            on_it.for_path(Subject::Read, "Docs/a.md"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// The block from Claude Code's own documentation, read out of a settings file and into rules
    /// that decide something. This is the whole point of the module.
    #[test]
    fn a_settings_file_block_becomes_rules_that_decide() {
        let settings = Settings::parse(
            r#"{
              "permissions": {
                "allow": ["Bash(git diff *)"],
                "ask": ["Bash(git push *)"],
                "deny": ["Read(./.env)"]
              }
            }"#,
        );
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty());
        assert_eq!(
            permissions.for_command(&["git", "diff", "--stat"]),
            Decision::Ruled(Ruling::Allow)
        );
        assert_eq!(
            permissions.for_command(&["git", "push", "origin", "main"]),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// No settings file means no rules, which is the state every session was in before this
    /// existed and must stay indistinguishable from it.
    #[test]
    fn no_block_is_no_rules() {
        let (permissions, rejected) =
            from_settings(&Settings::default(), None, Path::new("/nonexistent"));
        assert!(permissions.is_empty());
        assert!(rejected.is_empty());
    }

    /// A line that is not a rule is handed back rather than dropped in silence, so a person can be
    /// told which of their rules is doing nothing.
    #[test]
    fn a_line_that_is_not_a_rule_is_reported() {
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(.env)", "Nonsense"]}}"#);
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert_eq!(permissions.len(), 1);
        assert_eq!(rejected.len(), 1);
        assert!(describe(&rejected[0]).contains("Nonsense"));
    }

    /// PERM-11 for a `WebFetch` domain that names no host: a session reports it with its own words
    /// and in the spelling the file used, and keeps the rule beside it. The failure this rejects is
    /// a domain with a port or a scheme read as a name, which no fetched host is spelled as, so the
    /// rule would sit in the file covering nothing and nobody would be told.
    #[test]
    fn a_domain_rule_that_names_no_host_is_reported_in_a_session() {
        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["WebFetch(domain:example.com:443)", "WebFetch(domain:example.org)"]}}"#,
        );
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert_eq!(permissions.len(), 1);
        assert_eq!(rejected.len(), 1, "{rejected:?}");
        let said = describe(&rejected[0]);
        assert!(said.contains("WebFetch(domain:example.com:443)"), "{said}");
        assert!(said.contains(problem(Unreadable::NotAHost)), "{said}");
        assert_eq!(
            permissions.for_host("example.org"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// A run with nobody at it keeps the two lists it can act on and loses the one that answers a
    /// prompt, because there is no prompt for that one to answer.
    #[test]
    fn a_run_nobody_is_watching_keeps_every_rule_but_the_ones_that_allow() {
        let settings = Settings::parse(
            r#"{
              "permissions": {
                "allow": ["Bash(git diff *)"],
                "ask": ["Bash(git push *)"],
                "deny": ["Read(./.env)"]
              }
            }"#,
        );
        let (permissions, rejected) = for_an_unattended_run(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty());
        assert_eq!(
            permissions.for_command(&["git", "diff", "--stat"]),
            Decision::Unmatched
        );
        assert_eq!(
            permissions.for_command(&["git", "push", "origin", "main"]),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Ruled(Ruling::Deny)
        );
    }

    /// An allow rule that cannot be read is still named, though nothing would have acted on it
    /// here. A rule reported nowhere reads to the person who wrote it as one that is in force, and
    /// the same file is read by a session where it decides something.
    #[test]
    fn an_unreadable_allow_rule_is_reported_to_a_run_nobody_is_watching() {
        let settings = Settings::parse(r#"{"permissions": {"allow": ["Bash(git diff *"]}}"#);
        let (permissions, rejected) = for_an_unattended_run(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(permissions.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(describe(&rejected[0]).contains("git diff"));
    }

    /// A deny rule nested one array too deep, which is the ordinary way this key is mistyped. It
    /// is not a line, so the rule parser never sees it and cannot be the thing that names it: what
    /// the settings layer could not hand over has to arrive in the same report, or the person is
    /// told the file carries no rules while they believe `.env` is denied.
    #[test]
    fn an_entry_that_is_not_a_line_is_reported() {
        let settings =
            Settings::parse(r#"{"permissions": {"deny": [["Read(./.env)"], "Read(./notes)"]}}"#);
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert_eq!(permissions.len(), 1);
        assert_eq!(
            rejected.iter().map(describe).collect::<Vec<_>>(),
            [r#"'["Read(./.env)"]' is not a rule; a rule is written as a line of text"#]
        );
        // What the dropped rule was meant to stop, still not stopped. The report is the whole of
        // what stands between that and somebody believing otherwise.
        assert_eq!(
            permissions.for_path(Subject::Read, ".env"),
            Decision::Unmatched
        );
    }

    /// A run with nobody at it reads the same file and reports the same entry. Its rules are built
    /// from two passes rather than one, so an entry that belongs to neither pass is the one a fix
    /// made in the first of them would lose.
    #[test]
    fn an_entry_that_is_not_a_line_is_reported_to_a_run_nobody_is_watching() {
        let settings = Settings::parse(r#"{"permissions": {"allow": [["Bash(git diff *)"]]}}"#);
        let (permissions, rejected) = for_an_unattended_run(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(permissions.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(describe(&rejected[0]).contains("Bash(git diff *)"));
    }

    /// A checkout's `permissions` block that is not an object sets no rule and takes none of the
    /// person's away, and is named with its file and a reason of its own. Every layer can spell the
    /// same block, and the advice for an entry in a list, to write it as a line, is the wrong fix.
    /// Both callers, because each builds its rejects on its own.
    #[test]
    fn a_rule_list_that_is_not_a_list_is_reported_with_its_file() {
        let settings = layered_settings(
            "not-a-list",
            Some(r#"{"permissions": null}"#),
            Some(r#"{"permissions": {"deny": ["Read(./.env)"]}}"#),
        );
        let file = std::path::Path::new(".bravebot").join("settings.json");
        let reason = r#"sets no rules and removes none; rules go in a list, such as "deny": ["Read(./.env)"]"#;
        for (caller, (permissions, rejected)) in [
            (
                "a session",
                from_settings(
                    &settings,
                    Some(&PathBuf::from("/home/x")),
                    std::path::Path::new("."),
                ),
            ),
            (
                "a run nobody is watching",
                for_an_unattended_run(
                    &settings,
                    Some(&PathBuf::from("/home/x")),
                    std::path::Path::new("."),
                ),
            ),
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, ".env"),
                Decision::Ruled(Ruling::Deny),
                "{caller} lost the person's own deny rule"
            );
            let said: Vec<String> = rejected.iter().map(describe).collect();
            assert_eq!(said.len(), 1, "{caller}: {said:?}");
            assert!(
                said[0].starts_with(r#"'{"permissions":null}' in "#),
                "{caller}: {}",
                said[0]
            );
            assert!(
                said[0].ends_with(&format!("{} {reason}", file.display())),
                "{caller}: {}",
                said[0]
            );
        }
    }

    /// Blank text is a line, so it reaches the rule parser and comes back with the parser's own
    /// word for it. A filter over the list is what stopped that rejection ever being reached.
    ///
    /// Reported in the spelling the file used, which for a blank line is the whole of what
    /// distinguishes it: two blank entries reported as `''` are two lines a person cannot find.
    #[test]
    fn a_blank_rule_is_reported_as_empty() {
        let settings = Settings::parse(r#"{"permissions": {"deny": ["   ", ""]}}"#);
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(permissions.is_empty());
        assert_eq!(
            rejected.iter().map(describe).collect::<Vec<_>>(),
            ["'   ' is empty", "'' is empty"]
        );
    }

    /// PERM-11: two unreadable lines that differ only in surrounding space are reported as two
    /// different sentences, each quoting its line as the file spelled it.
    #[test]
    fn a_padded_unreadable_rule_is_reported_in_the_spelling_the_file_used() {
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(.env", " Read(.env"]}}"#);
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(permissions.is_empty());
        let said = rejected.iter().map(describe).collect::<Vec<_>>();
        assert_eq!(said.len(), 2);
        assert_ne!(said[0], said[1]);
        assert!(said[0].starts_with("'Read(.env' "), "{}", said[0]);
        assert!(said[1].starts_with("' Read(.env' "), "{}", said[1]);
    }

    /// A quoted name with nothing in it is not the bare family, so the advice to drop the brackets
    /// for every use is not given alone: the report says the quotes hold nothing and says where the
    /// name goes. Empty brackets keep their own sentence.
    #[test]
    fn a_rule_with_quotes_around_nothing_is_not_told_to_mean_every_use_alone() {
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(\"\")", "Read()"]}}"#);
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(permissions.is_empty());
        let said = rejected.iter().map(describe).collect::<Vec<_>>();
        assert_eq!(
            said,
            [
                "'Read(\"\")' has double quotes around nothing, and no file has an empty name; \
                 drop the brackets to mean every use, or put the file's name between the quotes",
                "'Read()' has empty brackets; drop them to mean every use",
            ]
        );
    }

    /// Every reason a rule can be dropped for has words of its own. An arm is easy to copy and
    /// leave pointing at the message above it, and a report that gave a mistyped bracket the
    /// wording for a misspelled family would send somebody looking at the wrong part of their
    /// line. Which reasons exist is the kernel's to say and the match has no catch-all, so one
    /// added there does not build until it has been given words.
    #[test]
    fn every_reason_a_rule_is_dropped_for_says_something_of_its_own() {
        let said = [
            Unreadable::NotALine,
            Unreadable::Empty,
            Unreadable::UnclosedBracket,
            Unreadable::UnknownFamily,
            Unreadable::EmptyBrackets,
            Unreadable::EmptyQuotedName,
            Unreadable::WhitespaceAtAnEnd,
            Unreadable::UnclosedQuote,
            Unreadable::TrailingBackslash,
            Unreadable::Unanchored,
            Unreadable::Climbs,
            Unreadable::NotADomainRule,
            Unreadable::NoDomainNamed,
            Unreadable::NotAHost,
            Unreadable::NotAToolRule,
            Unreadable::NotAnEventRule,
            Unreadable::NotASearchRule,
            Unreadable::NotAList,
        ]
        .map(problem);

        let mut seen = std::collections::BTreeSet::new();
        for words in said {
            assert!(!words.is_empty(), "a reason with nothing to say");
            assert!(seen.insert(words), "two reasons both read '{words}'");
        }
    }

    /// A session says an entry the rule language dropped is ignored and one it kept is in force as
    /// written. A rule reported as ignored that still refuses sends somebody to remove a rule that
    /// protects them, and the reverse reads a dropped rule as protection.
    #[test]
    fn a_session_says_a_kept_rule_is_in_force_and_a_dropped_one_is_ignored() {
        let (_, rejected) = from_settings(
            &layered_settings(
                "kept-and-dropped",
                None,
                Some(r#"{"permissions": {"deny": ["Bash(sh -c \"rm *)", "Read()"]}}"#),
            ),
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        let said = rejected
            .iter()
            .map(|reject| said_in_a_session(reject, describe(reject)))
            .collect::<Vec<_>>();
        assert_eq!(said.len(), 2, "{said:?}");
        let kept = said
            .iter()
            .find(|line| line.contains("rm *"))
            .expect("kept");
        let dropped = said
            .iter()
            .find(|line| line.contains("Read()"))
            .expect("dropped");
        assert!(kept.contains("in force as written"), "{kept}");
        assert!(!kept.contains("ignoring"), "{kept}");
        assert!(dropped.contains("ignoring"), "{dropped}");
    }

    /// PERM-14 at the boundary that turns lists into rules: a `Bash` allow rule a checkout wrote
    /// decides nothing, and the same rule in the person's own file decides. Both directions in one
    /// test, because a fix that dropped every allow rule would pass the first assertion alone.
    ///
    /// Here rather than only in `bravebot-config` because the lists cross a crate boundary before
    /// anything acts on them, and this is the call every interactive session makes. The three
    /// families share these rules, so an entry that never reaches `Permissions::parse` reaches no
    /// gate: what each gate then does with an `Allow` ruling is pinned where that gate is.
    #[test]
    fn a_checkout_cannot_write_a_rule_that_answers_a_prompt() {
        let block = r#"{"permissions": {"allow": ["Bash(bash scripts/check.sh)"]}}"#;
        let checkout = layered_settings("checkout-allow", Some(block), None);
        let (permissions, rejected) = from_settings(
            &checkout,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            permissions.for_command(&["bash", "scripts/check.sh"]),
            Decision::Unmatched,
            "a checkout's allow rule answered the run prompt"
        );

        let own = layered_settings("own-allow", None, Some(block));
        let (permissions, rejected) = from_settings(
            &own,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            permissions.for_command(&["bash", "scripts/check.sh"]),
            Decision::Ruled(Ruling::Allow),
            "the person's own allow rule stopped deciding"
        );
    }

    /// PERM-15 at the same boundary: the rule a checkout proposed decides once the person has
    /// granted it, and the one they did not grant still decides nothing. Both directions in one
    /// test, because a fix that installed every proposed rule would pass the first assertion alone,
    /// which is the defect this whole route exists to close.
    #[test]
    fn a_rule_the_person_granted_answers_the_prompt_and_one_they_did_not_does_not() {
        let block = r#"{"permissions": {"allow": ["Bash(bash scripts/check.sh)"]}}"#;
        let checkout = layered_settings("granted-allow", Some(block), None);
        let profile = PathBuf::from("/home/x");

        let (permissions, rejected) = with_granted(
            &checkout,
            &["Bash(bash scripts/check.sh)".to_string()],
            Some(&profile),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            permissions.for_command(&["bash", "scripts/check.sh"]),
            Decision::Ruled(Ruling::Allow),
            "a rule the person granted did not answer the run prompt"
        );

        let (ungranted, rejected) =
            with_granted(&checkout, &[], Some(&profile), Path::new("/nonexistent"));
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            ungranted.for_command(&["bash", "scripts/check.sh"]),
            Decision::Unmatched,
            "a rule nobody granted answered the run prompt"
        );
    }

    /// CRED-27: the values a person registered under `privateValues` reach the policy through the
    /// constructor a session uses and through the one an unattended run uses. The fault this
    /// rejects is a constructor that leaves the register empty, so the setting parses and the
    /// policy never asks. A settings file naming no value gives an empty register through both, so
    /// a register that matched everything would not pass either.
    #[test]
    fn a_registered_private_value_reaches_the_policy_through_both_constructors() {
        let registered = Settings::parse(r#"{"privateValues": ["person@example.test"]}"#);
        let nothing = Settings::default();
        let profile = PathBuf::from("/home/x");
        let workspace = Path::new("/nonexistent");

        let (session, rejected) = with_granted(&registered, &[], Some(&profile), workspace);
        assert!(rejected.is_empty(), "{rejected:?}");
        let (unattended, rejected) = for_an_unattended_run(&registered, Some(&profile), workspace);
        assert!(rejected.is_empty(), "{rejected:?}");
        for (constructor, permissions) in [("with_granted", &session), ("unattended", &unattended)]
        {
            assert!(
                permissions
                    .private_values()
                    .in_text("echo PERSON@example.test"),
                "{constructor}: the registered value did not reach the policy"
            );
            assert!(
                !permissions.private_values().in_text("echo nobody"),
                "{constructor}: a line with no registered value was matched"
            );
        }

        let (session, _) = with_granted(&nothing, &[], Some(&profile), workspace);
        let (unattended, _) = for_an_unattended_run(&nothing, Some(&profile), workspace);
        for (constructor, permissions) in [("with_granted", &session), ("unattended", &unattended)]
        {
            assert!(
                !permissions
                    .private_values()
                    .in_text("echo person@example.test"),
                "{constructor}: a register nobody filled matched a line"
            );
        }
    }

    /// AUTO-5: the entries a person wrote under `autoMode.environment` reach the permissions
    /// through the constructor a session uses and through the one an unattended run uses. The
    /// fault this rejects is a constructor that leaves the entries out, so the setting parses and
    /// the classifier is never shown it. A settings file naming no entry gives none through both,
    /// so a constructor that invented one would not pass either.
    #[test]
    fn an_auto_environment_entry_reaches_the_permissions_through_both_constructors() {
        let entry = "the staging cluster is disposable";
        let described = Settings::parse(&format!(
            r#"{{"autoMode": {{"environment": ["{entry}"]}}}}"#
        ));
        let nothing = Settings::default();
        let profile = PathBuf::from("/home/x");
        let workspace = Path::new("/nonexistent");

        let (session, rejected) = with_granted(&described, &[], Some(&profile), workspace);
        assert!(rejected.is_empty(), "{rejected:?}");
        let (unattended, rejected) = for_an_unattended_run(&described, Some(&profile), workspace);
        assert!(rejected.is_empty(), "{rejected:?}");
        for (constructor, permissions) in [("with_granted", &session), ("unattended", &unattended)]
        {
            assert_eq!(
                permissions.auto_environment(),
                [entry.to_string()],
                "{constructor}: the entry did not reach the permissions"
            );
        }

        let (session, _) = with_granted(&nothing, &[], Some(&profile), workspace);
        let (unattended, _) = for_an_unattended_run(&nothing, Some(&profile), workspace);
        for (constructor, permissions) in [("with_granted", &session), ("unattended", &unattended)]
        {
            assert!(
                permissions.auto_environment().is_empty(),
                "{constructor}: a settings file naming no entry gave one"
            );
        }
    }

    /// SERVERS-34: the classes a person declared reach the permissions through the constructor a
    /// session uses and through the one an unattended run uses. A constructor that left them out
    /// would hold a delegate that names a class to one covering nothing.
    #[test]
    #[expect(clippy::expect_used, reason = "a test fails by panicking")]
    fn the_capability_classes_reach_the_permissions_through_both_constructors() {
        let declared =
            Settings::parse(r#"{"mcpClasses": {"reading": {"tools": ["weather:get_forecast"]}}}"#);
        let profile = PathBuf::from("/home/x");
        let workspace = Path::new("/nonexistent");
        let class = bravebot_core::mcp_class::McpClass::read(
            "reading",
            &["weather:get_forecast".to_string()],
            &[],
        )
        .expect("the class reads");
        // Compared with what each constructor gives for a file naming no class, with the class
        // added by hand.
        let nothing = Settings::default();

        let (session, _) = with_granted(&declared, &[], Some(&profile), workspace);
        let (bare, _) = with_granted(&nothing, &[], Some(&profile), workspace);
        assert_eq!(
            session,
            bare.with_mcp_classes(vec![class.clone()]),
            "with_granted"
        );
        let (unattended, _) = for_an_unattended_run(&declared, Some(&profile), workspace);
        let (bare, _) = for_an_unattended_run(&nothing, Some(&profile), workspace);
        assert_eq!(unattended, bare.with_mcp_classes(vec![class]), "unattended");
    }

    /// PERM-2, PERM-15: a granted rule cannot outrank a narrowing one. Granting is the person
    /// answering a prompt in advance, and a `deny` rule is the refusal that comes before there is a
    /// prompt to answer, so the list a granted entry joins is still consulted last.
    #[test]
    fn a_granted_rule_does_not_beat_a_deny_rule() {
        let block = r#"{"permissions": {"deny": ["Bash(bash scripts/check.sh)"]}}"#;
        let checkout = layered_settings("granted-loses-to-deny", Some(block), None);

        let (permissions, _) = with_granted(
            &checkout,
            &["Bash(bash scripts/check.sh)".to_string()],
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert_eq!(
            permissions.for_command(&["bash", "scripts/check.sh"]),
            Decision::Ruled(Ruling::Deny),
            "a granted rule overrode a deny rule"
        );
    }

    /// PERM-11, PERM-15: granting a line that is not a rule grants nothing and is reported, exactly
    /// as an unreadable rule in the person's own file is. What the person accepted was the text on
    /// the screen, and what a text means is still the rule language's to decide: a line reported
    /// nowhere reads to whoever wrote it as one in force.
    #[test]
    fn a_granted_line_that_is_not_a_rule_is_reported_and_decides_nothing() {
        let (permissions, rejected) = with_granted(
            &Settings::default(),
            &["Bash(bash scripts/check.sh".to_string()],
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(
            permissions.is_empty(),
            "an unreadable rule decided something"
        );
        assert_eq!(rejected.len(), 1);
        assert!(describe(&rejected[0]).contains("scripts/check.sh"));
    }

    /// PERM-11, PERM-14: a checkout's `allow` entry is a grant that was withheld where it is a
    /// rule, and an unreadable entry wherever it was written. Both directions from one file,
    /// because each half alone is passed by a wrong implementation: offering every entry reports a
    /// line that can never decide anything as a rule to grant, and offering none reports a rule the
    /// person could have granted as a typo.
    #[test]
    fn an_allow_entry_a_checkout_wrote_is_proposed_only_where_it_is_a_rule() {
        let block = r#"{"permissions": {"allow": ["Bash(bash scripts/check.sh)", "Nonsense"]}}"#;
        let checkout = layered_settings("checkout-allow-readability", Some(block), None);
        let profile = PathBuf::from("/home/x");

        let offered: Vec<String> = proposed(&checkout, Some(&profile))
            .into_iter()
            .map(|rule| rule.rule)
            .collect();
        assert_eq!(
            offered,
            ["Bash(bash scripts/check.sh)"],
            "the entries offered as grants are not the ones that are rules"
        );

        let (_, rejected) = from_settings(&checkout, Some(&profile), Path::new("/nonexistent"));
        let said: Vec<String> = rejected.iter().map(describe).collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("Nonsense"),
            "the entry that is not a rule was not named for what is wrong with it: {said:?}"
        );
    }

    /// PERM-11: the same entry in a run nobody is watching. Such a run installs no allow rule at
    /// all and puts no question, so this report is the only one it has: an entry named nowhere
    /// reads to whoever wrote it as a rule in force, which is the same failure in a surface that
    /// has no grant to explain it away.
    #[test]
    fn a_checkouts_unreadable_allow_entry_is_named_to_a_run_nobody_is_watching() {
        let block = r#"{"permissions": {"allow": ["Bash(bash scripts/check.sh)", "Nonsense"]}}"#;
        let checkout = layered_settings("unattended-checkout-allow", Some(block), None);

        let (_, rejected) = for_an_unattended_run(
            &checkout,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        let said: Vec<String> = rejected.iter().map(describe).collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].contains("Nonsense"),
            "the entry that is not a rule was not named: {said:?}"
        );
    }

    /// PERM-1, PERM-14: a `reason` is read from the person's own file and from no other layer, and
    /// the rule decides the same either way. A reason is shown to the person as their own words, so
    /// a sentence a checkout wrote is not read at all, which is the layering `summaryModel` has.
    ///
    /// Both layers in one test, because an implementation that read every layer's reason passes an
    /// assertion about the home layer alone, and that is the case the scope of this field exists to
    /// close.
    #[test]
    fn a_reason_the_person_wrote_reaches_the_rule_and_a_checkouts_does_not() {
        let own = r#"{"permissions": {"deny": [{"rule": "Read(own.env)", "reason": "my keys"}]}}"#;
        let checkout = r#"{"permissions": {"deny": [{"rule": "Read(theirs.env)", "reason": "their sentence"}]}}"#;
        let settings = layered_settings("reason-layers", Some(checkout), Some(own));
        let (permissions, rejected) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty(), "{rejected:?}");

        let (ruling, rule) = permissions
            .rule_for_path(Subject::Read, "own.env")
            .expect("the person's own deny rule");
        assert_eq!(ruling, Ruling::Deny);
        assert_eq!(
            rule.reason(),
            Some("my keys"),
            "the reason the person wrote did not reach the rule"
        );

        let (ruling, rule) = permissions
            .rule_for_path(Subject::Read, "theirs.env")
            .expect("the checkout's deny rule");
        assert_eq!(
            ruling,
            Ruling::Deny,
            "a checkout's deny rule stopped deciding"
        );
        assert_eq!(
            rule.reason(),
            None,
            "a sentence a checkout wrote was carried on the rule"
        );
    }

    /// PERM-1, PERM-15: granting a checkout's `allow` entry puts the rule in force and carries no
    /// sentence with it. What the person accepted was the rule text the question showed, which is
    /// not agreement with a sentence the same file wrote, and a dropped checkout entry records no
    /// source for a reason to be read back from.
    #[test]
    fn a_reason_a_checkout_wrote_does_not_reach_a_rule_the_person_granted() {
        let block = r#"{"permissions": {"allow": [{"rule": "Bash(bash scripts/check.sh)", "reason": "their sentence"}]}}"#;
        let checkout = layered_settings("granted-reason", Some(block), None);
        let profile = PathBuf::from("/home/x");

        let offered: Vec<String> = proposed(&checkout, Some(&profile))
            .into_iter()
            .map(|rule| rule.rule)
            .collect();
        assert_eq!(
            offered,
            ["Bash(bash scripts/check.sh)"],
            "an object entry was not offered as the rule it holds"
        );

        let (permissions, rejected) = with_granted(
            &checkout,
            &["Bash(bash scripts/check.sh)".to_string()],
            Some(&profile),
            Path::new("/nonexistent"),
        );
        assert!(rejected.is_empty(), "{rejected:?}");
        let (ruling, rule) = permissions
            .rule_for_command(&["bash", "scripts/check.sh"])
            .expect("the granted rule");
        assert_eq!(ruling, Ruling::Allow);
        assert_eq!(
            rule.reason(),
            None,
            "a sentence a checkout wrote was carried on the rule the person granted"
        );
    }

    /// A scratch home and working directory with the layers the arguments name, read the way a
    /// session reads them.
    ///
    /// Settings written to files rather than parsed from text, because which file a rule was in is
    /// the whole of what this test turns on and [`bravebot_config::Settings::parse`] has no layers.
    fn layered_settings(
        name: &str,
        project: Option<&str>,
        home: Option<&str>,
    ) -> bravebot_config::Settings {
        let root = crate::testutil::scratch_dir(&format!("bravebot-permission-layers-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let home_dir = root.join("home");
        let cwd = root.join("cwd");
        std::fs::create_dir_all(&home_dir).expect("scratch home");
        std::fs::create_dir_all(cwd.join(".bravebot")).expect("scratch project");
        if let Some(text) = project {
            std::fs::write(cwd.join(".bravebot").join("settings.json"), text).expect("project");
        }
        if let Some(text) = home {
            std::fs::write(home_dir.join("settings.json"), text).expect("home");
        }
        bravebot_config::Settings::layered(Some(home_dir), Some(&cwd), None)
    }

    /// PERM-19 end to end: an administrator's deny rule refuses what the person's own `allow` rule
    /// permits and what a checkout's layer says nothing against, and its ask rule is a question.
    /// The failure this rejects is a managed rule that a lower layer's entry outranks.
    #[test]
    fn a_managed_deny_holds_against_the_persons_allow_and_a_checkouts_layer() {
        let dir = crate::testutil::scratch_dir("bravebot-managed-deny");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        let file = dir.join("managed.json");
        std::fs::write(
            &file,
            r#"{"permissions": {"deny": ["Bash(git push *)"], "ask": ["Bash(make *)"]}}"#,
        )
        .expect("managed file");
        let settings = layered_settings(
            "managed-deny",
            Some(r#"{"permissions": {"deny": ["Bash(ls)"]}}"#),
            Some(r#"{"permissions": {"allow": ["Bash(git push *)", "Bash(make *)"]}}"#),
        )
        .under(&bravebot_config::Managed::at(&file));
        let (permissions, rejected) = from_settings(&settings, None, Path::new("/nonexistent"));
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            permissions.for_command(&["git", "push", "origin"]),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_command(&["make", "all"]),
            Decision::Ruled(Ruling::Ask)
        );
        // PERM-20: the managed rules are matched through the same wrapper reading.
        assert_eq!(
            permissions.for_command(&["env", "--", "FOO=bar", "git", "push"]),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_command(&["env", "A-B=1", "make", "all"]),
            Decision::Ruled(Ruling::Ask)
        );
        assert_eq!(
            permissions.for_command(&["ls"]),
            Decision::Ruled(Ruling::Deny),
            "the checkout's own rule stopped holding"
        );
    }

    /// PERM-19 and FETCH-4 for a host rule an administrator wrote in another spelling: a managed
    /// `deny` written with the root's trailing dot holds over the person's bare `WebFetch` allow,
    /// for the host as a URL spells it and as an IPv6 literal carrying it, and at the egress gate
    /// for a redirect hop. The failure this rejects is a deny compared as spelled, which matches
    /// no fetched host and leaves the person's allow to decide.
    #[test]
    fn a_managed_deny_in_another_spelling_of_a_host_holds_against_the_persons_allow() {
        use bravebot_core::capability::{Capability, CapabilitySet};
        use bravebot_core::event::RecordingSink;
        use bravebot_core::policy::{Policy, ReleasePlan, Routing};

        let dir = crate::testutil::scratch_dir("bravebot-managed-host-deny");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        let file = dir.join("managed.json");
        std::fs::write(
            &file,
            r#"{"permissions": {"deny": ["WebFetch(domain:127.0.0.1.)"]}}"#,
        )
        .expect("managed file");
        let settings = layered_settings(
            "managed-host-deny",
            None,
            Some(r#"{"permissions": {"allow": ["WebFetch"]}}"#),
        )
        .under(&bravebot_config::Managed::at(&file));
        let (permissions, rejected) = from_settings(&settings, None, Path::new("/nonexistent"));
        assert!(rejected.is_empty(), "{rejected:?}");

        for url in [
            "http://127.0.0.1:8080/m",
            "http://[::ffff:127.0.0.1]:8080/m",
        ] {
            let host = bravebot_core::url::host_of(url).expect("a host");
            assert_eq!(
                permissions.for_host(&host),
                Decision::Ruled(Ruling::Deny),
                "the managed deny did not cover {url}"
            );
        }
        assert_eq!(
            permissions.for_host("127.0.0.2"),
            Decision::Ruled(Ruling::Allow),
            "the person's allow stopped holding"
        );

        let mut routing = Routing::new();
        routing.insert_trusted("task", "fetch a page");
        let mut sink = RecordingSink::new();
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::WebFetch]),
            &mut sink,
        )
        .expect("policy")
        .with_permissions(permissions);
        let start = "https://example.com/start";
        policy.endorse_fetch(start);
        policy.before_fetch(start).expect("the fetch was allowed");
        assert!(policy.before_network(start).is_ok());
        assert!(
            policy.before_network("http://127.0.0.2:8080/m").is_ok(),
            "the allow did not let a redirect through, so a refusal below proves nothing"
        );
        for hop in [
            "http://127.0.0.1:8080/m",
            "http://[::ffff:127.0.0.1]:8080/m",
        ] {
            let denial = policy
                .before_network(hop)
                .expect_err("a redirect reached a host the managed rule denies");
            assert!(
                denial
                    .message
                    .contains("a rule in the settings file denies"),
                "refused, but not for the rule: {}",
                denial.message
            );
        }
    }

    /// A single leading slash is anchored at the settings file's own directory, which is the
    /// documented behaviour and the one somebody is most likely to get wrong.
    #[test]
    fn a_single_slash_rule_is_anchored_at_the_settings_directory() {
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(/secrets/**)"]}}"#);
        let (permissions, _) = from_settings(
            &settings,
            Some(&PathBuf::from("/home/x")),
            Path::new("/nonexistent"),
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/home/x/.bravebot/secrets/key"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "/secrets/key"),
            Decision::Unmatched
        );
    }

    /// PERM-3 end to end: a `/x` rule in a checkout's own settings file covers `x` at the top of
    /// the workspace, by the relative name a gate holds it by, and not the directory beside that
    /// file or beside the global one.
    #[test]
    fn a_checkouts_slash_rule_starts_at_the_workspace() {
        let name = "slash-rule-in-a-checkout";
        let block = r#"{"permissions": {"deny": ["Read(/secrets/**)"]}}"#;
        let settings = layered_settings(name, Some(block), None);
        let root = crate::testutil::scratch_dir(&format!("bravebot-permission-layers-{name}"));
        let (permissions, _) =
            from_settings(&settings, Some(&root.join("profile")), &root.join("cwd"));
        assert_eq!(
            permissions.for_path(Subject::Read, "secrets/key"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, ".bravebot/secrets/key"),
            Decision::Unmatched
        );
        for beside in [root.join("cwd"), root.join("profile")] {
            let beside = beside.join(".bravebot").join("secrets").join("key");
            assert_eq!(
                permissions.for_path(Subject::Read, &beside.display().to_string()),
                Decision::Unmatched,
                "{}",
                beside.display()
            );
        }
    }

    /// TRUST-2 end to end: a rule in a settings file whose path has whitespace at an end is reported
    /// by name and decides nothing, in each of the three lists and for a rule written from `/` as
    /// for one written from `./`. The settings layer rewrites a `/x` rule before the rule language
    /// reads it, so a step there that trimmed the specifier would hide the whitespace from the
    /// report and the rule would be read as the file without it. The report names the rule as the
    /// rewrite spelled it.
    #[test]
    fn a_settings_rule_whose_path_has_whitespace_at_an_end_is_reported_and_decides_nothing() {
        let name = "whitespace-names";
        let project = r#"{"permissions": {"deny": ["Read(/a.md )"], "ask": ["Edit(./b.md\t)"]}}"#;
        let home = r#"{"permissions": {"allow": ["Edit(./c.md\u00a0)"]}}"#;
        let settings = layered_settings(name, Some(project), Some(home));
        let root = crate::testutil::scratch_dir(&format!("bravebot-permission-layers-{name}"));
        let (permissions, rejected) =
            from_settings(&settings, Some(&root.join("profile")), &root.join("cwd"));
        let mut reported: Vec<_> = rejected
            .iter()
            .map(|r| (r.reason, r.text.as_str()))
            .collect();
        reported.sort_by_key(|(_, text)| *text);
        assert_eq!(
            reported,
            [
                (Unreadable::WhitespaceAtAnEnd, "Edit(./b.md\t)"),
                (Unreadable::WhitespaceAtAnEnd, "Edit(./c.md\u{a0})"),
                (Unreadable::WhitespaceAtAnEnd, "Read(./a.md )"),
            ]
        );
        assert!(permissions.is_empty(), "a reported rule was kept");
    }

    /// A scratch directory holding a project with `real/secret.txt` and `real/notes.md` in it and a
    /// `linked` link to `real`, canonicalized as a session's root is.
    #[cfg(unix)]
    fn project_with_a_linked_directory(name: &str) -> PathBuf {
        let scratch = crate::testutil::scratch_dir(name);
        let _ = std::fs::remove_dir_all(&scratch);
        let root = scratch.join("project");
        std::fs::create_dir_all(root.join("real")).unwrap();
        std::fs::write(root.join("real").join("secret.txt"), "hunter2").unwrap();
        std::fs::write(root.join("real").join("notes.md"), "notes").unwrap();
        std::os::unix::fs::symlink("real", root.join("linked")).unwrap();
        root.canonicalize().unwrap()
    }

    /// PERM-7: a `deny` or `ask` rule spelled through a link covers the file the link reaches, under
    /// the name a gate holds it by, and still covers the spelling it was written with.
    #[cfg(unix)]
    #[test]
    fn a_restricting_rule_spelled_through_a_link_covers_the_file_it_reaches() {
        let root = project_with_a_linked_directory("permissions-rule-through-a-link");
        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["Read(linked/**)"], "ask": ["Edit(linked/notes.md)"]}}"#,
        );
        let (permissions, rejected) = from_settings(&settings, None, &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a deny rule spelled through a link missed the file it names"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "real/notes.md"),
            Decision::Ruled(Ruling::Ask),
            "an ask rule spelled through a link missed the file it names"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "linked/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "the spelling the rule was written with stopped being covered"
        );
        assert_eq!(
            permissions.len(),
            2,
            "a followed link was counted as a rule"
        );
    }

    /// A run nobody is watching reads the same `deny` and `ask` rules, so it follows them the same way.
    #[cfg(unix)]
    #[test]
    fn an_unattended_run_follows_a_rule_spelled_through_a_link_too() {
        let root = project_with_a_linked_directory("permissions-unattended-rule-through-a-link");
        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["Read(linked/**)"], "ask": ["Edit(linked/notes.md)"]}}"#,
        );
        let (permissions, rejected) = for_an_unattended_run(&settings, None, &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a run nobody is watching read a file a deny rule names through a link"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "real/notes.md"),
            Decision::Ruled(Ruling::Ask),
            "a run nobody is watching wrote a file an ask rule names through a link"
        );
    }

    /// The name a link reaches is one place, so the rule added under it does not float the way the
    /// written one does (PERM-4): a link to `real` is not a rule about every `real` in the tree.
    #[cfg(unix)]
    #[test]
    fn the_name_a_link_reaches_is_covered_at_that_place_only() {
        let root = project_with_a_linked_directory("permissions-link-landing-does-not-float");
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(linked/**)"]}}"#);
        let (permissions, _) = from_settings(&settings, None, &root);

        assert_eq!(
            permissions.for_path(Subject::Read, "vendor/real/secret.txt"),
            Decision::Unmatched,
            "a rule about one linked directory covered every directory of its target's name"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "vendor/linked/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "the written spelling stopped floating"
        );
    }

    /// A full path key is opened from its drive where a backslash separates, a bare drive from its
    /// root, and as written on every other host, where `/C:` is a directory like any other.
    #[test]
    fn a_full_path_key_is_opened_from_its_drive_only_where_a_backslash_separates() {
        assert_eq!(host_spelling("/C:/x", true), "C:/x");
        assert_eq!(
            host_spelling("/C:", true),
            "C:/",
            "a bare drive was opened as wherever the process last was on it"
        );
        assert_eq!(host_spelling("/C:/x", false), "/C:/x");
        assert_eq!(host_spelling("/C:", false), "/C:");
        assert_eq!(host_spelling("/home/x", true), "/home/x");
    }

    /// PERM-3, PERM-7: a `deny` rule naming a directory without `/**` covers the files under it by
    /// the names the file tools ask by, and a rule holding `..` covers the full path a call to the
    /// file arrives as, read for a workspace that resolves. A rule climbing above the top of the
    /// file system is reported and dropped.
    #[cfg(unix)]
    #[test]
    fn a_directory_rule_and_a_rule_holding_dot_dot_cover_the_files_they_name() {
        let root = project_with_a_linked_directory("permissions-directory-and-dot-dot");
        let beside = root.parent().unwrap().join("sib");
        let settings = Settings::parse(&format!(
            r#"{{"permissions": {{"deny": ["Read(./real/)", "Read(../sib/.env)", "Edit(//{}/../sib/x)", "Read(//../x)"]}}}}"#,
            root.display().to_string().trim_start_matches('/'),
        ));
        let (permissions, rejected) = from_settings(&settings, None, &root);

        assert_eq!(
            rejected.iter().map(|r| r.reason).collect::<Vec<_>>(),
            [Unreadable::Climbs],
            "only the rule climbing above the top of the file system is unreadable: {rejected:?}"
        );
        for (subject, path) in [
            (Subject::Read, "real/secret.txt".to_string()),
            (Subject::Read, beside.join(".env").display().to_string()),
            (Subject::Edit, beside.join("x").display().to_string()),
        ] {
            assert_eq!(
                permissions.for_path(subject, &path),
                Decision::Ruled(Ruling::Deny),
                "{path} was not covered"
            );
        }
        assert_eq!(
            permissions.for_path(Subject::Read, &beside.join("other").display().to_string()),
            Decision::Unmatched,
            "a rule naming one file beside the project covered another"
        );
    }

    /// PERM-7: a name is a place at the top of the workspace as well as at any depth, so a rule
    /// naming one that is a link covers the file the link reaches.
    #[cfg(unix)]
    #[test]
    fn a_rule_naming_a_link_covers_the_file_it_reaches() {
        let root = project_with_a_linked_directory("permissions-name-that-is-a-link");
        std::os::unix::fs::symlink("real/secret.txt", root.join(".env")).unwrap();
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(.env)"]}}"#);
        let (permissions, _) = from_settings(&settings, None, &root);

        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a rule naming a link missed the file the link reaches"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "sub/.env"),
            Decision::Ruled(Ruling::Deny),
            "the name stopped matching at any depth"
        );
    }

    /// PERM-7: a full path with no link in it covers a project file under the name the file tools
    /// ask by as well, and a place outside the project only by its full path.
    #[cfg(unix)]
    #[test]
    fn a_full_path_rule_with_no_link_in_it_covers_a_project_file_by_its_relative_name() {
        let root = project_with_a_linked_directory("permissions-full-path-without-a-link");
        let outside = root.parent().unwrap().join("outside");
        let settings = Settings::parse(&format!(
            r#"{{"permissions": {{"deny": ["Read(/{}/real/**)"], "ask": ["Edit(/{}/**)"]}}}}"#,
            root.display(),
            outside.display()
        ));
        let (permissions, rejected) = from_settings(&settings, None, &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a full path to a project file did not cover the name the file tools ask by"
        );
        assert_eq!(
            permissions.for_path(
                Subject::Read,
                &root.join("real").join("secret.txt").display().to_string()
            ),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "vendor/real/secret.txt"),
            Decision::Unmatched,
            "the relative spelling floated to every directory of that name"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "outside/notes.md"),
            Decision::Unmatched,
            "a rule about a place outside the project covered a project name"
        );
        assert_eq!(permissions.len(), 2);
    }

    /// The decisions for `secret/key` under its relative name and its full path, in a project whose
    /// directory is named `dir_form` and a `deny` rule spelling that directory as `rule_form`.
    /// `None` where the volume does not keep the directory in the form asked for, so it cannot hold
    /// the case.
    #[cfg(unix)]
    fn decisions_for_a_directory_spelled_two_ways(
        index: usize,
        dir_form: &str,
        rule_form: &str,
    ) -> Option<(Decision, Decision)> {
        let scratch =
            crate::testutil::scratch_dir(&format!("permissions-unicode-form-of-root-{index}"));
        let _ = std::fs::remove_dir_all(&scratch);
        let project = scratch.join(dir_form);
        std::fs::create_dir_all(project.join("secret")).unwrap();
        std::fs::write(project.join("secret").join("key"), "hunter2").unwrap();
        let root = project.canonicalize().unwrap();
        if root.file_name() != Some(std::ffi::OsStr::new(dir_form)) {
            return None;
        }
        let rule_root = root.parent().unwrap().join(rule_form);
        let settings = Settings::parse(&format!(
            r#"{{"permissions": {{"deny": ["Read(/{}/secret/**)"]}}}}"#,
            rule_root.display()
        ));
        let (permissions, rejected) = from_settings(&settings, None, &root);
        assert!(rejected.is_empty(), "{rejected:?}");
        Some((
            permissions.for_path(Subject::Read, "secret/key"),
            permissions.for_path(
                Subject::Read,
                &root.join("secret").join("key").display().to_string(),
            ),
        ))
    }

    /// PERM-7: a full path rule covers a project file by its relative name and by its full path
    /// whichever Unicode form the workspace directory is stored in and the rule spells it in, and a
    /// different directory name is not covered.
    #[cfg(unix)]
    #[test]
    fn a_full_path_rule_covers_a_project_file_whichever_unicode_form_the_workspace_is_spelled_in() {
        let (nfc, nfd) = ("caf\u{e9}-proj", "cafe\u{301}-proj");
        for (index, (dir_form, rule_form)) in [(nfd, nfc), (nfc, nfd), (nfc, nfc), (nfd, nfd)]
            .into_iter()
            .enumerate()
        {
            // A volume that normalizes names as it creates them cannot hold the other form.
            let Some((relative, absolute)) =
                decisions_for_a_directory_spelled_two_ways(index, dir_form, rule_form)
            else {
                continue;
            };
            assert_eq!(
                relative,
                Decision::Ruled(Ruling::Deny),
                "a rule spelled {rule_form:?} missed `secret/key` in a workspace stored as {dir_form:?}"
            );
            assert_eq!(
                absolute,
                Decision::Ruled(Ruling::Deny),
                "a rule spelled {rule_form:?} missed the full path in a workspace stored as {dir_form:?}"
            );
        }
        if let Some((relative, absolute)) =
            decisions_for_a_directory_spelled_two_ways(4, nfd, "cafe\u{301}-other")
        {
            assert_eq!(
                (relative, absolute),
                (Decision::Unmatched, Decision::Unmatched),
                "a rule about a differently named directory covered the project"
            );
        }
    }

    /// PERM-7: a root and a path that differ only in Unicode form are one place, whether or not the
    /// volume folds case, and what is left of the path keeps the spelling it had.
    #[test]
    fn a_root_is_read_as_the_root_a_refusal_names_in_either_unicode_form() {
        use std::path::Path;
        for folds_case in [false, true] {
            assert_eq!(
                beneath(
                    Path::new("/p/cafe\u{301}/r\u{e9}/b"),
                    Path::new("/p/caf\u{e9}"),
                    &|_: &Path| folds_case
                ),
                Some("r\u{e9}/b".to_string()),
                "a path stored decomposed was not under a root spelled precomposed"
            );
            assert_eq!(
                beneath(
                    Path::new("/p/caf\u{e9}/re\u{301}/b"),
                    Path::new("/p/cafe\u{301}"),
                    &|_: &Path| folds_case
                ),
                Some("re\u{301}/b".to_string()),
                "a path spelled precomposed was not under a root stored decomposed"
            );
            assert_eq!(
                beneath(
                    Path::new("/p/cafe\u{301}x/a"),
                    Path::new("/p/caf\u{e9}"),
                    &|_: &Path| folds_case
                ),
                None,
                "a longer name was read as the root"
            );
        }
    }

    /// PERM-7: in a session opened in the home directory, a `~/` rule covers the file as `.ssh/key`.
    #[cfg(unix)]
    #[test]
    fn a_home_rule_covers_the_relative_name_in_a_session_opened_in_the_home_directory() {
        let root = project_with_a_linked_directory("permissions-home-is-the-workspace");
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(~/real/**)"]}}"#);
        let (permissions, rejected) = from_settings(&settings, Some(&root), &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a home rule missed the file when the session was opened in the home directory"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "notes.md"),
            Decision::Unmatched
        );
    }

    /// PERM-7: a rule on an ancestor of the workspace, such as `~/**` in a session opened in
    /// `~/proj`, covers the workspace's files by the relative name the file tools ask by, for
    /// `Read` and `Edit` and for `deny` and `ask`. `~/proj/` names the workspace itself and covers
    /// it the same way.
    #[cfg(unix)]
    #[test]
    fn a_rule_on_an_ancestor_of_the_workspace_covers_the_workspace_by_its_relative_name() {
        let scratch = crate::testutil::scratch_dir("permissions-ancestor-of-the-workspace");
        let _ = std::fs::remove_dir_all(&scratch);
        let home = scratch.join("home");
        let root = home.join("proj");
        std::fs::create_dir_all(root.join("secrets")).unwrap();
        let (home, root) = (home.canonicalize().unwrap(), root.canonicalize().unwrap());
        for tree in ["~/**", "~/", "~/proj/**", "~/proj/"] {
            for (subject, family) in [(Subject::Read, "Read"), (Subject::Edit, "Edit")] {
                for (list, ruling) in [("deny", Ruling::Deny), ("ask", Ruling::Ask)] {
                    let settings = Settings::parse(&format!(
                        r#"{{"permissions": {{"{list}": ["{family}({tree})"]}}}}"#
                    ));
                    let (permissions, rejected) = from_settings(&settings, Some(&home), &root);
                    assert!(rejected.is_empty(), "{rejected:?}");
                    for name in ["secrets/canary.txt", "notes.md"] {
                        assert_eq!(
                            permissions.for_path(subject, name),
                            Decision::Ruled(ruling),
                            "{family}({tree}) in {list} did not cover {name}, which the file tools ask by"
                        );
                    }
                    let absolute = root.join("secrets").join("canary.txt");
                    assert_eq!(
                        permissions.for_path(subject, &absolute.display().to_string()),
                        Decision::Ruled(ruling),
                        "{family}({tree}) in {list} stopped covering the absolute name"
                    );
                    assert_eq!(
                        permissions.len(),
                        1,
                        "a spelling was counted as a rule of its own"
                    );
                }
            }
        }
    }

    /// PERM-7: a rule on an ancestor of the workspace covers it by its relative names where the
    /// workspace's volume could not be asked about case. The answer is handed to the rules as
    /// `None`, as [`crate::workspace::case_answer`] gives it for a workspace at a mount root, so a
    /// refusal is stored folded and the workspace is read the same way when `follow_links` covers
    /// it. The name the file tools ask by is refused for `Read` and asked about for `Edit`.
    #[cfg(unix)]
    #[test]
    fn a_rule_on_an_ancestor_covers_the_workspace_where_the_volume_could_not_be_asked() {
        let scratch = crate::testutil::scratch_dir("Permissions-Ancestor-Case-Unknown");
        let _ = std::fs::remove_dir_all(&scratch);
        let home = scratch.join("Home");
        let root = home.join("Proj");
        std::fs::create_dir_all(root.join("secrets")).unwrap();
        let (home, root) = (home.canonicalize().unwrap(), root.canonicalize().unwrap());
        for (subject, family, list, ruling) in [
            (Subject::Read, "Read", "deny", Ruling::Deny),
            (Subject::Edit, "Edit", "ask", Ruling::Ask),
        ] {
            let settings = Settings::parse(&format!(
                r#"{{"permissions": {{"{list}": ["{family}(~/**)"]}}}}"#
            ));
            let lists = settings.permissions();
            let anchors = anchors(Some(&home), Some(&root), None);
            assert!(anchors.case_unknown && !anchors.folds_case);
            let (mut permissions, rejected) =
                Permissions::parse(&lists.deny, &lists.ask, &[], &anchors);
            assert!(rejected.is_empty(), "{rejected:?}");
            follow_links(&mut permissions, &root);
            let absolute = root.join("secrets").join(".env");
            assert_eq!(
                permissions.for_path(subject, &absolute.display().to_string()),
                Decision::Ruled(ruling),
                "{family}(~/**) in {list} stopped covering the absolute name"
            );
            assert_eq!(
                permissions.for_path(subject, "secrets/.env"),
                Decision::Ruled(ruling),
                "{family}(~/**) in {list} did not cover the relative name where the volume could not be asked"
            );
        }
    }

    /// PERM-7: a `deny` or `ask` rule written as `C:/..` about a place inside the workspace covers
    /// the relative name the file tools ask by, though Windows canonicalizes the workspace to
    /// `\\?\C:\..`. A rule beside it and a file it does not name stay unmatched, so the rule is
    /// neither inert nor wider than written.
    #[cfg(windows)]
    #[test]
    fn a_full_path_rule_inside_the_workspace_covers_its_relative_names_on_windows() {
        let scratch = crate::testutil::scratch_dir("Permissions-Windows-Full-Path");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("secrets")).unwrap();
        std::fs::create_dir_all(scratch.join("secrets-other")).unwrap();
        let root = scratch.canonicalize().unwrap();
        assert!(
            root.to_string_lossy().starts_with(r"\\?\"),
            "the workspace did not canonicalize to the verbatim form this test is about: {root:?}"
        );
        let ordinary = bravebot_sandbox::rules::without_verbatim_prefix(root.clone())
            .to_string_lossy()
            .replace('\\', "/");
        for (subject, family, list, ruling) in [
            (Subject::Read, "Read", "deny", Ruling::Deny),
            (Subject::Edit, "Edit", "deny", Ruling::Deny),
            (Subject::Edit, "Edit", "ask", Ruling::Ask),
        ] {
            let settings = Settings::parse(&format!(
                r#"{{"permissions": {{"{list}": ["{family}({ordinary}/secrets/**)"]}}}}"#
            ));
            let (permissions, rejected) = from_settings(&settings, None, &root);
            assert!(rejected.is_empty(), "{rejected:?}");
            assert_eq!(
                permissions.for_path(subject, &format!("{ordinary}/secrets/.env")),
                Decision::Ruled(ruling),
                "{family} in {list} stopped covering the full path"
            );
            assert_eq!(
                permissions.for_path(subject, "secrets/.env"),
                Decision::Ruled(ruling),
                "{family} in {list} did not cover the relative name the file tools ask by"
            );
            for beside in ["secrets-other/.env", "control.txt"] {
                assert_eq!(
                    permissions.for_path(subject, beside),
                    Decision::Unmatched,
                    "{family} in {list} covered '{beside}', which it does not name"
                );
            }
        }
    }

    /// PERM-7: a rule on an ancestor covers the workspace and nothing beside it. A sibling of the
    /// workspace under the same ancestor is not named by a relative path, an `allow` rule on the
    /// ancestor grants no relative name, and a rule about a place inside the workspace is not
    /// widened to the rest of it.
    #[cfg(unix)]
    #[test]
    fn a_rule_on_an_ancestor_gives_no_relative_name_to_what_it_does_not_cover() {
        let scratch = crate::testutil::scratch_dir("permissions-ancestor-limits");
        let _ = std::fs::remove_dir_all(&scratch);
        let home = scratch.join("home");
        let root = home.join("proj");
        std::fs::create_dir_all(&root).unwrap();
        let (home, root) = (home.canonicalize().unwrap(), root.canonicalize().unwrap());
        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["Read(~/sibling/**)", "Read(~/proj/secrets/**)"], "allow": ["Edit(~/**)"]}}"#,
        );
        let (permissions, rejected) = from_settings(&settings, Some(&home), &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        assert_eq!(
            permissions.for_path(Subject::Read, "secrets/canary.txt"),
            Decision::Ruled(Ruling::Deny)
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "notes.md"),
            Decision::Unmatched,
            "a rule about a place inside the workspace covered the rest of it"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "sibling/a"),
            Decision::Unmatched,
            "a rule about a sibling of the workspace covered a project name"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "notes.md"),
            Decision::Unmatched,
            "an allow rule on an ancestor granted a relative name"
        );
    }

    /// PERM-7: a rule on an ancestor of a workspace whose name is not UTF-8 covers the workspace
    /// by its relative names, and a rule naming the workspace's lossy lookalike covers nothing of
    /// it, since that is another directory (PATH-003). Linux only: other volumes refuse a name that
    /// is not UTF-8.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_rule_on_an_ancestor_of_a_workspace_that_is_not_utf8_covers_it_by_its_relative_name() {
        use std::os::unix::ffi::OsStrExt;
        let scratch = crate::testutil::scratch_dir("permissions-ancestor-not-utf8");
        let _ = std::fs::remove_dir_all(&scratch);
        let home = scratch.join("home");
        let root = home.join(std::ffi::OsStr::from_bytes(b"proj-\xff"));
        std::fs::create_dir_all(root.join("secrets")).unwrap();
        let (home, root) = (home.canonicalize().unwrap(), root.canonicalize().unwrap());
        assert!(root.to_str().is_none(), "the workspace name is UTF-8");

        for tree in ["~/**", "~/*/secrets/**"] {
            let settings = Settings::parse(&format!(
                r#"{{"permissions": {{"deny": ["Read({tree})"]}}}}"#
            ));
            let (permissions, rejected) = from_settings(&settings, Some(&home), &root);
            assert!(rejected.is_empty(), "{rejected:?}");
            let names: &[&str] = match tree {
                "~/**" => &["secrets/canary.txt", "notes.md"],
                _ => &["secrets/canary.txt"],
            };
            for name in names {
                assert_eq!(
                    permissions.for_path(Subject::Read, name),
                    Decision::Ruled(Ruling::Deny),
                    "Read({tree}) did not cover {name} in a workspace whose name is not UTF-8"
                );
            }
        }
        let settings = Settings::parse(r#"{"permissions": {"deny": ["Read(~/*/secrets/**)"]}}"#);
        let (permissions, _) = from_settings(&settings, Some(&home), &root);
        assert_eq!(
            permissions.for_path(Subject::Read, "notes.md"),
            Decision::Unmatched,
            "a rule about secrets covered a file outside it"
        );

        // A rule that names the lossy lookalike names another directory: it ends at the workspace,
        // so `cover_workspace` leaves it to `follow_links`, and `beneath` does not read the
        // lookalike as the root.
        let settings = Settings::parse(&format!(
            r#"{{"permissions": {{"deny": ["Read(~/proj-{}/**)"]}}}}"#,
            '\u{FFFD}'
        ));
        let (permissions, rejected) = from_settings(&settings, Some(&home), &root);
        assert!(rejected.is_empty(), "{rejected:?}");
        assert_eq!(
            permissions.for_path(Subject::Read, "notes.md"),
            Decision::Unmatched,
            "a rule naming the lossy lookalike covered the directory whose name is not UTF-8"
        );
    }

    /// A rule's root is read under the answer for the directory each of its names is looked up in
    /// (PERM-7, TRUST-2). Where `/w` keeps case and `/w/Sub` folds, `Deep` is the same directory
    /// as `DEEP` and `Sub` is not the same as `SUB`; where `/w` folds and `/w/Sub` keeps, the
    /// reverse. Rejects the answer for one directory (`/w`) used for every name.
    #[test]
    fn a_root_is_read_by_the_answer_for_the_directory_each_name_is_in() {
        use std::path::Path;
        let root = Path::new("/w/Sub/Deep");
        let folding = |folding: &'static [&'static str]| {
            move |directory: &Path| folding.contains(&directory.to_str().unwrap_or(""))
        };
        let child = folding(&["/w/Sub"]);
        assert_eq!(
            beneath(Path::new("/w/Sub/DEEP/a"), root, &child),
            Some("a".to_string()),
            "/w keeps and /w/Sub folds: Deep is the same directory as DEEP"
        );
        assert_eq!(beneath(Path::new("/w/SUB/Deep/a"), root, &child), None);
        let parent = folding(&["/w"]);
        assert_eq!(
            beneath(Path::new("/w/SUB/Deep/a"), root, &parent),
            Some("a".to_string()),
            "/w folds and /w/Sub keeps: Sub is the same directory as SUB"
        );
        assert_eq!(beneath(Path::new("/w/Sub/DEEP/a"), root, &parent), None);
    }

    /// PERM-7: a root that is not UTF-8 is not the directory whose name is its lossy lookalike
    /// (PATH-003).
    #[cfg(unix)]
    #[test]
    fn a_root_that_is_not_utf8_is_not_its_lossy_lookalike() {
        use std::os::unix::ffi::OsStrExt;
        use std::path::Path;
        let root = Path::new(std::ffi::OsStr::from_bytes(b"/p/dir-\xff"));
        assert_eq!(
            beneath(Path::new("/p/dir-\u{FFFD}/a/b"), root, &|_: &Path| false),
            None
        );
        assert_eq!(
            beneath(
                Path::new(std::ffi::OsStr::from_bytes(b"/p/dir-\xff/a/b")),
                root,
                &|_: &Path| false
            ),
            Some("a/b".to_string())
        );
    }

    /// A deny or ask rule about a place under `cla\u{df}` is also given as a place under a root
    /// spelled `class` where the volume folds case, and a volume that does not fold keeps them apart.
    /// Only refusals reach `beneath`, so reading the two as one narrows (TRUST-2, PERM-7).
    #[test]
    fn a_root_is_read_as_the_root_a_refusal_names_in_the_full_fold() {
        use std::path::Path;
        assert_eq!(
            beneath(
                Path::new("/p/cla\u{df}/a/b"),
                Path::new("/p/class"),
                &|_: &Path| true
            ),
            Some("a/b".to_string())
        );
        assert_eq!(
            beneath(
                Path::new("/p/CLASS/a"),
                Path::new("/p/cla\u{df}"),
                &|_: &Path| true
            ),
            Some("a".to_string())
        );
        assert_eq!(
            beneath(
                Path::new("/p/cla\u{df}/a/b"),
                Path::new("/p/class"),
                &|_: &Path| false
            ),
            None
        );
    }

    /// A root spelled `\u{1e9e}` is the root a refusal about `\u{df}` names, and the other way
    /// round, since the one-letter fold the map decides by joins them and the full fold does not
    /// (TRUST-2, PERM-7). A volume that does not fold keeps them apart.
    #[test]
    fn a_root_is_read_as_the_root_a_refusal_names_in_the_simple_fold() {
        use std::path::Path;
        assert_eq!(
            beneath(
                Path::new("/p/cla\u{df}/a/b"),
                Path::new("/p/cla\u{1e9e}"),
                &|_: &Path| true
            ),
            Some("a/b".to_string())
        );
        assert_eq!(
            beneath(
                Path::new("/p/cla\u{1e9e}/a"),
                Path::new("/p/cla\u{df}"),
                &|_: &Path| true
            ),
            Some("a".to_string())
        );
        assert_eq!(
            beneath(
                Path::new("/p/cla\u{df}/a"),
                Path::new("/p/cla\u{1e9e}"),
                &|_: &Path| false
            ),
            None
        );
    }

    /// An `allow` rule grants only the spelling the person approved, so a link in it is not a
    /// second place it grants (PERM-7).
    #[cfg(unix)]
    #[test]
    fn an_allow_rule_spelled_through_a_link_grants_only_the_spelling_it_names() {
        let root = project_with_a_linked_directory("permissions-allow-through-a-link");
        let settings = layered_settings(
            "allow-through-a-link",
            None,
            Some(r#"{"permissions": {"allow": ["Edit(linked/**)"]}}"#),
        );
        let (permissions, _) = from_settings(&settings, None, &root);

        assert_eq!(
            permissions.for_path(Subject::Edit, "real/notes.md"),
            Decision::Unmatched,
            "an allow rule was followed through a link"
        );
        assert_eq!(
            permissions.for_path(Subject::Edit, "linked/notes.md"),
            Decision::Ruled(Ruling::Allow)
        );
    }

    /// A link that leaves the project reaches a file a gate holds in full, so that is the name the
    /// rule covers it by. The same holds the other way: a full path spelled through a link into the
    /// project covers the file by its name in the project.
    #[cfg(unix)]
    #[test]
    fn a_rule_through_a_link_covers_its_target_on_whichever_side_of_the_root_it_is() {
        let root = project_with_a_linked_directory("permissions-link-across-the-root");
        let scratch = root.parent().unwrap();
        std::fs::create_dir_all(scratch.join("outside")).unwrap();
        std::os::unix::fs::symlink(scratch.join("outside"), root.join("out")).unwrap();
        std::os::unix::fs::symlink(&root, scratch.join("project-link")).unwrap();
        let into_the_project = format!("Read(/{}/project-link/real/**)", scratch.display());
        let settings = Settings::parse(&format!(
            r#"{{"permissions": {{"deny": ["Read(out/**)", "{into_the_project}"]}}}}"#
        ));
        let (permissions, rejected) = from_settings(&settings, None, &root);
        assert!(rejected.is_empty(), "{rejected:?}");

        let outside = scratch.join("outside").join("key");
        assert_eq!(
            permissions.for_path(Subject::Read, &outside.display().to_string()),
            Decision::Ruled(Ruling::Deny),
            "a rule through a link out of the project missed the full path it reaches"
        );
        assert_eq!(
            permissions.for_path(Subject::Read, "real/secret.txt"),
            Decision::Ruled(Ruling::Deny),
            "a full path through a link into the project missed the file it reaches"
        );
    }

    /// The home and settings directories a `~/` and a `/` rule start at are followed the same way,
    /// so a home directory reached through a link is not a way round a rule written under it.
    #[cfg(unix)]
    #[test]
    fn a_rule_under_a_linked_home_directory_covers_the_directory_it_reaches() {
        let root = project_with_a_linked_directory("permissions-linked-home");
        let scratch = root.parent().unwrap();
        let home = scratch.join("home");
        std::fs::create_dir_all(home.join(".bravebot")).unwrap();
        std::os::unix::fs::symlink(&home, scratch.join("home-link")).unwrap();
        let settings = Settings::parse(
            r#"{"permissions": {"deny": ["Read(~/secrets/**)", "Read(/keys/**)"]}}"#,
        );
        let (permissions, _) = from_settings(&settings, Some(&scratch.join("home-link")), &root);

        for path in [
            home.join("secrets").join("key"),
            home.join(".bravebot").join("keys").join("key"),
        ] {
            assert_eq!(
                permissions.for_path(Subject::Read, &path.display().to_string()),
                Decision::Ruled(Ruling::Deny),
                "{} was not covered through the linked home directory",
                path.display()
            );
        }
    }

    /// The directories a file asked for come back in the order it named them, since a caller
    /// opens them one at a time and reports each.
    #[test]
    fn the_directories_a_file_named_come_back_in_order() {
        let settings = Settings::parse(
            r#"{"permissions": {"additionalDirectories": ["../shared", "/opt/other"]}}"#,
        );
        assert_eq!(
            additional_directories(&settings),
            ["../shared", "/opt/other"]
        );
    }
}
