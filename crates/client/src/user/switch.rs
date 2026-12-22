//! `atlas switch`: switching to another login, such as the helper. It
//! shows the login window; the person picks the account there and types
//! its password. Nothing here sees or stores a password.
//!
//! The login framework's per-account switch takes an undocumented
//! dictionary, so its login-window call is used, which shows every account
//! and leaves this login running. A lock screen may offer no way to another
//! account, so the screen is locked only where the login window did not
//! come up.
use atlas_core::error::{Code, Error, Result};
use serde::Serialize;
use serde_json::{Value, json};
use std::process::Command;

/// A login the person can switch to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Account {
    pub name: String,
    pub uid: u32,
    #[serde(rename = "realName")]
    pub real_name: Option<String>,
    /// The configured helper.
    pub helper: bool,
}

/// Parse `dscl . -list /Users UniqueID` into (name, uid) for ordinary logins.
fn parse_accounts(listing: &str) -> Result<Vec<(String, u32)>> {
    let mut accounts = Vec::new();
    for line in listing.lines() {
        let unreadable = || Error::new(Code::Switch, "Could not read an account's user ID");
        let mut columns = line.split_whitespace();
        let name = columns.next().ok_or_else(unreadable)?;
        let uid = columns
            .next()
            .and_then(|word| word.parse::<i64>().ok())
            .ok_or_else(unreadable)?;
        if uid < 0 {
            continue;
        }
        let uid = u32::try_from(uid).map_err(|_| unreadable())?;
        // System accounts live below the first user ID or start with an
        // underscore.
        if uid >= atlas_core::account::FIRST_USER_UID && !name.starts_with('_') {
            accounts.push((name.to_owned(), uid));
        }
    }
    Ok(accounts)
}

/// Accounts other than this one, the helper first.
///
/// # Errors
///
/// Returns account-enumeration or identity failures instead of reporting an incomplete list
/// as complete.
pub fn accounts(helper: Option<u32>) -> Result<Vec<Account>> {
    let output = atlas_core::bounded::output(
        Command::new("/usr/bin/dscl").args([".", "-list", "/Users", "UniqueID"]),
        atlas_core::bounded::LOOKUP,
    )?;

    // A failed listing is an error, never "no other accounts".
    if !output.status.success() {
        return Err(Error::new(
            Code::Switch,
            format!(
                "macOS could not list the accounts: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        ));
    }

    let me = nix::unistd::getuid().as_raw();
    listed(
        std::str::from_utf8(&output.stdout)
            .map_err(|_| Error::new(Code::Switch, "Could not read the accounts"))?,
        me,
        helper,
        atlas_core::user::account::real_name,
    )
}

/// The ordinary logins in `listing` other than `me`, the helper first,
/// then by user ID.
fn listed(
    listing: &str,
    me: u32,
    helper: Option<u32>,
    real_name: impl Fn(&str) -> Option<String>,
) -> Result<Vec<Account>> {
    let mut accounts: Vec<Account> = parse_accounts(listing)?
        .into_iter()
        .filter(|(_, uid)| *uid != me)
        .map(|(name, uid)| Account {
            real_name: real_name(&name),
            helper: Some(uid) == helper,
            name,
            uid,
        })
        .collect();
    accounts.sort_by_key(|account| (!account.helper, account.uid));
    Ok(accounts)
}

/// The other accounts that are standard (not administrators): the ones
/// that can be the helper.
///
/// # Errors
///
/// Returns directory-service enumeration failures; only accounts whose standard-account
/// status is known are offered.
pub fn standard_accounts() -> Result<Vec<Account>> {
    Ok(accounts(None)?
        .into_iter()
        .filter(|account| atlas_core::user::account::administrator(&account.name) == Some(false))
        .collect())
}

/// A no-argument function of the login framework, resolved at run time so
/// a macOS without it reports an error instead of failing to start.
#[allow(unsafe_code, reason = "FFI: a private framework, loaded with dlopen")]
fn login_symbol(symbol: &std::ffi::CStr) -> Result<extern "C" fn() -> i32> {
    const FRAMEWORK: &std::ffi::CStr =
        c"/System/Library/PrivateFrameworks/login.framework/Versions/A/login";

    let unavailable = || {
        Error::new(
            Code::Switch,
            "This macOS cannot lock the screen or show the login window from here",
        )
    };

    // SAFETY: a NUL-terminated path; the handle stays open for the process.
    let handle = unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY) };
    if handle.is_null() {
        return Err(unavailable());
    }

    // SAFETY: a live handle and a NUL-terminated symbol name.
    let function = unsafe { libc::dlsym(handle, symbol.as_ptr()) };
    if function.is_null() {
        return Err(unavailable());
    }

    // SAFETY: the login calls used here take no arguments and return a
    // status (as Chromium's login_util declares them).
    Ok(unsafe { std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn() -> i32>(function) })
}

/// Whether this login's screen is locked now, from the window server; none
/// when the window server gave no session to read. An unlocked session has
/// no lock entry at all.
fn lock_state() -> Option<bool> {
    let record = atlas_native::native::cf::session()?;
    Some(atlas_native::native::cf::boolean(&record, "CGSSessionScreenIsLocked") == Some(true))
}

/// Whether this login's screen is locked now, from the window server.
fn screen_locked() -> bool {
    lock_state() == Some(true)
}

/// Wait up to `seconds` for the screen to report locked.
fn locked_within(seconds: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < deadline {
        if screen_locked() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    false
}

/// Lock the screen now, so the person can choose another account from the
/// lock screen; confirmed from the window server, not assumed. Only the
/// lock asked for: the display is never put to sleep instead. Every caller,
/// including switch-to and lock-only commands, must be on the console.
///
/// # Errors
///
/// Returns failures locating or invoking macOS's screen-lock operation. The caller must
/// coordinate this physical transition with the person.
pub fn lock_screen() -> Result<Value> {
    let lock = login_symbol(c"SACLockScreenImmediate")?;
    lock_screen_using(
        nix::unistd::getuid().as_raw(),
        atlas_native::native::session_info,
        || {
            lock();
        },
        || locked_within(5),
    )
}

fn lock_screen_using(
    uid: u32,
    session: impl FnOnce() -> Result<Value>,
    lock: impl FnOnce(),
    confirmed: impl FnOnce() -> bool,
) -> Result<Value> {
    // Read this process's graphical session immediately before the call.
    if !on_screen(uid, session)? {
        return Err(off_screen());
    }
    lock();

    if !confirmed() {
        return Err(Error::new(
            Code::Switch,
            "The screen could not be locked from here; lock it from the Apple menu",
        ));
    }

    Ok(json!({"ok": true, "locked": true}))
}

/// Whether this login, `uid`'s, is known to be off the Mac's screen now.
fn left(uid: u32) -> bool {
    on_screen(uid, atlas_native::native::session_info).is_ok_and(|on| !on)
}

/// Wait up to `seconds` for this login, `uid`'s, to leave the screen.
fn left_within(uid: u32, seconds: u64) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    while std::time::Instant::now() < deadline {
        if left(uid) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    false
}

/// What asking macOS for the login window came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginWindow {
    /// It took the screen: this login is behind it.
    Shown,
    /// This macOS has no such call, or refused it.
    Refused,
    /// macOS accepted the call, and this login is still on screen.
    Late,
}

/// Show the login window with its account list, leaving this login running
/// behind it; confirmed by this login leaving the screen, not assumed. The
/// caller must be on the console.
fn show_login_window(uid: u32) -> Result<LoginWindow> {
    show_login_window_using(
        uid,
        atlas_native::native::session_info,
        login_symbol(c"SACSwitchToLoginWindow")
            .ok()
            .map(|show| move || show()),
        || left_within(uid, 10),
    )
}

fn show_login_window_using(
    uid: u32,
    session: impl FnOnce() -> Result<Value>,
    show: Option<impl FnOnce() -> i32>,
    left: impl FnOnce() -> bool,
) -> Result<LoginWindow> {
    // Read this process's graphical session immediately before the call.
    if !on_screen(uid, session)? {
        return Err(off_screen());
    }
    // The call answers at once, and refuses outside a graphical login.
    if show.is_none_or(|show| show() != 0) {
        return Ok(LoginWindow::Refused);
    }

    Ok(if left() {
        LoginWindow::Shown
    } else {
        LoginWindow::Late
    })
}

/// Hand the screen over for a switch: to the login window, else to the lock
/// screen. Whether the login window is what the person now sees.
///
/// A lock that fails after macOS accepted the login window is no failure
/// once this login has `left` the screen: the login window came up late.
fn hand_over(
    window: LoginWindow,
    lock: impl FnOnce() -> Result<Value>,
    left: impl FnOnce() -> bool,
) -> Result<bool> {
    match window {
        LoginWindow::Shown => Ok(true),
        LoginWindow::Refused => lock().map(|_| false),
        LoginWindow::Late => match lock() {
            Ok(_) => Ok(false),
            Err(_) if left() => Ok(true),
            Err(error) => Err(error),
        },
    }
}

/// The refusal for a login that is not on the Mac's screen.
fn off_screen() -> Error {
    not_ready("this login must be on screen at the Mac to switch accounts or lock the screen.")
}

/// How far apart two looks must both find the person using this login
/// before work that would otherwise land on a switch may start.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(1500);

/// Wait, for at most `limit`, until the person is using this login on two
/// looks in a row, [`SETTLE`] apart: on the Mac's screen and unlocked, read
/// from the window server. While they are still at the login window, or
/// unlocking after a switch back, they are not.
///
/// # Errors
///
/// Returns an identity error at once when this process's graphical session
/// can't be verified as this login's, as from a remote shell, and a
/// not-ready error once `limit` passes.
pub async fn until_back(limit: std::time::Duration) -> Result<()> {
    let uid = nix::unistd::getuid().as_raw();
    until_back_using(
        || Ok(on_screen(uid, atlas_native::native::session_info)? && lock_state() == Some(false)),
        limit,
    )
    .await
}

/// [`until_back`], reading whether the person uses this login from `look`.
async fn until_back_using(
    mut look: impl FnMut() -> Result<bool>,
    limit: std::time::Duration,
) -> Result<()> {
    let deadline = tokio::time::Instant::now() + limit;
    let mut seen = false;
    loop {
        let using = look()?;
        if seen && using {
            return Ok(());
        }
        seen = using;
        if tokio::time::Instant::now() + SETTLE > deadline {
            return Err(Error::new(
                Code::NotReady,
                "You're not back in your own account yet. Try again once you are.",
            ));
        }
        tokio::time::sleep(SETTLE).await;
    }
}

/// Whether login `uid`, whose graphical session `session` reads, is on the
/// Mac's screen. A console owner's UID alone cannot prove that this
/// session is there, so the session must be `uid`'s and graphical.
fn on_screen(uid: u32, session: impl FnOnce() -> Result<Value>) -> Result<bool> {
    let proof = session()?;
    if proof["uid"].as_u64() != Some(u64::from(uid)) || proof["hasGraphicAccess"] != true {
        return Err(Error::new(
            Code::Identity,
            "Atlas could not verify this login's graphical session.",
        ));
    }

    Ok(proof["onConsole"] == true)
}

/// What the switch needs to know of the account it switches to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    /// Its user ID.
    uid: u32,
    /// It is the configured helper, whose account must be fit for Atlas.
    helper: bool,
    /// It is the person this account is the helper of: switching to it is
    /// switching back.
    back: bool,
    /// Its desktop already runs: its loginwindow and its Dock.
    logged_in: bool,
    /// Its account exists.
    exists: bool,
    /// Its home folder exists and belongs to it.
    home_owned: bool,
    /// Whether it administers this Mac; unknown when `None`.
    administrator: Option<bool>,
    /// It is on screen already.
    on_console: bool,
}

/// The refusal for a switch that must wait, after "Atlas can't switch yet:".
fn not_ready(why: &str) -> Error {
    Error::new(Code::NotReady, format!("Atlas can't switch yet: {why}"))
}

/// Whether the switch to `target` may go ahead, given what would make a
/// new login hang now (`blockers`, `None` when they could not be read).
/// Nothing is locked when it may not. Only switching back from the helper
/// to the person's own desktop, already running and an account of its own,
/// starts no login and may pass what would hold up a new one, so the person
/// is never kept in the helper; even then a deleted account's login under
/// the helper's user ID, or anything about the person's own login, stops
/// it.
fn ready_to_switch(
    target: &Target,
    blockers: Option<&[atlas_core::user::logins::Blocker]>,
) -> Result<()> {
    let Some(blockers) = blockers else {
        return Err(not_ready("macOS didn't list its logins. Try again."));
    };
    let back = target.back && !target.helper && target.logged_in && target.exists;
    let holds = |blocker: &atlas_core::user::logins::Blocker| {
        !back
            || matches!(
                blocker,
                atlas_core::user::logins::Blocker::HelperLeftover { .. }
            )
            || blocker.uid() == Some(target.uid)
    };
    if let Some(blocker) = blockers.iter().find(|blocker| holds(blocker)) {
        return Err(not_ready(blocker.words()));
    }

    if target.helper {
        if !target.exists {
            return Err(not_ready("the helper account no longer exists."));
        }
        if !target.home_owned {
            return Err(not_ready(
                "the helper's home folder is missing or isn't its own.",
            ));
        }
        if target.administrator != Some(false) {
            return Err(not_ready(
                "the helper must be a standard account, not an administrator.",
            ));
        }
        if target.on_console {
            return Err(not_ready("the helper is already on screen."));
        }
    }

    Ok(())
}

/// The person this account is the helper of: the one whose request named
/// it, else the one its own background job works for.
fn person_of_this_helper() -> Option<u32> {
    let me = nix::unistd::getuid().as_raw();
    if let Some(pairing) =
        atlas_daemon::user::setup::pairing::request().filter(|pairing| pairing.helper_uid == me)
    {
        return Some(pairing.controller_uid);
    }

    let layout = atlas_daemon::user::setup::Layout {
        uid: me,
        home: atlas_core::config::home().ok()?,
        guard: None,
    };
    let plist =
        std::fs::read_to_string(layout.agent_plist(atlas_daemon::user::setup::LABEL)).ok()?;
    controller_in(&plist)
}

/// The account a helper job's definition `plist` works for.
fn controller_in(plist: &str) -> Option<u32> {
    let strings: Vec<&str> = plist
        .split("<string>")
        .skip(1)
        .filter_map(|rest| rest.split_once("</string>").map(|(value, _)| value))
        .collect();
    let at = strings
        .iter()
        .position(|value| *value == "--controller-uid")?;

    strings.get(at + 1)?.parse().ok()
}

/// [`Target`] for `account` as this Mac shows it now.
fn target(account: &Account) -> Target {
    use std::os::unix::fs::MetadataExt;

    let found = atlas_core::account::account_with_uid(account.uid)
        .ok()
        .flatten();
    let home_owned = found.as_ref().is_some_and(|found| {
        std::fs::symlink_metadata(&found.home)
            .is_ok_and(|metadata| metadata.is_dir() && metadata.uid() == account.uid)
    });

    Target {
        uid: account.uid,
        helper: account.helper,
        back: !account.helper && person_of_this_helper() == Some(account.uid),
        logged_in: atlas_core::user::logins::desktop_runs(account.uid) == Some(true),
        exists: found.is_some(),
        home_owned,
        administrator: atlas_core::user::account::administrator(&account.name),
        on_console: atlas_core::user::logins::console_owner() == Some(account.uid),
    }
}

/// Check that the switch to `account` may go ahead now, as
/// [`ready_to_switch`] decides, and note the check in the login timing.
///
/// # Errors
///
/// Rejects a changed, missing or unsuitable account before switching can be requested.
pub fn check(account: &Account) -> Result<()> {
    let helper = account.helper.then_some(account.uid);
    let blockers = atlas_core::user::logins::blockers_now(helper);
    atlas_core::user::login_log::mark(&format!(
        "switch.check blockers={}",
        blockers.as_ref().map_or(-1, |found| found.len() as i64)
    ));

    ready_to_switch(&target(account), blockers.as_deref())
}

/// Show the login window so the person can switch to `account` there, once
/// [`check`] lets the switch go ahead. Where macOS does not show it, the
/// screen is locked instead, for the person to switch from the lock screen.
///
/// # Errors
///
/// Returns account-validation or macOS switch-request failures. The caller must coordinate
/// the physical switch with the person.
pub fn to(account: &Account) -> Result<Value> {
    check(account)?;
    let shown = leave()?;
    if account.helper {
        atlas_core::user::login_log::mark(&format!("switch.locked helper={}", account.uid));
    }

    Ok(handed_over(
        account.real_name.as_deref().unwrap_or(&account.name),
        shown,
    ))
}

/// Show the login window for the person to choose any account there, as
/// where no settings say which one is the helper. Where macOS does not show
/// it, the screen is locked instead.
///
/// # Errors
///
/// Returns macOS switch-request failures. The caller must coordinate the
/// physical switch with the person.
pub fn to_any() -> Result<Value> {
    Ok(handed_over_to_any(leave()?))
}

/// Hand the screen over now. Whether the login window is what the person
/// sees, else the lock screen.
fn leave() -> Result<bool> {
    let uid = nix::unistd::getuid().as_raw();
    hand_over(show_login_window(uid)?, lock_screen, || left(uid))
}

/// Where the person finds `name` at the login window, which can open with
/// only their own account in view.
pub fn where_to_find(name: &str) -> String {
    format!("If only your own account shows there, move the pointer over it to see {name}.")
}

/// [`where_to_find`] where the account to choose is not known.
pub const WHERE_TO_FIND_ANY: &str =
    "If only one account shows there, move the pointer over it to see the others.";

/// What a switch to no account in particular reports, as [`handed_over`].
fn handed_over_to_any(shown: bool) -> Value {
    if shown {
        json!({
            "ok": true,
            "loginWindow": true,
            "next": format!("At the login window, choose the account and log in. {WHERE_TO_FIND_ANY}"),
        })
    } else {
        json!({
            "ok": true,
            "locked": true,
            "next": "On the lock screen, click Switch User, choose the account and log in.",
        })
    }
}

/// What a switch to the account people know as `name` reports: the login
/// window was `shown`, else the screen locked.
fn handed_over(name: &str, shown: bool) -> Value {
    if shown {
        json!({
            "ok": true,
            "loginWindow": true,
            "choose": name,
            "next": format!(
                "At the login window, choose {name} and log in. {}",
                where_to_find(name)
            ),
        })
    } else {
        json!({
            "ok": true,
            "locked": true,
            "choose": name,
            "next": format!("On the lock screen, click Switch User, choose {name} and log in."),
        })
    }
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
