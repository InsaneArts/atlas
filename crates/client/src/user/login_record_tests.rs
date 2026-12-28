use super::*;

fn record(user: &str, line: &str) -> Record {
    Record {
        user: user.to_owned(),
        line: line.to_owned(),
    }
}

#[test]
fn every_login_at_the_screen_is_listed_by_its_account() {
    let listed = at_the_screen(vec![record("sam", "console"), record("atlas", "console")]);

    assert_eq!(listed, ["sam", "atlas"]);
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &listed),
        LoginRecord::Left {
            name: "atlas".to_owned()
        }
    );
}

#[test]
fn a_login_in_a_terminal_is_not_one_at_the_screen() {
    let listed = at_the_screen(vec![
        record("sam", "console"),
        record("sam", "ttys000"),
        record("atlas", "ttys003"),
    ]);

    assert_eq!(listed, ["sam"]);
    assert_eq!(
        LoginRecord::of("atlas", Some(true), &listed),
        LoginRecord::Clear
    );
}
