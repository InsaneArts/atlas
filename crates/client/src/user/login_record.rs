//! macOS's records of who is logged in at the screen of this Mac, read for
//! the second login: whether its account is still on them once it has
//! logged out.
use crate::login_record::LoginRecord;
use atlas_native::native::login_records::{self, Record};

/// Where macOS records a login made at the screen, as `who` shows it.
const SCREEN: &str = "console";

/// [`LoginRecord`] now for the second login `uid`, whose account is `name`.
/// It lists this Mac's processes and reads macOS's records, so call it off
/// the async runtime.
pub fn now(uid: u32, name: &str) -> LoginRecord {
    LoginRecord::of(
        name,
        atlas_core::user::logins::logged_out(uid),
        &at_the_screen(login_records::read()),
    )
}

/// [`LoginRecord`] for the second login `login` once its log-out has been
/// seen to end. An account that could not be looked up is unknown.
pub(crate) async fn after_logout(login: &atlas_core::user::User) -> LoginRecord {
    let uid = login.uid;
    tokio::task::spawn_blocking(move || match atlas_core::account::account_with_uid(uid) {
        Ok(Some(account)) => LoginRecord::of(
            &account.name,
            Some(true),
            &at_the_screen(login_records::read()),
        ),
        Ok(None) | Err(_) => LoginRecord::Unknown,
    })
    .await
    .unwrap_or(LoginRecord::Unknown)
}

/// The accounts of `records` that logged in at the screen. A login in a
/// terminal, as from another computer, is one of its own: it says nothing
/// of the account's login at the screen.
fn at_the_screen(records: Vec<Record>) -> Vec<String> {
    records
        .into_iter()
        .filter(|record| record.line == SCREEN)
        .map(|record| record.user)
        .collect()
}

#[cfg(test)]
#[path = "login_record_tests.rs"]
mod tests;
