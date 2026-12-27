use comfort::prelude::*;
use kelp_server::admission::Admission;

#[test]
fn bind_rotate_and_reject_stale_handles() -> ComfortResult<()> {
    let mut gate = Admission::new(64, 228)?;
    let id = AccountId::new(8).unwrap();
    let password = SecretValue::new(b"test-only passphrase".to_vec());
    let phc = PasswordVault::default().hash_password(&password)?;
    let issue = |gate: &mut Admission| -> ComfortResult<Vec<u8>> {
        let ticket = gate.issue(id, &phc, &password)?;
        let mut frame = b"\x01\0\0\0protocol|228\nltoken|".to_vec();
        frame.extend_from_slice(ticket.expose_bytes());
        frame.push(0);
        Ok(frame)
    };
    let a = gate.connect(1)?;
    let b = gate.connect(2)?;
    let mut login = issue(&mut gate)?;
    let packet = b"\x02\0\0\0action|enter_game\0";
    assert!(gate.receive(a, 0, packet).is_err());
    assert!(gate.login(a, 1, &login).is_err());
    login[13] = b'3';
    assert!(gate.login(a, 0, &login).is_err());
    login[13] = b'2';
    assert_eq!(gate.login(a, 0, &login)?, id);
    assert!(gate.login(b, 0, &login).is_err());
    assert!(gate.receive(a, 0, &login).is_err());
    assert!(gate.authorize(a, Permission::AdminMetricsRead).is_err());
    assert_eq!(gate.receive(a, 0, packet)?.0, id);
    let next = issue(&mut gate)?;
    assert!(gate.receive(a, 0, packet).is_err());
    assert_eq!(gate.login(b, 0, &next)?, id);
    assert!(gate.expire() == vec![a]);
    let c = gate.connect(1)?;
    assert!(gate.disconnect(a).is_err());
    gate.disconnect(b)?;
    assert!(gate.login(c, 0, &next).is_err());
    Ok(())
}
