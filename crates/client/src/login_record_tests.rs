use super::*;

fn listed(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_helper_that_logged_out_and_is_still_listed_left_its_record() {
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &listed(&["sam", "atlas"])),
        LoginRecord::Left {
            name: "atlas".to_owned()
        }
    );
}

#[test]
fn a_helper_that_logged_out_and_is_not_listed_left_nothing() {
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &listed(&["sam"])),
        LoginRecord::Clear
    );
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &listed(&["sam", "atlas2"])),
        LoginRecord::Clear,
        "another account's name that starts the same is not the helper's"
    );
}

#[test]
fn a_helper_that_is_logged_in_is_rightly_listed() {
    for names in [&["sam", "atlas"][..], &["sam"], &[]] {
        assert_eq!(
            LoginRecord::of("atlas", Some(false), &listed(names)),
            LoginRecord::Clear,
            "{names:?}"
        );
    }
}

#[test]
fn a_log_out_that_could_not_be_told_says_nothing_of_the_record() {
    for names in [&["sam", "atlas"][..], &["sam"], &[]] {
        assert_eq!(
            LoginRecord::of("atlas", None, &listed(names)),
            LoginRecord::Unknown,
            "{names:?}"
        );
    }
}

#[test]
fn a_list_with_nobody_on_it_could_not_be_read() {
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &[]),
        LoginRecord::Unknown
    );
}
