use super::*;
use std::{
    fs::{self, OpenOptions},
    io::Write,
};

const START: &str = "2027-01-02 09:00:00:000 [INFO] Remotely connecting to 192.0.2.1...";
const SERVER: &str = "2027-01-02 09:00:00:087 [INFO] Received server config, server: 0.26.1, os: ANDROID, osVersion: Android API 34";
const AUDIO: &str = "2027-01-02 09:00:01:150 [INFO] New audio config...";
const STOP: &str = "2027-01-02 10:00:00:098 [INFO] Stopping the player, reason: unknown";
const STOPPED: &str = "2027-01-02 10:00:00:154 [INFO] Stopped listening to audio packets";
fn start() -> u64 {
    timestamp(START).unwrap()
}
fn connected() -> Session {
    let mut s = Session::default();
    for line in [START, SERVER, AUDIO] {
        s.line(line)
    }
    assert_eq!(
        s.reconcile(start() + 1500, true, true),
        (Status::Connected, None)
    );
    s
}

#[test]
fn requires_android_handshake_audio_and_tcp_in_the_same_session() {
    let mut s = Session::default();
    s.line("2027-01-02 08:59:19:000 [INFO] Connection ready");
    assert_eq!(s.reconcile(start(), true, true).0, Status::Unknown);
    s.line(START);
    s.line(AUDIO);
    assert_eq!(s.reconcile(start(), true, true).0, Status::Connecting);
    s.line(SERVER);
    assert_eq!(s.reconcile(start(), true, true).0, Status::Connecting);
    s.line(AUDIO);
    assert_eq!(s.reconcile(start(), false, true).0, Status::Connecting);
    assert_eq!(s.reconcile(start(), true, true).0, Status::Connected);
    s.line(START);
    s.line(&SERVER.replace("ANDROID", "WINDOWS"));
    s.line(AUDIO);
    assert_ne!(s.reconcile(start(), true, true).0, Status::Connected);
}

#[test]
fn early_reminder_once_per_connection_and_optional() {
    let mut s = connected();
    for (ms, enabled, want) in [
        (55 * MINUTE - 1, true, None),
        (55 * MINUTE, false, None),
        (55 * MINUTE, true, Some(Notice::FiveMinutesLeft)),
        (56 * MINUTE, true, None),
    ] {
        assert_eq!(s.reconcile(start() + ms, true, enabled).1, want);
    }
    s.line(STOP);
    for line in [START, SERVER, AUDIO] {
        s.line(&line.replace("09:", "11:"));
    }
    assert_eq!(
        s.reconcile(start() + 175 * MINUTE, true, true).1,
        Some(Notice::FiveMinutesLeft)
    );
    assert_eq!(
        connected().reconcile(start() + 60 * MINUTE, true, true).1,
        None
    );
}

#[test]
fn manual_stop_and_historical_events_never_notify() {
    let at = timestamp(STOP).unwrap();
    let mut s = connected();
    s.line(&STOP.replace("unknown", "user_requested"));
    s.line(STOPPED);
    assert_eq!(s.reconcile(at, false, true), (Status::Disconnected, None));
    let mut history = Session::default();
    for line in [START, SERVER, AUDIO, STOP] {
        history.line(line);
    }
    assert_eq!(history.reconcile(at, false, true).1, None);
    let mut stale = connected();
    stale.line(STOP);
    assert_eq!(stale.reconcile(at + MINUTE + 1, false, true).1, None);
}

#[test]
fn stop_waits_for_tcp_and_deduplicates_even_without_packet_stop() {
    let at = timestamp(STOP).unwrap();
    let mut s = connected();
    s.line(STOP);
    assert_eq!(s.reconcile(at, true, true), (Status::Unknown, None));
    assert_eq!(
        s.reconcile(at + 3000, false, true),
        (Status::Disconnected, Some(Notice::Limit))
    );
    s.line(STOPPED);
    assert_eq!(s.reconcile(at + 6000, false, true).1, None);
    let mut early = connected();
    early.line(&STOP.replace("10:00:", "09:45:"));
    assert_eq!(
        early.reconcile(start() + 45 * MINUTE, false, true).1,
        Some(Notice::Lost)
    );
}

#[test]
fn retry_needs_recovery_and_a_fresh_connection_supersedes_stop() {
    let mut s = connected();
    s.line(STOPPED);
    assert_eq!(s.reconcile(start(), false, true), (Status::Retrying, None));
    s.line("2027-01-02 10:00:04:100 [INFO] Retry succeeded, playback resumed");
    assert_eq!(
        s.reconcile(start() + 60 * MINUTE + 5000, true, true),
        (Status::Connected, None)
    );
    s.line(STOP);
    s.line(START);
    assert_eq!(
        s.reconcile(start(), false, true),
        (Status::Connecting, None)
    );
}

#[test]
fn transient_socket_loss_recovers_but_persistent_loss_alerts_only_once() {
    let mut s = connected();
    let at = start() + MINUTE;
    assert_eq!(s.reconcile(at, false, true), (Status::Retrying, None));
    assert_eq!(
        s.reconcile(at + 3000, true, true),
        (Status::Connected, None)
    );
    assert_eq!(s.reconcile(at + MINUTE, false, true).1, None);
    assert_eq!(
        s.reconcile(at + 6 * MINUTE, false, true),
        (Status::Disconnected, Some(Notice::Lost))
    );
    assert_eq!(s.reconcile(at + 7 * MINUTE, false, true).1, None);
    let mut manual = connected();
    manual.reconcile(at, false, true);
    manual.line(&STOP.replace("unknown", "user_requested"));
    assert_eq!(manual.reconcile(at + 6 * MINUTE, false, true).1, None);
}

#[test]
fn bounded_tail_handles_partial_lines_bad_bytes_io_errors_and_rotation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("main.log");
    let mut reader = Reader::default();
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(&vec![b'x'; MAX_READ as usize * 5]).unwrap();
    write!(f, "\n{START}\n{SERVER}\n").unwrap();
    f.write_all(b"bad device \xff\n").unwrap();
    write!(f, "{}", &AUDIO[..32]).unwrap();
    assert_eq!(
        reader.poll(&path, || Ok(true), start(), true).0,
        Status::Connecting
    );
    let offset = reader.offset;
    assert_eq!(
        reader.poll(&path, || Ok(true), start(), true).0,
        Status::Connecting
    );
    assert_eq!(reader.offset, offset);
    writeln!(f, "{}", &AUDIO[32..]).unwrap();
    drop(f);
    assert_eq!(
        reader.poll(
            &path,
            || Err(io::ErrorKind::PermissionDenied.into()),
            start(),
            true
        ),
        (Status::Unknown, None)
    );
    assert_eq!(
        reader.poll(&path, || Ok(true), start(), true).0,
        Status::Connected
    );
    fs::rename(&path, tmp.path().join("old.log")).unwrap();
    assert_eq!(
        reader.poll(&path, || Ok(false), start(), true),
        (Status::Unknown, None)
    );
    fs::write(&path, format!("{STOP}\n")).unwrap();
    assert_eq!(
        reader
            .poll(&path, || Ok(false), timestamp(STOP).unwrap(), true)
            .1,
        Some(Notice::Limit)
    );
    fs::write(&path, format!("{START}\n")).unwrap();
    assert_eq!(
        reader.poll(&path, || Ok(false), start(), true).0,
        Status::Connecting
    );
}

#[test]
#[ignore = "samples local Windows TCP table and a temporary incremental log for 30 seconds"]
fn measure_monitor() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("sample.log");
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap();
    f.write_all(&vec![b'x'; 5 * 1024 * 1024]).unwrap();
    writeln!(f, "\n{START}\n{SERVER}\n{AUDIO}").unwrap();
    let mut reader = Reader::default();
    for _ in 0..10 {
        writeln!(f, "{AUDIO}").unwrap();
        let _ = reader.poll(&path, super::super::native::connected, now(), true);
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    let before = reader.offset;
    let clock = std::time::Instant::now();
    for _ in 0..500 {
        writeln!(f, "{AUDIO}").unwrap();
        let _ = reader.poll(&path, super::super::native::connected, now(), true);
    }
    println!(
        "500 polls: {:?}, incremental bytes: {}, retained capacity: {}",
        clock.elapsed(),
        reader.offset - before,
        reader.partial.capacity()
    );
}
