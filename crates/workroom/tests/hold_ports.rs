//! `workroom hold-ports -- PROGRAM ...` holds the Node debugger's port (`fence::bwrap::INSPECTOR_PORT`, 9229) on
//! loopback and then becomes PROGRAM, so that a Node runtime's inspector — which a command can open by sending the
//! agent `SIGUSR1` — cannot bind the port and drive the agent out with its sign-in. This runs the real subcommand
//! against a small program that tries to take the port itself.

mod common;

use std::process::Command;

// fits: crates/workroom/src/main.rs crates/fence/src/sys.rs crates/fence/src/bwrap.rs

/// A program that tries to bind the inspector's port and says whether it is free. It stands in for a Node runtime's
/// inspector, which opens on exactly this port with no fallback.
const TRY_BIND: &str = "import socket\ns = socket.socket()\ntry:\n    s.bind(('127.0.0.1', 9229))\n    print('FREE')\nexcept OSError:\n    print('HELD')\n";

fn run(program: &str, args: &[&str]) -> (i32, String) {
    let o = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run the program");
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).trim().to_string(),
    )
}

#[test]
fn the_holder_binds_the_inspectors_port_so_the_program_it_becomes_cannot() {
    // On its own, not through `hold-ports`, the program binds the port with no trouble when it is free. If something
    // already holds 9229 — an agent running this suite inside a sandbox where Workroom itself holds the port — the
    // control cannot tell that holder from ours, so skip rather than fail.
    let (_code, said) = run("/usr/bin/python3", &["-I", "-c", TRY_BIND]);
    if said != "FREE" {
        eprintln!("skipping: 127.0.0.1:9229 is already held in this environment ({said})");
        return;
    }

    // Through the real `workroom hold-ports` subcommand, the port is already held when the program begins, so its own
    // bind is refused: a Node inspector opened by `SIGUSR1` would be refused the very same way.
    let workroom = common::bin();
    let (code, said) = run(
        workroom.to_str().expect("the binary path"),
        &["hold-ports", "--", "/usr/bin/python3", "-I", "-c", TRY_BIND],
    );
    assert_eq!(
        said, "HELD",
        "the holder took the port before the program, so the program cannot (exit {code})"
    );
}
