// SPDX-License-Identifier: GPL-3.0-or-later
//! The public CLI exposes local listener information.
use std::process::Command;

#[test]
fn command_list_exposes_local_addresses_only() {
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    let names = help
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>();
    assert!(names.contains(&"addresses"));
    assert!(!names.contains(&"address") && !names.contains(&"tunnel"));
}
