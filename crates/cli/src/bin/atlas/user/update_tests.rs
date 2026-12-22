use super::*;

#[test]
fn the_helper_has_a_job_to_move_once_its_setup_is_recorded_or_its_daemon_answers() {
    assert!(has_helper_job(true, false), "a recorded setup");
    assert!(has_helper_job(false, true), "a daemon that answers");
    assert!(!has_helper_job(false, false));
}

#[test]
fn any_live_setup_record_blocks_app_replacement_but_archived_records_stay_intact() {
    let data = "Library/Application Support/Atlas";
    let agent = format!(
        "Library/LaunchAgents/{}.plist",
        atlas_daemon::user::setup::LABEL
    );
    for record in [
        format!("{data}/setup-503.json"),
        format!("{data}/helper-503.identity.json"),
        format!("{data}/helper-503.acceptance.json"),
        "shared/onboarding.json".to_owned(),
        "shared/atlas".to_owned(),
        agent,
    ] {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let settings = home.join(atlas_core::config::SETTINGS);
        let request = home.join("shared/onboarding.json");
        let archive = home.join(data).join("setup-503.123.uninstalled.json");
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        fs::write(&archive, "archived").unwrap();
        let check = || before_setup(&settings, home, Some(&request));
        check().unwrap();
        let path = home.join(&record);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "incomplete").unwrap();
        let error = check().unwrap_err();
        assert_eq!(error.code, Code::Config, "{record}");
        assert_eq!(error.details["path"], serde_json::json!(path));
        assert_eq!(fs::read_to_string(path).unwrap(), "incomplete");
        assert_eq!(fs::read_to_string(archive).unwrap(), "archived");
    }
}

#[test]
fn only_a_file_of_another_person_means_their_account_set_atlas_up() {
    let me = nix::unistd::getuid().as_raw();
    let path = Path::new("/Users/Shared/Atlas/atlas");
    assert!(another_accounts(path, me).is_none());
    assert!(another_accounts(path, 0).is_none());
    let refused = another_accounts(path, me + 1).unwrap();
    // Its own next step, never the usual advice to set Atlas up.
    let next = refused.details["next"].as_str().unwrap();
    assert!(!next.contains("atlas init"), "{next}");
    assert_eq!(refused.details["path"], serde_json::json!(path));
}

#[test]
fn a_linked_settings_folder_is_followed_but_a_dangling_one_still_blocks() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let settings = home.join(atlas_core::config::SETTINGS);
    let request = home.join("shared/onboarding.json");
    let check = || before_setup(&settings, home, Some(&request)).map(|_| ());
    let dotfiles = home.join("dotfiles");
    std::os::unix::fs::symlink(&dotfiles, home.join(".config")).unwrap();
    assert_eq!(check().unwrap_err().code, Code::Config);
    fs::create_dir(&dotfiles).unwrap();
    check().unwrap();
    fs::write(dotfiles.join("atlas.toml"), "incomplete").unwrap();
    assert_eq!(check().unwrap_err().code, Code::Config);
}

#[test]
fn a_dangling_shared_executable_link_also_blocks_an_update_before_setup() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let settings = home.join(atlas_core::config::SETTINGS);
    let request = home.join("shared/onboarding.json");
    let shared = home.join("shared/atlas");
    fs::create_dir(home.join("shared")).unwrap();
    std::os::unix::fs::symlink(home.join("gone"), &shared).unwrap();
    let error = before_setup(&settings, home, Some(&request)).unwrap_err();
    assert_eq!(error.code, Code::Config);
    assert_eq!(fs::read_link(shared).unwrap(), home.join("gone"));
}
