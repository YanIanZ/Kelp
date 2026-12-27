use kelp_server::protocol::{decode, decode_from, Direction::Server, Payload};

#[test]
fn tile_visual_uses_event_boundary() {
    for size in [56, 1024] {
        let mut frame = vec![0; 61 + size];
        frame[0] = 4;
        frame[4] = 5;
        frame[16] = 8;
        frame[60] = 1;
        let Payload::Update { extra, .. } = decode_from(Server, 0, &frame).unwrap() else {
            panic!()
        };
        assert_eq!(extra, &frame[60..60 + size]);
        assert!(decode(0, &frame).is_err());
        assert!(decode_from(Server, 0, &frame[..116]).is_err());
        *frame.last_mut().unwrap() = 1;
        assert!(decode_from(Server, 0, &frame).is_err());
    }
}

#[test]
fn server_trailer_is_never_client_input() {
    let mut b = [0; 61];
    b[0] = 4;
    b[60] = 7;
    assert!(decode_from(Server, 0, &b).is_ok());
    assert!(decode(0, &b).is_err());
    for k in [6, 7] {
        let p = [k, 0, 0, 0, 1];
        assert!(decode(0, &p).is_err());
        assert!(matches!(decode_from(Server,0,&p),Ok(Payload::Binary(_,body)) if body==[1]));
    }
}

#[test]
fn counted_records_are_bounded() {
    for (kind, widths) in [(9, &[8, 24][..]), (10, &[12, 8, 1, 3, 6, 8][..])] {
        let mut b = vec![kind, 0, 0, 0, 0, 0, 0, 0];
        for w in widths {
            b.push(1);
            b.resize(b.len() + w, 0);
        }
        b.push(99);
        assert!(decode_from(Server, 0, &b).is_ok());
        for i in 0..b.len() {
            assert!(decode_from(Server, 0, &b[..i]).is_err())
        }
        b.push(0);
        assert!(decode_from(Server, 0, &b).is_err());
        b[8] = 255;
        assert!(decode_from(Server, 0, &b).is_err());
    }
    let mut input = [0; 14];
    input[0] = 11;
    for n in 4..=14 {
        assert_eq!(decode(0, &input[..n]).is_ok(), (9..=13).contains(&n))
    }
    assert!(decode_from(Server, 0, &input[..13]).is_err());
    let mut attack = vec![0; 22];
    attack[0] = 10;
    attack[8] = 1;
    assert!(decode(0, &attack).is_ok());
    assert!(decode(0, &attack[..20]).is_err());
    attack.resize(9 + 17 * 12, 0);
    attack[8] = 17;
    assert!(decode(0, &attack).is_err());
}
