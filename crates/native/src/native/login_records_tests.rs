use super::*;

fn field<const N: usize>(text: &[u8]) -> [libc::c_char; N] {
    let mut field = [0; N];
    for (place, byte) in field.iter_mut().zip(text) {
        *place = libc::c_char::from_ne_bytes([*byte]);
    }
    field
}

#[test]
fn a_field_ends_at_its_first_zero() {
    assert_eq!(text(&field::<32>(b"console")), "console");
    assert_eq!(text(&field::<32>(b"atlas\0left over")), "atlas");
    assert_eq!(text(&field::<32>(b"")), "");
}

#[test]
fn a_field_filled_to_its_end_is_read_whole() {
    assert_eq!(text(&field::<8>(b"ttys0123")), "ttys0123");
}

#[test]
fn bytes_that_are_not_text_do_not_stop_the_reading() {
    assert_eq!(text(&field::<8>(&[b'a', 0xff, b'b'])), "a\u{fffd}b");
}

#[test]
#[ignore = "needs a login at the screen of this Mac and a shell that may read its login records"]
fn macos_lists_the_login_at_the_screen() {
    let records = read();

    assert!(
        records
            .iter()
            .any(|record| record.line == "console" && !record.user.is_empty()),
        "{} records, none at the screen",
        records.len()
    );
    assert_eq!(read(), records, "a second look reads the same records");
}
