use super::*;

// Nothing here says the person is active: that would wake the display of
// the Mac the tests run on.

#[test]
fn the_display_is_held_awake_until_the_hold_is_dropped() {
    let held = Awake::hold().expect("macOS takes the assertion");
    let assertion = held.0;

    drop(held);

    // Let go already: macOS has no such assertion to release again.
    assert_ne!(IOPMAssertionRelease(assertion), SUCCESS);
}

#[test]
fn two_holds_are_two_assertions_each_let_go_alone() {
    let first = Awake::hold().expect("macOS takes the assertion");
    let second = Awake::hold().expect("macOS takes another");

    assert_ne!(first.0, second.0);
    let kept = second.0;
    drop(first);

    // The second is still held: releasing it by hand succeeds once.
    std::mem::forget(second);
    assert_eq!(IOPMAssertionRelease(kept), SUCCESS);
}

#[test]
fn whether_the_display_is_asleep_is_read_without_waking_it() {
    let before = display_asleep();

    assert_eq!(display_asleep(), before);
}
