use buddy_host::*;
use std::{
    io::{BufRead, BufReader, Cursor, Write},
    net::TcpListener,
    process::{Command, Stdio},
    time::Duration,
};

#[test]
fn framing_round_trips_empty_one_mb_and_rejects_oversize() {
    for n in [0usize, 1, 1000, MAX_OUT] {
        let data = vec![b'x'; n];
        let mut buf = vec![];
        write_frame(&mut buf, &data).unwrap();
        assert_eq!(buf.len(), n + 4);
        assert_eq!(read_frame(&mut Cursor::new(buf)).unwrap().unwrap(), data);
    }
    assert!(
        write_frame(&mut vec![], &vec![0u8; MAX_OUT + 1]).is_err(),
        "browser limit"
    );
    let big = ((MAX_IN + 1) as u32).to_ne_bytes().to_vec();
    assert!(read_frame(&mut Cursor::new(big)).is_err(), "inbound limit");
    assert!(
        read_frame(&mut Cursor::new(Vec::<u8>::new()))
            .unwrap()
            .is_none(),
        "clean EOF"
    );
    let mut cut = 10u32.to_ne_bytes().to_vec();
    cut.extend(b"abc");
    assert!(
        read_frame(&mut Cursor::new(cut)).is_err(),
        "truncated frame"
    );
}

#[test]
fn origin_comes_from_chrome_or_firefox_arguments() {
    assert_eq!(
        origin_from_args(&["chrome-extension://abc/".into(), "--parent-window=0".into()]),
        "chrome-extension://abc/"
    );
    assert_eq!(
        origin_from_args(&[
            "C:\\x\\manifest.json".into(),
            "extension@downloadbuddy.app".into()
        ]),
        "extension@downloadbuddy.app"
    );
    assert_eq!(origin_from_args(&[]), "");
}

fn host(dir: &std::path::Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_buddy-host"));
    c.env("BUDDY_DATA_DIR", dir)
        .env("BUDDY_NO_LAUNCH", "1")
        .env("BUDDY_CONNECT_TIMEOUT_MS", "1500")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    c
}

#[test]
fn relays_in_both_directions_with_origin_and_auth() {
    let dir = tempfile::tempdir().unwrap();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(
        dir.path().join("ipc.json"),
        format!(
            "{{\"port\":{},\"token\":\"secret\"}}",
            l.local_addr().unwrap().port()
        ),
    )
    .unwrap();
    // a fake app: checks the auth line, then answers each message with {"re": id}, and pushes one message by itself
    let app = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut w = s.try_clone().unwrap();
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        let auth: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(auth["auth"], "secret");
        assert_eq!(auth["origin"], "chrome-extension://abc/");
        w.write_all(b"{\"ok\":true}\n").unwrap();
        w.write_all(b"{\"type\":\"status\",\"payload\":{}}\n")
            .unwrap();
        line.clear();
        r.read_line(&mut line).unwrap();
        let m: serde_json::Value = serde_json::from_str(&line).unwrap();
        w.write_all(
            format!(
                "{}\n",
                serde_json::json!({ "re": m["id"], "ok": true, "payload": m["payload"] })
            )
            .as_bytes(),
        )
        .unwrap();
    });

    let mut child = host(dir.path())
        .arg("chrome-extension://abc/")
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let push = read_frame(&mut stdout).unwrap().unwrap();
    assert!(String::from_utf8_lossy(&push).contains("\"status\""));
    write_frame(
        &mut stdin,
        br#"{"v":1,"id":"1","type":"hello","payload":{"a":"line\nbreak"}}"#,
    )
    .unwrap();
    let reply: serde_json::Value =
        serde_json::from_slice(&read_frame(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(reply["re"], "1");
    assert_eq!(reply["payload"]["a"], "line\nbreak");
    drop(stdin); // the browser closes the port: the host must exit
    let end = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        assert!(
            std::time::Instant::now() < end,
            "host did not exit after stdin closed"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    app.join().unwrap();
}

#[test]
fn reports_app_unavailable_and_answers_requests_instead_of_hanging() {
    let dir = tempfile::tempdir().unwrap(); // no ipc.json, and launching is disabled
    let mut child = host(dir.path()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let first: serde_json::Value =
        serde_json::from_slice(&read_frame(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(first["error"]["code"], "E_APP_UNAVAILABLE");
    // every request gets an answer, so the extension can fall back right away
    write_frame(
        &mut stdin,
        br#"{"v":1,"id":"7","type":"hello","payload":{}}"#,
    )
    .unwrap();
    let r: serde_json::Value =
        serde_json::from_slice(&read_frame(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(
        (r["re"].as_str(), r["ok"].as_bool()),
        (Some("7"), Some(false))
    );
    write_frame(
        &mut stdin,
        br#"{"v":1,"id":"8","type":"capture","payload":{}}"#,
    )
    .unwrap();
    let r: serde_json::Value =
        serde_json::from_slice(&read_frame(&mut stdout).unwrap().unwrap()).unwrap();
    assert_eq!(r["re"], "8");
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
