//! `[permissions] saved` (RFC 0064): on by default; a project file may
//! only turn it off.

use super::*;

#[test]
fn saved_rules_are_on_unless_a_file_turns_them_off() {
    assert!(!ok(BASE).permissions.saved_off);
    assert!(
        ok(&with("[permissions]\nsaved = false\n"))
            .permissions
            .saved_off
    );
    assert!(
        !ok(&with("[permissions]\nsaved = true\n"))
            .permissions
            .saved_off
    );
    let config = load_with(
        &with(""),
        Some("[permissions]\nsaved = false\n"),
        &Environment::default(),
    )
    .unwrap();
    assert!(config.permissions.saved_off);
    // The user turns them off; a project cannot turn them on again.
    let e = errs(
        &with("[permissions]\nsaved = false\n"),
        Some("[permissions]\nsaved = true\n"),
    );
    assert!(
        e.iter()
            .any(|e| e.contains("permissions.saved") && e.contains("may not set saved to true")),
        "{e:?}"
    );
}
