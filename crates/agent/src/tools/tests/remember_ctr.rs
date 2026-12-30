//! CTR-3 to CTR-6: the `remember_ctr` tool, called against a state directory of its own.

#![expect(clippy::expect_used, reason = "a test fails by panicking")]

use super::arguments::{Scratch, told, with_tools};
use super::*;
use crate::recall::ctr::{Held, Record, Store, id_of};
use crate::recall::fact::{Scope, Source};
use crate::recall::project::project_id;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::label::{Confidentiality, Integrity};
use bravebot_core::policy::{ReleasePlan, Routing};

fn policy(sink: &mut RecordingSink) -> Policy<'_, RecordingSink> {
    let mut routing = Routing::new();
    routing.insert_trusted("task", "keep what followed");
    Policy::begin(
        routing,
        ReleasePlan::new(),
        CapabilitySet::from_iter([Capability::FileRead]),
        sink,
    )
    .expect("policy")
}

/// What one call left: the result, what the planner was told, and the context afterwards.
struct Called {
    failed: bool,
    note: String,
    told: String,
    context: Confidentiality,
}

struct Place {
    _scratch: Scratch,
    workspace: Workspace,
    home: std::path::PathBuf,
    held: &'static std::path::Path,
}

impl Place {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(name);
        let project = scratch.path.join("project");
        let home = scratch.path.join("state");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let workspace = Workspace::new(&project)
            .expect("workspace")
            .with_state(&home);
        let held: &'static std::path::Path = Box::leak(home.clone().into_boxed_path());
        Place {
            _scratch: scratch,
            workspace,
            home,
            held,
        }
    }

    fn store(&self) -> Store {
        Store::new(&self.home, project_id(self.workspace.root(), false))
    }

    fn records(&self) -> Vec<Held> {
        self.store().load().records
    }

    fn record(&self, condition: &str, transition: &str) -> Option<Record> {
        let id = id_of(condition, transition);
        self.records()
            .into_iter()
            .map(|held| held.record)
            .find(|record| record.id() == id)
    }

    /// Writes a record as the person or an earlier session left it.
    fn seed(&self, condition: &str, transition: &str, edit: impl FnOnce(&mut Record)) {
        let mut record = Record::parse(&format!(
            "---\nlabel: public\ncondition: {condition}\ntransition: {transition}\n---\nseeded\n"
        ))
        .expect("record");
        record.created = Some("2026-01-01".to_string());
        record.verified = Some("2026-01-01".to_string());
        edit(&mut record);
        let store = self.store();
        let path = store.record_path(Scope::Everywhere, &record.id());
        store.write(Scope::Everywhere, &path, &record).unwrap();
    }

    fn call(&self, arguments: Value) -> Called {
        self.call_in(policy, arguments, |_| {})
    }

    /// Calls the handler as a planner's turn that keeps records would.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "each test builds the arguments for the one call that takes them"
    )]
    fn call_in(
        &self,
        begin: impl FnOnce(&mut RecordingSink) -> Policy<'_, RecordingSink>,
        arguments: Value,
        edit: impl FnOnce(&mut Tools<'_>),
    ) -> Called {
        let mut sink = RecordingSink::new();
        let mut policy = begin(&mut sink);
        let produced = with_tools(&self.workspace, |tools| {
            tools.home = Some(self.held);
            tools.ctr = true;
            tools.remembering = Some("session-one");
            edit(tools);
            remember_ctr(&mut policy, tools, &arguments)
        });
        let context = policy.context_confidentiality();
        Called {
            failed: produced.failed,
            note: produced.note.clone(),
            told: told(&mut policy, &produced.text),
            context,
        }
    }
}

fn private_context(sink: &mut RecordingSink) -> Policy<'_, RecordingSink> {
    let mut policy = policy(sink);
    let held = policy.label_kept_fact("ctr: test", "x".to_string(), Confidentiality::Private);
    policy.read_kept_fact(&held);
    policy
}

fn saving(condition: &str, transition: &str) -> Value {
    json!({
        "scope": "everywhere",
        "condition": condition,
        "transition": transition,
        "reasoning": "the cache was stale"
    })
}

const CONDITION: &str = "the linux build fails to link";
const RETRY: &str = "retrying did nothing";
const CLEAN: &str = "a clean rebuild fixed it";

/// Rejects: a schema that offers a reference argument, through which a quarantined slot could be
/// named.
#[test]
fn remember_ctr_offers_no_reference_field() {
    let mut offered = Vec::new();
    offer_remember_ctr(&mut offered);
    let schema = serde_json::to_value(&offered[0].function.parameters).unwrap();
    let properties = schema["properties"].as_object().unwrap();
    assert!(properties.keys().all(|name| !name.ends_with("_ref")));
    for name in [
        "scope",
        "condition",
        "transition",
        "reasoning",
        "supersedes",
    ] {
        assert!(properties.contains_key(name), "{name}");
    }
}

/// A save writes only bravebot's own state, never the workspace. Rejects: plan mode refusing it at
/// dispatch.
#[test]
fn remember_ctr_works_in_plan_mode() {
    let place = Place::new("remember-ctr-plan");
    let call: ToolCall = serde_json::from_value(json!({
        "id": "1",
        "function": {"name": "remember_ctr", "arguments": saving(CONDITION, CLEAN).to_string()}
    }))
    .expect("a call");
    let mut sink = RecordingSink::new();
    let mut policy = policy(&mut sink);
    let output = with_tools(&place.workspace, |tools| {
        tools.home = Some(place.held);
        tools.ctr = true;
        tools.permission_mode = crate::LiveMode::new(crate::PermissionMode::Plan);
        dispatch(
            &mut policy,
            tools,
            &mut crate::confirm::ApproveWrites,
            &mut crate::report::IgnoreReports,
            &call,
        )
    });
    let told = told(&mut policy, &output.text);
    assert!(
        !told.starts_with("refused") && !told.starts_with("error"),
        "{told}"
    );
    assert!(place.record(CONDITION, CLEAN).is_some());
}

#[test]
fn a_record_is_saved_with_its_provenance_and_shown() {
    let place = Place::new("ctr-saved");
    let called = place.call(saving("The Linux build\nfails  to link", CLEAN));
    assert!(!called.failed, "{}", called.told);
    let record = place.record(CONDITION, CLEAN).expect("kept");
    assert_eq!(record.condition, "The Linux build fails to link");
    assert_eq!(record.source, Source::Agent);
    assert_eq!(record.label, Confidentiality::Public);
    assert_eq!(record.session.as_deref(), Some("session-one"));
    assert!(record.created.is_some() && record.created == record.verified);
    assert_eq!(record.reasoning, "the cache was stale\n");
    assert!(called.told.contains(&record.id()), "{}", called.told);
    assert!(
        called.note.contains("The Linux build fails to link") && called.note.contains(CLEAN),
        "{}",
        called.note
    );
}

/// Rejects: a second record for another spelling of one pair, a `created` reset by a later save,
/// and a label taken from the new save alone.
#[test]
fn saving_the_same_pair_again_keeps_one_record_at_the_joined_label() {
    let place = Place::new("ctr-duplicate");
    place.seed(CONDITION, CLEAN, |record| {
        record.label = Confidentiality::Private;
    });
    let called = place.call(saving("THE linux  build fails to link", CLEAN));
    assert!(!called.failed, "{}", called.told);
    assert_eq!(place.records().len(), 1);
    let record = place.record(CONDITION, CLEAN).expect("kept");
    assert_eq!(record.condition, CONDITION);
    assert_eq!(record.created.as_deref(), Some("2026-01-01"));
    assert_ne!(record.verified.as_deref(), Some("2026-01-01"));
    assert_eq!(record.label, Confidentiality::Private);
    assert_eq!(record.reasoning, "the cache was stale\n");
    assert_eq!(called.context, Confidentiality::Private);
}

/// Rejects: a different outcome under one condition overwriting the first, and one marked as
/// replaced without being asked.
#[test]
fn a_competing_transition_is_kept_beside_the_first_and_named() {
    let place = Place::new("ctr-competing");
    place.seed(CONDITION, RETRY, |_| {});
    let called = place.call(saving(CONDITION, CLEAN));
    assert!(!called.failed, "{}", called.told);
    assert_eq!(place.records().len(), 2);
    assert!(place.record(CONDITION, RETRY).unwrap().is_live());
    assert!(
        called.told.contains(&id_of(CONDITION, RETRY)),
        "{}",
        called.told
    );
}

/// Rejects: `supersedes` ignored, the replaced file deleted, and only one copy of the replaced
/// pair marked.
#[test]
fn a_superseded_record_is_marked_in_every_copy_and_kept() {
    let place = Place::new("ctr-supersede");
    place.seed(CONDITION, RETRY, |_| {});
    let original = place
        .store()
        .record_path(Scope::Everywhere, &id_of(CONDITION, RETRY));
    std::fs::copy(&original, original.with_file_name("copy.md")).unwrap();
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["supersedes"] = json!(id_of(CONDITION, RETRY));
    let called = place.call(arguments);
    assert!(!called.failed, "{}", called.told);
    let replaced: Vec<Record> = place
        .records()
        .into_iter()
        .map(|held| held.record)
        .filter(|record| record.id() == id_of(CONDITION, RETRY))
        .collect();
    assert_eq!(replaced.len(), 2);
    for record in replaced {
        assert_eq!(record.superseded_by, Some(id_of(CONDITION, CLEAN)));
    }

    // It comes back only by replacing what replaced it.
    let refused = place.call(saving(CONDITION, RETRY));
    assert!(refused.failed, "{}", refused.told);
    assert!(!place.record(CONDITION, RETRY).unwrap().is_live());
    let mut arguments = saving(CONDITION, RETRY);
    arguments["supersedes"] = json!(id_of(CONDITION, CLEAN));
    let back = place.call(arguments);
    assert!(!back.failed, "{}", back.told);
    assert!(place.record(CONDITION, RETRY).unwrap().is_live());
    assert!(!place.record(CONDITION, CLEAN).unwrap().is_live());
}

/// Rejects: a missing or malformed id accepted, leaving a record that replaced nothing.
#[test]
fn superseding_what_is_not_kept_keeps_nothing() {
    let place = Place::new("ctr-supersede-missing");
    for old in [
        "0123456789abcdef".to_string(),
        "../../rules".to_string(),
        id_of(CONDITION, CLEAN),
    ] {
        let mut arguments = saving(CONDITION, CLEAN);
        arguments["supersedes"] = json!(old);
        let called = place.call(arguments);
        assert!(called.failed, "{old}: {}", called.told);
        assert!(place.records().is_empty(), "{old}");
    }
}

/// Rejects: `supersedes` accepted where it names the pair being saved, which marks that pair's
/// record as replaced by itself so it is never recalled again.
#[test]
fn superseding_the_pair_being_saved_keeps_nothing() {
    let place = Place::new("ctr-supersede-itself");
    place.seed(CONDITION, CLEAN, |_| {});
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["supersedes"] = json!(id_of(CONDITION, CLEAN));
    let called = place.call(arguments);
    assert!(called.failed, "{}", called.told);
    let kept = place.record(CONDITION, CLEAN).unwrap();
    assert!(kept.is_live());
    assert_eq!(kept.reasoning, "seeded\n");
}

/// Rejects: a replaced pair refused for good once the person has deleted what replaced it, since
/// `supersedes` can then name nothing.
#[test]
fn a_replaced_record_is_saved_again_once_its_replacement_is_gone() {
    let place = Place::new("ctr-replacement-gone");
    place.seed(CONDITION, RETRY, |record| {
        record.superseded_by = Some(id_of(CONDITION, CLEAN));
    });
    let called = place.call(saving(CONDITION, RETRY));
    assert!(!called.failed, "{}", called.told);
    assert!(place.record(CONDITION, RETRY).unwrap().is_live());
}

/// Rejects: a save for every project that marks only the record kept for every project, so this
/// project's record of the replaced pair is still recalled here. And the reverse: a save for every
/// project that brings a pair back while this project's replaced record of it still shadows it.
#[test]
fn a_save_for_every_project_replaces_and_restores_this_projects_record_too() {
    let place = Place::new("ctr-both-scopes");
    place.seed(CONDITION, RETRY, |_| {});
    let mut arguments = saving(CONDITION, RETRY);
    arguments["scope"] = json!("project");
    assert!(!place.call(arguments).failed);
    let states = |wanted: &str| -> Vec<(Scope, bool)> {
        place
            .records()
            .into_iter()
            .filter(|held| held.record.id() == wanted)
            .map(|held| (held.scope, held.record.is_live()))
            .collect()
    };
    let retry = id_of(CONDITION, RETRY);

    let mut arguments = saving(CONDITION, CLEAN);
    arguments["supersedes"] = json!(retry);
    let called = place.call(arguments);
    assert!(!called.failed, "{}", called.told);
    assert_eq!(
        states(&retry),
        [(Scope::Everywhere, false), (Scope::Project, false)]
    );

    let mut arguments = saving(CONDITION, RETRY);
    arguments["supersedes"] = json!(id_of(CONDITION, CLEAN));
    let back = place.call(arguments);
    assert!(!back.failed, "{}", back.told);
    assert_eq!(
        states(&retry),
        [(Scope::Everywhere, true), (Scope::Project, true)]
    );
}

/// Rejects: a transition kept for the other scope left unnamed although a turn here is shown both,
/// and one this project's replaced record shadows named as though it were recalled.
#[test]
fn a_competing_transition_of_the_other_scope_is_named_where_it_is_recalled() {
    let place = Place::new("ctr-competing-scope");
    place.seed(CONDITION, RETRY, |_| {});
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["scope"] = json!("project");
    let called = place.call(arguments.clone());
    assert!(
        called.told.contains(&id_of(CONDITION, RETRY)),
        "{}",
        called.told
    );

    // Replaced for this project only, so the one kept for every project is not recalled here.
    let store = place.store();
    let mut shadow = place.record(CONDITION, RETRY).unwrap();
    shadow.superseded_by = Some(id_of(CONDITION, CLEAN));
    let path = store.record_path(Scope::Project, &shadow.id());
    store.write(Scope::Project, &path, &shadow).unwrap();
    let called = place.call(arguments);
    assert!(!called.failed, "{}", called.told);
    assert!(
        !called.told.contains(&id_of(CONDITION, RETRY)),
        "{}",
        called.told
    );
}

/// Rejects: a replaced pair brought back, or saved where this project's replaced record shadows it,
/// by saving it in the other scope without naming what replaced it.
#[test]
fn a_replaced_record_is_not_brought_back_through_the_other_scope() {
    for (name, replaced_in, save_in) in [
        ("ctr-other-scope-project", Scope::Everywhere, "project"),
        ("ctr-other-scope-everywhere", Scope::Project, "everywhere"),
    ] {
        let place = Place::new(name);
        let store = place.store();
        place.seed(CONDITION, CLEAN, |_| {});
        place.seed(CONDITION, RETRY, |_| {});
        let mut replaced = place.record(CONDITION, RETRY).unwrap();
        replaced.superseded_by = Some(id_of(CONDITION, CLEAN));
        let path = store.record_path(replaced_in, &replaced.id());
        store.write(replaced_in, &path, &replaced).unwrap();

        let mut arguments = saving(CONDITION, RETRY);
        arguments["scope"] = json!(save_in);
        let refused = place.call(arguments.clone());
        assert!(refused.failed, "{name}: {}", refused.told);

        arguments["supersedes"] = json!(id_of(CONDITION, CLEAN));
        let back = place.call(arguments);
        assert!(!back.failed, "{name}: {}", back.told);
        let loaded = store.load();
        let read = crate::recall::ctr::consolidate(&loaded.records)
            .into_iter()
            .filter(|held| held.record.id() == id_of(CONDITION, RETRY))
            .min_by_key(|held| held.scope != Scope::Project)
            .unwrap();
        assert!(read.record.is_live(), "{name}");
    }
}

/// Rejects: a project save that shadows, in this project, a record the person wrote for every
/// project.
#[test]
fn a_project_save_does_not_shadow_a_record_the_person_wrote() {
    let place = Place::new("ctr-person-shadow");
    place.seed(CONDITION, CLEAN, |record| record.source = Source::Person);
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["scope"] = json!("project");
    let called = place.call(arguments);
    assert!(called.failed, "{}", called.told);
    assert_eq!(place.records().len(), 1);
}

/// Rejects: a blank field written as a file no read takes for a record, and an unknown scope read
/// as every project.
#[test]
fn a_blank_field_or_an_unknown_scope_keeps_nothing() {
    let place = Place::new("ctr-blank");
    for (field, value) in [
        ("condition", " \n "),
        ("transition", ""),
        ("reasoning", "  "),
        ("scope", "global"),
    ] {
        let mut arguments = saving(CONDITION, CLEAN);
        arguments[field] = json!(value);
        let called = place.call(arguments);
        assert!(called.failed, "{field}: {}", called.told);
        assert!(!place.home.join("ctr").exists(), "{field}");
        assert!(!place.home.join("projects").exists(), "{field}");
    }
}

/// Rejects: a project's save marking a record every project reads as replaced by one only this
/// project reads.
#[test]
fn a_project_save_cannot_replace_a_record_kept_for_every_project() {
    let place = Place::new("ctr-supersede-scope");
    place.seed(CONDITION, RETRY, |_| {});
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["scope"] = json!("project");
    arguments["supersedes"] = json!(id_of(CONDITION, RETRY));
    let called = place.call(arguments);
    assert!(called.failed, "{}", called.told);
    assert_eq!(place.records().len(), 1);
    assert!(place.record(CONDITION, RETRY).unwrap().is_live());
}

/// Rejects: a project's record that one kept for every project replaced having no way back.
#[test]
fn a_project_record_replaced_from_every_project_comes_back() {
    let place = Place::new("ctr-supersede-back");
    let mut arguments = saving(CONDITION, RETRY);
    arguments["scope"] = json!("project");
    assert!(!place.call(arguments.clone()).failed);
    let mut replacing = saving(CONDITION, CLEAN);
    replacing["supersedes"] = json!(id_of(CONDITION, RETRY));
    assert!(!place.call(replacing).failed);
    assert!(!place.record(CONDITION, RETRY).unwrap().is_live());

    arguments["supersedes"] = json!(id_of(CONDITION, CLEAN));
    let back = place.call(arguments);
    assert!(!back.failed, "{}", back.told);
    assert!(place.record(CONDITION, RETRY).unwrap().is_live());
    assert!(place.record(CONDITION, CLEAN).unwrap().is_live());
    assert!(!back.told.contains("replaced"), "{}", back.told);
}

#[test]
fn a_record_the_person_wrote_is_not_saved_over() {
    let place = Place::new("ctr-person");
    place.seed(CONDITION, CLEAN, |record| record.source = Source::Person);
    let called = place.call(saving(CONDITION, CLEAN));
    assert!(called.failed, "{}", called.told);
    assert_eq!(
        place.record(CONDITION, CLEAN).unwrap().reasoning,
        "seeded\n"
    );
}

/// Rejects: a file the person edited in place saved over because it kept the name of the pair it
/// first held, and the same for one that no longer reads as a record.
#[test]
fn a_file_that_says_something_else_is_not_saved_over() {
    let edited = format!(
        "---\nsource: person\nlabel: public\ncondition: {CONDITION}\ntransition: {RETRY}\n---\nmine\n"
    );
    for (name, held) in [
        ("ctr-edited-in-place", edited.as_str()),
        ("ctr-not-a-record", "notes of my own\n"),
    ] {
        let place = Place::new(name);
        let path = place
            .store()
            .record_path(Scope::Everywhere, &id_of(CONDITION, CLEAN));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, held).unwrap();
        let called = place.call(saving(CONDITION, CLEAN));
        assert!(!called.failed, "{name}: {}", called.told);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), held, "{name}");
        let record = place.record(CONDITION, CLEAN).expect("kept");
        assert_eq!(record.reasoning, "the cache was stale\n", "{name}");
    }
}

/// Rejects: comparing under a lower label than the records read, which would let an id of a
/// private record into a public context.
#[test]
fn comparing_with_a_private_record_makes_the_context_private() {
    let place = Place::new("ctr-compared");
    place.seed("an unrelated thing", "happened", |record| {
        record.label = Confidentiality::Private;
    });
    let called = place.call(saving(CONDITION, CLEAN));
    assert!(!called.failed, "{}", called.told);
    assert_eq!(called.context, Confidentiality::Private);
    // The words were written from a public context, so the record stays public.
    assert_eq!(
        place.record(CONDITION, CLEAN).unwrap().label,
        Confidentiality::Public
    );
}

#[test]
fn a_record_saved_from_a_private_context_is_private() {
    let place = Place::new("ctr-private");
    let called = place.call_in(private_context, saving(CONDITION, CLEAN), |_| {});
    assert!(!called.failed, "{}", called.told);
    assert_eq!(
        place.record(CONDITION, CLEAN).unwrap().label,
        Confidentiality::Private
    );
}

/// Rejects: a save from a context that met something untrusted, which would put it in front of
/// later sessions as trusted text.
#[test]
fn a_context_that_met_something_untrusted_keeps_nothing() {
    let place = Place::new("ctr-untrusted");
    let called = place.call_in(
        |sink| policy(sink).resuming(Integrity::Untrusted),
        saving(CONDITION, CLEAN),
        |_| {},
    );
    assert!(called.failed, "{}", called.told);
    assert!(called.told.starts_with("refused"), "{}", called.told);
    assert!(place.records().is_empty());
    assert!(!place.home.join("ctr").exists());
}

/// Rejects: a save from a session with quarantine off, whose context stays trusted after a fetch,
/// and so would give a later session fetched words as trusted text.
#[test]
fn a_session_with_quarantine_off_keeps_nothing() {
    let place = Place::new("ctr-quarantine-off");
    let called = place.call_in(
        |sink| policy(sink).without_quarantine(),
        saving(CONDITION, CLEAN),
        |_| {},
    );
    assert!(called.failed, "{}", called.told);
    assert!(called.told.starts_with("refused"), "{}", called.told);
    assert!(!place.home.join("ctr").exists());
}

#[test]
fn a_session_with_no_state_directory_keeps_no_record() {
    let place = Place::new("ctr-no-state");
    let called = place.call_in(policy, saving(CONDITION, CLEAN), |tools| tools.home = None);
    assert!(called.told.contains("kept nothing"), "{}", called.told);
    assert!(!place.home.join("ctr").exists());
}

/// Rejects: a delegate writing a record, and the tool answering where the setting is off.
#[test]
fn a_delegate_and_a_turn_without_the_setting_keep_nothing() {
    let place = Place::new("ctr-refused");
    let call: ToolCall = serde_json::from_value(json!({
        "id": "1",
        "function": {"name": "remember_ctr", "arguments": saving(CONDITION, CLEAN).to_string()}
    }))
    .expect("a call");
    for (delegated, ctr) in [(true, true), (false, false)] {
        let mut sink = RecordingSink::new();
        let mut policy = policy(&mut sink);
        let output = with_tools(&place.workspace, |tools| {
            tools.home = Some(place.held);
            tools.delegated = delegated;
            tools.ctr = ctr;
            dispatch(
                &mut policy,
                tools,
                &mut crate::confirm::ApproveWrites,
                &mut crate::report::IgnoreReports,
                &call,
            )
        });
        let told = told(&mut policy, &output.text);
        assert!(
            told.starts_with("error: no such tool"),
            "delegated {delegated}, ctr {ctr}: {told}"
        );
        assert!(place.records().is_empty());
    }
    // The handler refuses on its own too.
    let called = place.call_in(policy, saving(CONDITION, CLEAN), |tools| {
        tools.delegated = true;
    });
    assert!(called.failed);
    assert!(place.records().is_empty());
}

/// Rejects: a record too long for any block, which would be kept and never recalled.
#[test]
fn a_record_too_long_to_be_recalled_is_refused() {
    let place = Place::new("ctr-long");
    let mut arguments = saving(CONDITION, CLEAN);
    arguments["reasoning"] = json!("long ".repeat(400));
    let called = place.call(arguments);
    assert!(called.failed, "{}", called.told);
    assert!(place.records().is_empty());
}

/// Rejects: a fact's file or a definition's memory written or added to by a record.
#[test]
fn a_save_leaves_the_facts_and_definition_memory_alone() {
    let place = Place::new("ctr-facts");
    for (file, held) in [
        ("facts/kept.md", "a fact"),
        ("agent-memory/looker/MEMORY.md", "a memory"),
    ] {
        let path = place.home.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, held).unwrap();
    }
    let called = place.call(saving(CONDITION, CLEAN));
    assert!(!called.failed, "{}", called.told);
    for (file, held) in [
        ("facts/kept.md", "a fact"),
        ("agent-memory/looker/MEMORY.md", "a memory"),
    ] {
        let path = place.home.join(file);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), held, "{file}");
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1,
            "{file}"
        );
    }
}
