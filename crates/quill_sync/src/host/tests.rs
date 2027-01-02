use super::*;
use crate::Client;

#[derive(Default)]
struct Example(Mutex<usize>);
impl Library for Example {
    fn catalog(&self) -> io::Result<Catalog> {
        let n = *self.0.lock().expect("count");
        let sessions = if n == 0 {
            Vec::new()
        } else {
            vec![Session {
                campaign_id: "campaign".into(),
                campaign: "The Glass Ferry".into(),
                id: "session".into(),
                name: "Trial voyage".into(),
                revision: n.to_string(),
                live: true,
            }]
        };
        Ok(Catalog {
            id: "desktop".into(),
            name: "Power Word Quill".into(),
            sessions,
            references: vec![Reference {
                campaign_id: "campaign".into(),
                campaign: "The Glass Ferry".into(),
                name: "Harbour Guide".into(),
                articles: vec!["Ferries".into(), "The last crossing".into()],
                active: true,
            }],
        })
    }
    fn transcript(&self, id: &str) -> io::Result<Arc<Vec<Line>>> {
        assert_eq!(id, "session");
        let n = *self.0.lock().expect("count");
        Ok(Arc::new(
            (0..n)
                .map(|i| Line {
                    id: i.to_string(),
                    time: format!("00:{:02}:{:02}", i / 60, i % 60),
                    speaker: if i % 2 == 0 { "Robin" } else { "Morgan" }.into(),
                    actor: Some(if i % 2 == 0 { "Ferryman" } else { "Scout" }.into()),
                    tag: "ic".into(),
                    microphone: None,
                    text: if i == 0 && n > 1 {
                        "The tide is turning."
                    } else {
                        "A lantern on the far shore."
                    }
                    .into(),
                    notes: if i == 0 {
                        vec![Note {
                            id: "note".into(),
                            text: "Find the old jetty".into(),
                            colour: 3,
                        }]
                    } else {
                        vec![]
                    },
                })
                .collect(),
        ))
    }
}
#[track_caller]
fn wait(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < end, "sync state timed out");
        thread::sleep(Duration::from_millis(25));
    }
}
#[test]
fn expired_admission_closes_socket_and_releases_slot() -> io::Result<()> {
    use std::io::Read;

    let dir = tempfile::tempdir()?;
    let host = Host::listen(
        dir.path(),
        Arc::new(Example::default()),
        Ipv4Addr::LOCALHOST,
    )?;
    let _code = host.pair()?;
    let mut peer = TcpStream::connect(host.address())?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    wait(|| {
        let mut sockets = host.shared.sockets.lock().expect("sockets");
        let Some(connection) = sockets.first_mut() else {
            return false;
        };
        assert!(connection.deadline.is_some_and(|end| end > Instant::now()));
        connection.deadline = Some(Instant::now());
        true
    });
    // The listener must close the socket before the worker's read timeout.
    assert_eq!(peer.read(&mut [0])?, 0);
    wait(|| host.shared.sockets.lock().expect("sockets").is_empty());
    Ok(())
}
#[test]
fn paired_live_patch_encrypted_restart_and_revocation() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let phone = tempfile::tempdir()?;
    let library = Arc::new(Example(Mutex::new(1)));
    let host = Host::listen(
        dir.path(),
        Arc::<Example>::clone(&library),
        Ipv4Addr::LOCALHOST,
    )?;
    let client = Client::start(phone.path(), [7; 32])?;
    let code = host.pair()?;
    client.pair(code.clone(), "Test device".into());
    wait(|| client.state().status == Status::AwaitingApproval);
    let device = host.pending().expect("enrollment");
    assert_eq!(client.state().fingerprint, device.id[..8]);
    assert!(client.state().catalog.is_none());
    assert!(host.decide("wrong", true).is_err());
    host.decide(&device.id, true)?;
    wait(|| client.state().status == Status::Connected);
    let other = tempfile::tempdir()?;
    let second = Client::start(other.path(), [8; 32])?;
    second.pair(code, "Replay".into());
    wait(|| second.state().status == Status::PairingFailed);
    assert!(host.pending().is_none());
    client.open("session");
    wait(|| client.state().lines.len() == 1);
    client.set_colour("note", 9);
    wait(|| client.state().lines[0].notes[0].colour == 9);
    *library.0.lock().expect("count") = 260;
    wait(|| client.state().lines.len() == 260);
    assert_eq!(client.state().lines[0].text, "The tide is turning.");
    assert_eq!(client.state().lines[0].notes[0].colour, 9);
    drop(host);
    wait(|| client.state().status == Status::Offline);
    drop(client);
    for file in fs::read_dir(phone.path().join("pwq-reader-v1"))? {
        let bytes = fs::read(file?.path())?;
        assert!(!String::from_utf8_lossy(&bytes).contains("shore"));
    }
    assert!(Client::start(phone.path(), [0; 32]).is_err());
    let reader = Client::start(phone.path(), [7; 32])?;
    reader.set_active(false);
    reader.open("session");
    wait(|| reader.state().lines.len() == 260);
    assert_eq!(reader.state().lines[0].notes[0].colour, 9);
    let host = Host::listen(
        dir.path(),
        Arc::<Example>::clone(&library),
        Ipv4Addr::LOCALHOST,
    )?;
    reader.discovered(vec![host.address().to_string()]);
    reader.set_active(true);
    wait(|| reader.state().status == Status::Connected);
    *library.0.lock().expect("count") = 0;
    wait(|| reader.state().cached.is_empty() && reader.state().session.is_none());
    host.revoke(&device.id)?;
    wait(|| reader.state().status == Status::Offline);
    assert!(trust_devices(dir.path())?.is_empty());
    reader.forget();
    wait(|| !reader.state().paired);
    assert!(reader.state().catalog.is_none());
    Ok(())
}
#[test]
fn reject_expire_cancel_and_wrong_pin() -> io::Result<()> {
    let d = tempfile::tempdir()?;
    let p = tempfile::tempdir()?;
    let host = Host::listen(d.path(), Arc::new(Example::default()), Ipv4Addr::LOCALHOST)?;
    let client = Client::start(p.path(), [1; 32])?;
    let code = host.pair()?;
    let (mut endpoint, token) = Endpoint::parse(&code)?;
    endpoint.cert = Identity::new()?.cert;
    client.pair(endpoint.invitation(&token), "Fake".into());
    wait(|| client.state().status == Status::PairingFailed);
    assert!(host.pending().is_none());
    client.pair(code, "Guest".into());
    wait(|| host.pending().is_some());
    let id = host.pending().expect("pending").id;
    host.decide(&id, false)?;
    wait(|| client.state().status == Status::PairingFailed);
    assert!(host.devices().is_empty());
    client.pair(host.pair()?, "Guest".into());
    wait(|| host.pending().is_some());
    host.cancel_pairing();
    assert!(host.decide(&id, true).is_err());
    wait(|| client.state().status == Status::PairingFailed);
    let _code = host.pair()?;
    host.shared
        .access
        .lock()
        .expect("trust")
        .invite
        .as_mut()
        .expect("invitation")
        .expires = Instant::now();
    assert!(
        host.shared
            .access
            .lock()
            .expect("trust")
            .invitation()
            .is_none()
    );
    Ok(())
}
#[test]
fn insert_remove_edit_and_append_preserve_only_matching_ends() {
    let rows = |s: &str| {
        s.chars()
            .map(|c| Line {
                id: c.into(),
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(common(&rows("abc"), &rows("abdc")), (2, 1));
    assert_eq!(common(&rows("abc"), &rows("ac")), (1, 1));
    assert_eq!(common(&rows("abc"), &rows("abce")), (3, 0));
    assert_eq!(common(&rows("abc"), &rows("axc")), (1, 1));
}

#[test]
fn revoking_one_of_two_identically_named_phones_keeps_the_other_live() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let library = Arc::new(Example(Mutex::new(1)));
    let host = Host::listen(
        dir.path(),
        Arc::<Example>::clone(&library),
        Ipv4Addr::LOCALHOST,
    )?;
    let pair = |key| -> io::Result<_> {
        let phone = tempfile::tempdir()?;
        let client = Client::start(phone.path(), [key; 32])?;
        client.pair(host.pair()?, "Phone".into());
        wait(|| client.state().status == Status::AwaitingApproval);
        let device = host.pending().expect("pending phone");
        host.decide(&device.id, true)?;
        wait(|| client.state().status == Status::Connected);
        client.open("session");
        wait(|| client.state().lines.len() == 1);
        Ok((client, device.id, phone))
    };
    let (first, removed, _first_dir) = pair(1)?;
    let (second, kept, _second_dir) = pair(2)?;
    assert_ne!(removed, kept);
    host.revoke(&removed)?;
    wait(|| first.state().status == Status::Offline);
    *library.0.lock().expect("count") = 2;
    wait(|| second.state().lines.len() == 2);
    assert_eq!(first.state().lines.len(), 1);
    assert_eq!(host.devices().len(), 1);
    assert_eq!(host.devices()[0].id, kept);
    Ok(())
}

#[test]
fn poisoned_grants_disable_pairing_and_disconnect_readers() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let host = Host::listen(
        dir.path(),
        Arc::new(Example(Mutex::new(1))),
        Ipv4Addr::LOCALHOST,
    )?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut peer = TcpStream::connect(listener.local_addr()?)?;
    peer.set_read_timeout(Some(Duration::from_secs(2)))?;
    host.shared.connections()?.push(Connection {
        key: 77,
        device: None,
        socket: listener.accept()?.0,
        deadline: None,
    });
    let shared = Arc::clone(&host.shared);
    assert!(
        thread::spawn(move || {
            let _guard = shared.access.lock().expect("test access");
            panic!("simulated interruption");
        })
        .join()
        .is_err()
    );
    assert!(host.pair().is_err());
    assert!(host.pending().is_none());
    assert!(host.devices().is_empty());
    assert!(!host.shared.running());
    assert_eq!(std::io::Read::read(&mut peer, &mut [0])?, 0);
    Ok(())
}
