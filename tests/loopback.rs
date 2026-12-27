use kelp_server::protocol::*;
#[test]
#[ignore = "requires local ENet source via tools/loopback.sh"]
fn enet_events() {
    let dir = std::path::PathBuf::from(std::env::var_os("KELP_FIXTURES").unwrap());
    for round in 0..2 {
        let read = |index| std::fs::read(dir.join(format!("{round}-{index}.bin"))).unwrap();
        assert!(matches!(decode(0, &read(0)), Ok(Payload::Text(1, ""))));
        assert_eq!(login_token(&read(1)).unwrap(), "fixture");
        let map = read(2);
        let Payload::Update { header, extra } = decode(0, &map).unwrap() else {
            panic!()
        };
        assert_eq!((header[0], extra.len(), extra[0]), (4, 8192, 21));
        assert_eq!(read(3), read(4));
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_kelp-server"))
            .arg("replay")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(&read(4)).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains("\"x\":4.5,\"y\":5,"));
    }
}
