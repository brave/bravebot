use super::arguments::{Scratch, with_tools};
use super::*;
use crate::procedures::Store;
use crate::procedures::signal::Ran;
use bravebot_core::capability::{Capability, CapabilitySet};
use bravebot_core::event::RecordingSink;
use bravebot_core::label::Confidentiality;
use bravebot_core::policy::{ReleasePlan, Routing};

/// PROCMEM-4. A given record makes the context private unless it says `label: public`. Rejects
/// labelling every record public, or every record private.
#[test]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
fn a_given_record_labels_the_context_with_its_confidentiality() {
    for (name, front, held) in [
        ("private", "", Confidentiality::Private),
        ("public", "label: public\n", Confidentiality::Public),
    ] {
        let scratch = Scratch::new(&format!("procedure-label-{name}"));
        let project = scratch.path.join("project");
        let home = scratch.path.join("state");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(home.join("procedures")).unwrap();
        let workspace = Workspace::new(&project).expect("workspace");
        let store = Store::of(&home, workspace.root(), false);
        std::fs::write(
            store.path("schema"),
            format!("---\ncheck: make check\n{front}---\nRegenerate the schema.\n"),
        )
        .unwrap();
        store.approve("schema").expect("approve");
        // `Tools` takes a home that lasts as long as the process.
        let state: &'static std::path::Path = Box::leak(home.into_boxed_path());

        let mut sink = RecordingSink::new();
        let mut routing = Routing::new();
        routing.insert_trusted("task", "make the check pass");
        let mut policy = Policy::begin(
            routing,
            ReleasePlan::new(),
            CapabilitySet::from_iter([Capability::FileRead]),
            &mut sink,
        )
        .expect("policy");
        let failed = Ran {
            directory: workspace.root().to_path_buf(),
            line: "make check".to_string(),
            passed: false,
        };
        let given = with_tools(&workspace, |tools| {
            tools.home = Some(state);
            super::super::procedures::after_a_check(
                &mut policy,
                tools,
                &mut crate::report::RecordingReporter::default(),
                &failed,
                false,
            )
        });
        assert!(given.is_some(), "{name}: no record was given");
        assert_eq!(policy.context_confidentiality(), held, "{name}");
    }
}
