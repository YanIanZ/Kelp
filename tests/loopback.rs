use comfort::prelude::*;
use kelp_server::{admission::Admission, protocol::*};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};
#[tokio::test]
#[ignore = "requires local ENet source via tools/loopback.sh"]
async fn enet_events() {
    let dir = std::path::PathBuf::from(std::env::var_os("KELP_FIXTURES").unwrap());
    let mut gate = Admission::new(64, 228).unwrap();
    let id = AccountId::new(7).unwrap();
    let pass = SecretValue::new(b"synthetic test passphrase".to_vec());
    let phc = PasswordVault::default().hash_password(&pass).unwrap();
    let mut transport = Command::new(dir.join("check"))
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut tx = transport.stdin.take().unwrap();
    let mut rx = transport.stdout.take().unwrap();
    let mut event = || {
        let mut len = [0u8];
        rx.read_exact(&mut len).unwrap();
        let mut buf = vec![0; usize::from(len[0])];
        rx.read_exact(&mut buf).unwrap();
        buf
    };
    let mut engine = ComfortEngine::new(ComfortConfig::default()).unwrap();
    engine.start().unwrap();
    for round in 0..2 {
        let peer = gate.connect(0).unwrap();
        let ticket = gate.issue(id, &phc, &pass).unwrap();
        let mut wire = b"\x01\0\0\0protocol|228\nltoken|".to_vec();
        wire.extend_from_slice(ticket.expose_bytes());
        wire.push(0);
        tx.write_all(&[u8::try_from(wire.len()).unwrap()]).unwrap();
        tx.write_all(&wire).unwrap();
        let login = event();
        assert_eq!(gate.login(peer, 0, &login).unwrap(), id);
        tx.write_all(&[1]).unwrap();
        let player = gate
            .spawn(
                engine.state_mut(),
                peer,
                WorldId::parse("TEST").unwrap(),
                4.,
                5.,
            )
            .unwrap();
        let movement = event();
        assert_eq!(
            gate.movement(engine.state_mut(), peer, 0, &movement)
                .unwrap(),
            player
        );
        engine.step_tick(round * 20).unwrap();
        assert_eq!(engine.state().players[&player].body.x, 4.5);
        assert_eq!(gate.receive(peer, 0, &movement).unwrap().0, id);
        tx.write_all(&[1]).unwrap();
        gate.disconnect(engine.state_mut(), peer).unwrap();
        assert!(engine.state().players.is_empty());
        assert!(gate.receive(peer, 0, &movement).is_err());
        let read = |index| std::fs::read(dir.join(format!("{round}-{index}.bin"))).unwrap();
        assert!(matches!(
            decode_from(Direction::Server, 0, &read(0)),
            Ok(Payload::Text(1, ""))
        ));
        let map = read(2);
        let Payload::Update { header, extra } = decode_from(Direction::Server, 0, &map).unwrap()
        else {
            panic!()
        };
        assert_eq!((header[0], extra.len(), extra[0]), (4, 8192, 21));
        assert_eq!(read(3), movement);
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_kelp-server"))
            .arg("replay")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&movement).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout)
            .unwrap()
            .contains("\"x\":4.5,\"y\":5,"));
    }
    engine.shutdown().unwrap();
    drop(tx);
    assert!(transport.wait().unwrap().success());
}
