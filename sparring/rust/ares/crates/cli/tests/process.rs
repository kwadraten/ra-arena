use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn live_pipe_can_read_each_reply_before_eof() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ares-bot"))
        .arg("--wait")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut reply = || {
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or_else(|err| {
                let _ = child.kill();
                let _ = child.wait();
                panic!("missing flushed reply: {err}");
            })
    };
    writeln!(input, "BOOT").unwrap();
    assert!(reply().contains(r#""type":"ready""#));
    writeln!(input, r#"{{"tick":16}}"#).unwrap();
    assert_eq!(reply(), r#"{"type":"act","tick":16,"actionIds":[]}"#);
    drop(input);
    assert!(child.wait().unwrap().success());
}
