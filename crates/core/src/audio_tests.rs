use super::*;

fn busy() -> Snapshot {
    Snapshot {
        audio: Instance::new(10, [1, 0]),
        busy: true,
        agents: vec![
            (501, Instance::new(20, [2, 0])),
            (502, Instance::new(30, [3, 0])),
        ],
    }
}

fn line(pid: i32) -> String {
    format!(
        "2026-01-01 11:57:59.863 Df coreaudiod[10:abc] [com.apple.bluetooth:BTAudio] XPC incoming connection from <private> {pid}\n"
    )
}

#[test]
fn only_sustained_alternation_between_two_live_accounts_counts() {
    let pair = line(20) + &line(30);
    let burst = pair.repeat(15);
    let stream = burst.clone() + &burst.replace("57:59", "58:01");
    let a = busy();
    assert!(matches!(classify(&a, &a, &stream), Check::Competing(_)));
    let noisy = line(20) + &stream;
    assert!(matches!(classify(&a, &a, &noisy), Check::Competing(_)));
    let malformed = stream.clone() + " Df coreaudiod[10:abc] incomplete";
    assert_eq!(classify(&a, &a, &malformed), Check::Inconclusive);
    for ordinary in [
        line(20).repeat(10) + &stream,
        pair,
        burst.repeat(2),
        line(20).repeat(70),
        line(40) + &stream,
    ] {
        assert_eq!(classify(&a, &a, &ordinary), Check::Quiet);
    }
    let mut changed = busy();
    changed.agents[1].0 = 501;
    assert_eq!(classify(&changed, &changed, &stream), Check::Inconclusive);
}

#[test]
fn respawn_pid_reuse_or_an_unreadable_stream_cannot_confirm_a_loop() {
    let a = busy();
    let stream = (line(20) + &line(30)).repeat(30) + &line(20).replace("57:59", "58:01");
    for replacement in [Instance::new(40, [4, 0]), Instance::new(20, [5, 0])] {
        let mut after = busy();
        after.agents[0].1 = replacement;
        assert_eq!(classify(&a, &after, &stream), Check::Inconclusive);
    }
    for unavailable in ["", "access denied", "coreaudiod[10:abc] incomplete"] {
        assert_eq!(classify(&a, &a, unavailable), Check::Inconclusive);
    }
}
