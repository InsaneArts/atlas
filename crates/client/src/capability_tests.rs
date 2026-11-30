use super::{sample_report as report, *};

#[test]
fn compact_capability_advice_preserves_existing_warnings() {
    let summed = summary(report(true, json!(["The display changed."]), "passed"));
    assert_eq!(summed["warnings"][0], "The display changed.");
    assert_eq!(summed["warnings"].as_array().unwrap().len(), 2);
}

#[test]
fn a_doctor_that_is_not_ready_keeps_every_check_for_programs() {
    let summed = summary(report(false, json!(["The display changed."]), "failed"));

    assert_eq!(summed["ok"], true);
    assert_eq!(summed["ready"], false);
    assert_eq!(summed["helper"], json!({"name": "atlas", "uid": 502}));
    assert_eq!(summed["display"], json!({"width": 1920, "height": 1080}));
    assert_eq!(summed["checks"], json!([{"kind": "input", "ok": false}]));
    assert_eq!(summed["nextSteps"], json!(["Run atlas start-input."]));
    assert_eq!(
        summed["warnings"],
        json!(["The display changed.", compact_warning(NativeState::Failed)])
    );
    assert_eq!(summed["capabilities"]["nativeDialogs"]["state"], "failed");
    assert_eq!(summed["absence"], "loggedOut");
    assert_eq!(summed["account"], "atlas");
    assert!(summed.get("session").is_none());
}

#[test]
fn a_failed_native_check_keeps_its_exact_warning() {
    let report = with_capabilities(
        json!({"warnings": ["existing"]}),
        NativeState::Failed,
        json!({"state": "passed"}),
    );
    assert_eq!(
        report["warnings"],
        json!(["existing", format!("{NATIVE_DIALOGS_FAILED} {WEB_CONTENT}")])
    );
    assert_eq!(report["capabilities"]["nativeDialogs"]["state"], "passed");
}

#[test]
fn a_summary_uses_the_readiness_fact_instead_of_the_projection() {
    assert_eq!(
        summarize(json!({"ready": false, "warnings": ["kept"]}), true),
        json!({"ok": true, "ready": true, "warnings": ["kept"]})
    );
}

#[test]
fn unsupported_report_roots_return_a_certain_error_instead_of_panicking() {
    let outcomes: Vec<_> = atlas_core::test_support::unsupported_report_roots()
        .into_iter()
        .map(|value| std::panic::catch_unwind(|| summary(value)))
        .collect();
    for outcome in outcomes {
        let reply = outcome.expect("An invalid report shape must not panic");
        assert_eq!(
            reply,
            json!({"ok": false, "code": "state", "error": "A doctor report must be an object or null", "uncertain": false})
        );
        assert!(!reply.to_string().contains("private-report-input-canary"));
    }
}

#[test]
fn a_legacy_null_report_keeps_its_existing_summary_fields() {
    assert_eq!(
        summary(json!(null)),
        json!({"display": null, "helper": {"name": null, "uid": null}})
    );
}

#[test]
fn a_vm_that_may_not_record_says_so_first_in_its_guests_own_words_never_the_helpers() {
    let held = "Allow Atlas in Privacy & Security, Screen & System Audio Recording, in the VM's \
                window: agents' pictures wait for it.";
    let status = |capture: serde_json::Value| {
        json!({"ok": true, "proven": true, "desktop": {"name": "work"},
            "proof": {"capture": false, "input": true},
            "guest": {"permissions": {"screenCapture": false}, "capture": capture}})
    };

    let said = vm_first_step(&status(json!({"held": held}))).unwrap();
    let unsaid = vm_first_step(&status(json!({}))).unwrap();

    assert_eq!(said.code, atlas_core::error::Code::Permission);
    assert_eq!(said.error, held);
    assert_eq!(
        said.details["next"],
        "Ask the person to open work's window with atlas desktop maintain work and allow Atlas \
         in Privacy & Security, Screen & System Audio Recording, there."
    );
    assert!(unsaid.error.contains("In the VM's window"), "{unsaid:?}");
    for step in [said, unsaid] {
        let shown = serde_json::to_string(&step).unwrap();
        assert!(!shown.contains("helper"), "{shown}");
    }
}

#[test]
fn a_vm_whose_guest_says_macos_is_asking_or_its_display_is_asleep_is_warned_of_and_still_ready() {
    let status = |asking: bool, asleep: bool, proven: bool| {
        json!({"ok": true, "proven": proven, "ready": true, "desktop": {"name": "work"},
            "proof": {"capture": true, "input": true},
            "guest": {"permissions": {"screenCapture": true, "asking": asking},
                "display": {"width": 1920.0, "height": 1200.0, "scale": 1.0, "asleep": asleep}}})
    };

    let both = vm_screen_warnings("work", &status(true, true, true));
    let neither = vm_screen_warnings("work", &status(false, false, true));
    let unproven = vm_screen_warnings("work", &status(true, true, false));
    // An older guest says neither.
    let older = vm_screen_warnings(
        "work",
        &json!({"ok": true, "proven": true, "guest": {"permissions": {"screenCapture": true}}}),
    );

    assert_eq!(
        both,
        [
            "macOS is asking something in work, in an alert over part of its screen. Ask the \
             person to open work's window with atlas desktop maintain work and answer it there; \
             never answer it for them.",
            "work's display is asleep. Atlas wakes it before a picture.",
        ]
    );
    assert!(neither.is_empty() && unproven.is_empty() && older.is_empty());
    let report = with_vm_report(status(true, false, true), true);
    let warnings = report["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|warning| warning == &json!(both[0])),
        "{report}"
    );
    assert_eq!(
        report["ready"], true,
        "a warning, never a refusal: {report}"
    );
}
