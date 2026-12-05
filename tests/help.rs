//! The `-h` output of every binary matches what the Go version printed
//! (captured in tests/help/), so scripts and muscle memory keep working.

use std::process::Command;

fn help(binary: &str, expected: &str) {
    let out = Command::new(binary).arg("-h").output().unwrap();
    assert!(out.status.success(), "{binary} -h exited with {}", out.status);
    let text = String::from_utf8(out.stderr).unwrap();
    let (_, body) = text.split_once('\n').unwrap();
    let (_, want) = expected.split_once('\n').unwrap();
    assert_eq!(body, want, "{binary}");
}

#[test]
fn waity() {
    help(env!("CARGO_BIN_EXE_waity"), include_str!("help/waity.txt"));
}

#[test]
fn waity_bot() {
    help(env!("CARGO_BIN_EXE_waity-bot"), include_str!("help/waity-bot.txt"));
}

#[test]
fn waity_rcon() {
    help(env!("CARGO_BIN_EXE_waity-rcon"), include_str!("help/waity-rcon.txt"));
}

#[test]
fn record() {
    help(env!("CARGO_BIN_EXE_record"), include_str!("help/record.txt"));
}

#[test]
fn unknown_flags_exit_2() {
    let out = Command::new(env!("CARGO_BIN_EXE_waity")).arg("-nope").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("flag provided but not defined: -nope\nUsage of "));
}
