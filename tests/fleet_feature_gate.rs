#![cfg(not(feature = "fleet-core"))]
use std::{path::PathBuf, process::Command};
fn test_binary() -> PathBuf {
    std::env::var_os("FERROC_TEST_BINARY")
        .map(PathBuf::from)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_ferroc").into())
}
#[test]
fn default_binary_does_not_advertise_or_accept_fleet_setup() {
    let help = Command::new(test_binary()).arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        !text
            .lines()
            .any(|line| line.trim_start().starts_with("fleet "))
    );
    let out = Command::new(test_binary())
        .args(["fleet", "--help"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let out = Command::new(test_binary())
        .args(["fleet-dir", "--help"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        !text
            .lines()
            .any(|line| line.trim_start().starts_with("fleet-dir "))
    );
    let out = Command::new(test_binary())
        .args(["fleet-source-history", "--help"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        !text
            .lines()
            .any(|line| line.trim_start().starts_with("fleet-source-history "))
    );
    assert!(
        !text
            .lines()
            .any(|line| line.trim_start().starts_with("fleet-operator-draft "))
    );
    let draft = Command::new(test_binary())
        .args(["fleet-operator-draft", "--help"])
        .output()
        .unwrap();
    assert!(!draft.status.success());
    for subcommand in ["relay", "agent"] {
        let out = Command::new(test_binary())
            .args([subcommand, "--help"])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("--fleet-setup"));
    }
}
