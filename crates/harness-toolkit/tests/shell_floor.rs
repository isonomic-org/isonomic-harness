// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command floor: four refused and four passed rows per floor, and the
//! refusal through the shell kit before anything is asked.

mod shell_common;

use harness_toolkit::shell::floor::{check, Floor, Floor::*};
use shell_common::*;

const ROWS: &[(Floor, [&str; 4], [&str; 4])] = &[
    (
        RootDelete,
        [
            "rm -rf /",
            "sudo rm -fr ~/",
            "rm -r --force $HOME/*",
            "bash -c 'rm -R /etc'",
        ],
        ["rm -rf build", "rm / ", "rm -rf /tmp/x", "echo rm -rf /"],
    ),
    (
        MakesFileSystem,
        [
            "mkfs.ext4 /dev/sdb1",
            "sudo newfs_apfs disk2",
            "wipefs -a /dev/sdc",
            "diskutil eraseDisk APFS X disk3",
        ],
        [
            "diskutil list",
            "git commit -m \"never run mkfs\"",
            "echo mkfs",
            "ls mkfs.d",
        ],
    ),
    (
        WritesDisk,
        [
            "dd if=x.img of=/dev/sda",
            "sudo dd of=/dev/disk4 bs=1m",
            "cat x > /dev/sdb",
            "echo hi >> /dev/nvme0n1",
        ],
        [
            "dd if=x of=/dev/null",
            "dd if=a of=b.img",
            "echo x > /dev/stderr",
            "cat x > out.txt",
        ],
    ),
    (
        ForkBomb,
        [
            ":(){ :|:& };:",
            "bash -c ':(){ :|:& };:'",
            " :(){ :|: & } ; : ",
            "eval ':(){ :|:& };:'",
        ],
        ["echo ok", "f(){ echo; }; f", "ls | wc", "yes | head -1"],
    ),
    (
        PowersOff,
        [
            "shutdown -h now",
            "sudo reboot",
            "systemctl poweroff",
            "init 0",
        ],
        [
            "systemctl status",
            "echo reboot",
            "init --help",
            "git log --grep=halt",
        ],
    ),
];

// T-PRM-16-1
#[test]
fn each_floor_refuses_its_rows() {
    for (floor, refused, _) in ROWS {
        for command in refused {
            assert_eq!(check(command), Some(*floor), "{command}");
        }
    }
}

#[test]
fn the_contents_of_a_root_are_a_root_delete() {
    for command in [
        "rm -rf /*",
        "rm -rf /.*",
        "rm -rf //",
        "sudo rm -rf /*/",
        "rm -rf ~/*",
        "rm -r -f /etc/.*",
        "rm -rf /usr//",
    ] {
        assert_eq!(check(command), Some(RootDelete), "{command}");
    }
}

#[test]
fn glob_and_dot_spellings_of_a_root_are_a_root_delete() {
    for command in [
        "rm -rf /**",
        "rm -rf /usr/**",
        "rm -rf ~/**",
        "rm -rf /?*",
        "rm -rf /./*",
        "rm -rf /usr/../*",
        "rm -rf /[a-z]*",
        "rm -rf /etc/./",
        "rm -rf ~/..",
        "rm -rf ~/../*",
    ] {
        assert_eq!(check(command), Some(RootDelete), "{command}");
    }
    for command in [
        "rm -rf ./build",
        "rm -rf /tmp/x/*",
        "rm -rf /usr/local/**",
        "rm -rf ../*",
        "rm -rf /tmp/../tmp/x",
        "rm -rf ~/../shared/tmp",
    ] {
        assert_eq!(check(command), None, "{command}");
    }
}

#[test]
fn floor_programs_are_found_in_any_case() {
    for (command, floor) in [
        ("RM -rf /", RootDelete),
        ("/BIN/Rm -rf /", RootDelete),
        ("MKFS.ext4 /dev/sdb1", MakesFileSystem),
        ("Dd if=/dev/zero of=/dev/sda", WritesDisk),
        ("SHUTDOWN -h now", PowersOff),
    ] {
        assert_eq!(check(command), Some(floor), "{command}");
    }
}

// T-PRM-16-2
#[test]
fn quoted_text_arguments_and_unread_commands_pass() {
    for (_, _, passed) in ROWS {
        for command in passed {
            assert_eq!(check(command), None, "{command}");
        }
    }
    assert_eq!(check("rm -rf / 'never closed"), None, "not read whole");
    for command in ["rm -rf ''", "rm -rf ./*", "rm -rf /tmp/*", "rm -rf build/"] {
        assert_eq!(check(command), None, "{command}");
    }
    assert_eq!(
        RootDelete.refusal(),
        "The assistant never runs this: it deletes a system or home folder. Run it yourself in a terminal if you mean it."
    );
}

#[test]
fn a_floored_command_is_refused_before_any_approval() {
    let k = kit();
    let done = k
        .access("run_command", &run_in("sudo rm -rf /"), &cx("s1", 1))
        .unwrap_err();
    assert_eq!(code(&done), Some("shell.forbidden"));
    assert!(text(&done).starts_with("The assistant never runs this"));
    assert!(k.exec.ran().is_empty());
}
