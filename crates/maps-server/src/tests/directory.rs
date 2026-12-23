//! Sign-in through LDAP against a small directory over real connections.

use super::*;
use crate::store::Role;
use crate::{LdapConfig, Mode};
use ldap3::asn1::{PL, StructureTag, TagClass, parse_tag, write};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

const BASE: &str = "dc=corp,dc=kz";
const READER: &str = "cn=maps,dc=corp,dc=kz";
const EDITORS: &str = "CN=Map Editors,OU=Groups,DC=corp,DC=kz";

#[derive(Clone, Default)]
struct Object {
    dn: String,
    password: String,
    /// In lower case.
    attrs: HashMap<String, Vec<Vec<u8>>>,
}

fn object(dn: &str, password: &str, attrs: &[(&str, &str)]) -> Object {
    let mut o = Object {
        dn: dn.into(),
        password: password.into(),
        ..Object::default()
    };
    for (k, v) in attrs {
        let list = o.attrs.entry(k.to_lowercase()).or_default();
        list.push(v.as_bytes().to_vec());
    }
    o
}

fn person(login: &str, group: &str) -> Object {
    let dn = format!("CN={login} (HR),OU=People,DC=corp,DC=kz");
    let mut o = object(
        &dn,
        &format!("{login}-password"),
        &[
            ("sAMAccountName", login),
            ("displayName", &format!("Person {login}")),
            ("userAccountControl", "512"),
        ],
    );
    let id = blake3::hash(login.as_bytes()).as_bytes()[..16].to_vec();
    o.attrs.insert("objectguid".into(), vec![id]);
    if !group.is_empty() {
        o.attrs
            .insert("memberof".into(), vec![group.as_bytes().to_vec()]);
    }
    o
}

#[derive(Default)]
struct Shared {
    objects: Mutex<Vec<Object>>,
    /// What was asked for, to see what never reached the directory.
    binds: Mutex<Vec<(String, String)>>,
    plain_binds: Mutex<usize>,
}

struct Server {
    addr: SocketAddr,
    shared: Arc<Shared>,
    task: tokio::task::JoinHandle<()>,
}

fn tag(class: TagClass, id: u64, payload: PL) -> StructureTag {
    StructureTag { class, id, payload }
}

fn octets(b: &[u8]) -> StructureTag {
    tag(TagClass::Universal, 4, PL::P(b.to_vec()))
}

fn bytes(t: &StructureTag) -> &[u8] {
    match &t.payload {
        PL::P(b) => b,
        PL::C(_) => panic!("a primitive value is expected"),
    }
}

fn parts(t: &StructureTag) -> &[StructureTag] {
    match &t.payload {
        PL::C(l) => l,
        PL::P(_) => panic!("a sequence is expected"),
    }
}

fn text(t: &StructureTag) -> String {
    String::from_utf8(bytes(t).to_vec()).unwrap()
}

fn result(op: u64, rc: u8) -> StructureTag {
    let rc = tag(TagClass::Universal, 10, PL::P(vec![rc]));
    tag(
        TagClass::Application,
        op,
        PL::C(vec![rc, octets(b""), octets(b"")]),
    )
}

/// RFC 4511, 4.5.1.7: and, or, equality, presence.
fn matches(filter: &StructureTag, o: &Object) -> bool {
    match filter.id {
        0 => parts(filter).iter().all(|f| matches(f, o)),
        1 => parts(filter).iter().any(|f| matches(f, o)),
        3 => {
            let [name, value] = parts(filter) else {
                panic!("equality has two parts")
            };
            let list = o.attrs.get(&text(name).to_lowercase());
            list.is_some_and(|l| l.iter().any(|v| v.eq_ignore_ascii_case(bytes(value))))
        }
        7 => o.attrs.contains_key(&text(filter).to_lowercase()),
        n => panic!("filter {n} is not expected"),
    }
}

/// Answers until the client leaves; returns the stream when it wants TLS.
async fn talk<S: AsyncRead + AsyncWrite + Unpin>(
    mut io: S,
    shared: &Shared,
    encrypted: bool,
) -> Option<S> {
    let mut buf = Vec::new();
    let mut reader = false;
    loop {
        let (message, rest) = match parse_tag(&buf) {
            Ok((rest, t)) => (t, rest.len()),
            Err(_) => {
                if io.read_buf(&mut buf).await.ok()? == 0 {
                    return None;
                }
                continue;
            }
        };
        buf.drain(..buf.len() - rest);
        let [id, op, ..] = parts(&message) else {
            panic!("a message has an id and an operation")
        };
        let mut out = Vec::new();
        let mut upgrade = false;
        match op.id {
            0 => {
                let [_, dn, password] = parts(op) else {
                    panic!("a simple bind has three parts")
                };
                let (dn, password) = (text(dn), text(password));
                shared
                    .binds
                    .lock()
                    .unwrap()
                    .push((dn.clone(), password.clone()));
                *shared.plain_binds.lock().unwrap() += usize::from(!encrypted);
                let known = shared.objects.lock().unwrap();
                let who = known.iter().find(|o| o.dn.eq_ignore_ascii_case(&dn));
                // Like real servers: no password, no check.
                let ok = password.is_empty() || who.is_some_and(|o| o.password == password);
                reader = ok && dn == READER;
                out.push(result(1, if ok { 0 } else { 49 }));
            }
            2 => return None,
            3 => {
                let p = parts(op);
                let base = text(&p[0]).to_lowercase();
                if reader {
                    for o in shared.objects.lock().unwrap().iter() {
                        if !o.dn.to_lowercase().ends_with(&base) || !matches(&p[6], o) {
                            continue;
                        }
                        let wanted: Vec<String> = parts(&p[7])
                            .iter()
                            .map(|a| text(a).to_lowercase())
                            .collect();
                        let attrs = o.attrs.iter().filter(|(k, _)| wanted.contains(k));
                        let attrs = attrs.map(|(k, v)| {
                            let values = v.iter().map(|v| octets(v)).collect();
                            let set = tag(TagClass::Universal, 17, PL::C(values));
                            tag(
                                TagClass::Universal,
                                16,
                                PL::C(vec![octets(k.as_bytes()), set]),
                            )
                        });
                        let list = tag(TagClass::Universal, 16, PL::C(attrs.collect()));
                        out.push(tag(
                            TagClass::Application,
                            4,
                            PL::C(vec![octets(o.dn.as_bytes()), list]),
                        ));
                    }
                }
                out.push(result(5, if reader { 0 } else { 50 }));
            }
            23 => {
                assert_eq!(text(&parts(op)[0]), "1.3.6.1.4.1.1466.20037");
                out.push(result(24, 0));
                upgrade = true;
            }
            n => panic!("operation {n} is not expected"),
        }
        for op in out {
            let message = tag(TagClass::Universal, 16, PL::C(vec![id.clone(), op]));
            let mut b = bytes::BytesMut::new();
            write::encode_into(&mut b, message).unwrap();
            io.write_all(&b).await.ok()?;
        }
        if upgrade {
            return Some(io);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Wire {
    Plain,
    Tls,
    StartTls,
}

impl Server {
    async fn start(wire: Wire, acceptor: Option<TlsAcceptor>, objects: Vec<Object>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shared = Arc::new(Shared {
            objects: Mutex::new(objects),
            ..Shared::default()
        });
        let s = shared.clone();
        let task = tokio::spawn(async move {
            loop {
                let (io, _) = listener.accept().await.unwrap();
                let (s, acceptor) = (s.clone(), acceptor.clone());
                tokio::spawn(async move {
                    let io = match wire {
                        Wire::Tls => io,
                        _ => match talk(io, &s, false).await {
                            Some(io) => io,
                            None => return,
                        },
                    };
                    let Ok(io) = acceptor.unwrap().accept(io).await else {
                        return;
                    };
                    talk(io, &s, true).await;
                });
            }
        });
        Self { addr, shared, task }
    }

    fn change(&self, dn: &str, f: impl FnOnce(&mut Object)) {
        let mut l = self.shared.objects.lock().unwrap();
        f(l.iter_mut().find(|o| o.dn.contains(dn)).unwrap());
    }

    fn binds_as(&self, what: &str) -> usize {
        let l = self.shared.binds.lock().unwrap();
        l.iter().filter(|(dn, _)| dn.contains(what)).count()
    }
}

fn objects() -> Vec<Object> {
    vec![
        object(READER, "reader-password", &[]),
        // The case and the spaces differ from the configuration.
        person("aida", "cn=map editors, ou=groups, dc=corp, dc=kz"),
        person("berik", ""),
        person("vera", "CN=Printers,DC=corp,DC=kz"),
        person("owner", EDITORS),
    ]
}

fn ldap(server: SocketAddr) -> LdapConfig {
    toml::from_str(&format!(
        r#"
        url = "ldap://127.0.0.1:{}"
        insecure = true
        bind_dn = "{READER}"
        bind_password = "reader-password"
        base = "{BASE}"
        filter = "(&(displayName=*)(sAMAccountName={{login}}))"
        timeout_secs = 2
        recheck_secs = 1
        stale_after_secs = 3
        [[roles]]
        group = "{EDITORS}"
        role = "editor"
        "#,
        server.port()
    ))
    .unwrap()
}

async fn sign_in(s: &TestServer, login: &str, password: &str) -> (Client, Reply) {
    let mut c = s.client();
    let body = json!({ "login": login, "password": password });
    let r = c.post("/api/v1/auth/login", body).await;
    (c, r)
}

/// Repeats until `f` says so; the server looks at the directory every second.
async fn until(what: &str, mut f: impl AsyncFnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f().await {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn people_from_the_directory_sign_in_with_the_role_of_their_group() {
    let d = Server::start(Wire::Plain, None, objects()).await;
    let s = TestServer::with(|_, c| {
        c.ldap = Some(ldap(d.addr));
        c.limits.login_failures = 100;
    })
    .await;
    // Nobody belongs anywhere before there is an organization.
    assert_eq!(sign_in(&s, "aida", "aida-password").await.1.status, 401);
    let mut owner = s.org("owner").await;
    let status = s.client().get("/api/v1/auth/status").await.json();
    assert_eq!(
        (&status["ldap"], &status["mode"]),
        (&json!(true), &json!("on-premise"))
    );

    let (mut c, r) = sign_in(&s, " Aida ", "aida-password").await;
    assert_eq!(r.status, 200, "{r:?}");
    let user = r.json()["user"].clone();
    assert_eq!(
        (
            &user["login"],
            &user["name"],
            &user["role"],
            &user["origin"]
        ),
        (
            &json!("aida"),
            &json!("Person aida"),
            &json!("editor"),
            &json!("ldap")
        )
    );
    let r = c.post("/api/v1/layers", point_layer("Mine")).await;
    assert_eq!(r.status, 201, "{r:?}");
    let (_, again) = sign_in(&s, "aida", "aida-password").await;
    assert_eq!(again.json()["user"]["id"], user["id"], "one account");

    // Wrong, unknown, in no group, in another group, nothing to search for.
    for (login, password) in [
        ("aida", "berik-password"),
        ("nobody", "x"),
        ("berik", "berik-password"),
        ("vera", "vera-password"),
        ("*", "aida-password"),
        ("aida)(cn=*", "aida-password"),
    ] {
        let (_, r) = sign_in(&s, login, password).await;
        assert_eq!(
            (r.status, r.code().as_str()),
            (401, "invalid_credentials"),
            "{login}"
        );
    }
    // The directory would accept an empty password from anybody.
    let before = d.binds_as("aida");
    assert_eq!(sign_in(&s, "aida", "").await.1.status, 401);
    assert_eq!(d.binds_as("aida"), before, "never sent");

    // `owner` exists here and there. They are different people.
    let asked = d.binds_as("owner");
    assert_eq!(sign_in(&s, "owner", "owner-password").await.1.status, 401);
    assert_eq!(d.binds_as("owner"), asked, "local passwords stay local");
    assert_eq!(sign_in(&s, "owner", PASSWORD).await.1.status, 200);
    // Neither can an account made later be taken over.
    let body = json!({"login": "timur", "name": "T", "role": "viewer", "password": PASSWORD});
    assert_eq!(owner.post("/api/v1/users", body).await.status, 201);
    d.shared
        .objects
        .lock()
        .unwrap()
        .push(person("timur", EDITORS));
    assert_eq!(sign_in(&s, "timur", "timur-password").await.1.status, 401);

    // What the directory keeps is not changed here.
    let path = format!("/api/v1/users/{}", user["id"].as_str().unwrap());
    for body in [
        json!({"role": "admin"}),
        json!({"name": "X"}),
        json!({"password": PASSWORD}),
    ] {
        let r = owner.json("PATCH", &path, body).await;
        assert_eq!((r.status, r.code().as_str()), (409, "managed_by_directory"));
    }
    let body = json!({"current": "aida-password", "new": PASSWORD});
    let r = c.post("/api/v1/auth/password", body).await;
    assert_eq!((r.status, r.code().as_str()), (409, "managed_by_directory"));
    // Closing the account here works at once and holds.
    let r = owner.json("PATCH", &path, json!({"disabled": true})).await;
    assert_eq!(r.status, 200, "{r:?}");
    assert_eq!(c.get("/api/v1/auth/me").await.status, 401);
    assert_eq!(sign_in(&s, "aida", "aida-password").await.1.status, 401);

    let log = owner.get("/api/v1/audit").await;
    let log = String::from_utf8(log.body.to_vec()).unwrap();
    assert!(log.contains("\"origin\":\"ldap\""), "{log}");
    assert!(
        !log.contains("password\"") && !log.contains("-password"),
        "{log}"
    );
    // The owner is not the only one, so the directory was never needed.
    d.task.abort();
    assert_eq!(sign_in(&s, "owner", PASSWORD).await.1.status, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_in_the_directory_reach_open_sessions() {
    let mut all = objects();
    all.push(object(
        "cn=auditors,dc=corp,dc=kz",
        "",
        &[("member", "CN=berik (HR),OU=People,DC=corp,DC=kz")],
    ));
    let d = Server::start(Wire::Plain, None, all).await;
    let s = TestServer::with(|_, c| {
        let mut l = ldap(d.addr);
        l.group_filter = Some("(member={dn})".into());
        l.roles.push(crate::ldap::GroupRole {
            group: "cn=Auditors,dc=corp,dc=kz".into(),
            role: Role::Viewer,
        });
        c.ldap = Some(l);
    })
    .await;
    let mut owner = s.org("owner").await;
    // The name has brackets, so this also needs correct escaping.
    let (mut berik, r) = sign_in(&s, "berik", "berik-password").await;
    assert_eq!(r.json()["user"]["role"], "viewer", "{r:?}");
    let (mut aida, r) = sign_in(&s, "aida", "aida-password").await;
    assert_eq!(r.status, 200);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        aida.get("/api/v1/auth/me").await.status,
        200,
        "nothing changed"
    );

    d.change("aida", |o| {
        o.attrs
            .insert("useraccountcontrol".into(), vec![b"514".to_vec()]);
    });
    until("a closed account loses its session", async || {
        aida.get("/api/v1/auth/me").await.status == 401
    })
    .await;
    assert_eq!(sign_in(&s, "aida", "aida-password").await.1.status, 401);
    assert_eq!(berik.get("/api/v1/auth/me").await.status, 200);

    d.change("berik", |o| {
        o.attrs
            .insert("memberof".into(), vec![EDITORS.as_bytes().to_vec()]);
    });
    until("a new role needs a new session", async || {
        berik.get("/api/v1/auth/me").await.status == 401
    })
    .await;
    let (mut berik, r) = sign_in(&s, "berik", "berik-password").await;
    assert_eq!(r.json()["user"]["role"], "editor");

    // A login given to a new person does not give them the account.
    d.change("berik", |o| {
        o.attrs
            .insert("objectguid".into(), vec![b"somebody else".to_vec()]);
    });
    until("another person under the login", async || {
        berik.get("/api/v1/auth/me").await.status == 401
    })
    .await;
    assert_eq!(sign_in(&s, "berik", "berik-password").await.1.status, 401);

    // Without the directory sessions live as long as configured.
    d.change("aida", |o| {
        o.attrs
            .insert("useraccountcontrol".into(), vec![b"512".to_vec()]);
    });
    let (mut aida, r) = sign_in(&s, "aida", "aida-password").await;
    assert_eq!(r.status, 200, "{r:?}");
    d.task.abort();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        aida.get("/api/v1/auth/me").await.status,
        200,
        "a pause is no harm"
    );
    let r = aida
        .post(
            "/api/v1/auth/totp/begin",
            json!({"password": "aida-password"}),
        )
        .await;
    assert_eq!(
        (r.status, r.code().as_str()),
        (503, "directory_unavailable")
    );
    until("nobody confirms the session any more", async || {
        aida.get("/api/v1/auth/me").await.status == 401
    })
    .await;
    assert_eq!(owner.get("/api/v1/auth/me").await.status, 200);
}

/// One broken entry must not keep the sessions of everybody else open.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_without_a_number_does_not_stop_the_check() {
    let mut all = objects();
    all.push(person("zere", EDITORS));
    let d = Server::start(Wire::Plain, None, all).await;
    let s = TestServer::with(|_, c| {
        let mut l = ldap(d.addr);
        l.stale_after_secs = 3600;
        c.ldap = Some(l);
    })
    .await;
    s.org("owner").await;
    let (mut aida, r) = sign_in(&s, "aida", "aida-password").await;
    assert_eq!(r.status, 200, "{r:?}");
    let (mut zere, r) = sign_in(&s, "zere", "zere-password").await;
    assert_eq!(r.status, 200, "{r:?}");
    d.change("aida", |o| {
        o.attrs.remove("objectguid");
    });
    d.change("zere", |o| {
        o.attrs
            .insert("useraccountcontrol".into(), vec![b"514".to_vec()]);
    });
    until("the closed account loses its session", async || {
        zere.get("/api/v1/auth/me").await.status == 401
    })
    .await;
    until("nobody says whose session it is", async || {
        aida.get("/api/v1/auth/me").await.status == 401
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn encrypted_connections_check_the_certificate() {
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let ca_cert = ca.self_signed(&ca_key).unwrap();
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let acceptor = |name: &str| {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec![name.to_owned()])
            .unwrap()
            .signed_by(&key, &issuer)
            .unwrap();
        #[allow(deprecated, reason = "the same provider as in the server")]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    };
    let dir = tempfile::tempdir().unwrap();
    let own = dir.path().join("ca.pem");
    std::fs::write(&own, ca_cert.pem()).unwrap();
    let other = dir.path().join("other.pem");
    let stranger = rcgen::generate_simple_self_signed(vec!["x".into()]).unwrap();
    std::fs::write(&other, stranger.cert.pem()).unwrap();

    for wire in [Wire::Tls, Wire::StartTls] {
        for (ca, name, ok) in [
            (Some(&own), "localhost", true),
            (Some(&own), "elsewhere.kz", false),
            (Some(&other), "localhost", false),
            (None, "localhost", false),
        ] {
            let d = Server::start(wire, Some(acceptor(name)), objects()).await;
            let s = TestServer::with(|_, c| {
                let mut l = ldap(d.addr);
                l.insecure = false;
                l.starttls = wire == Wire::StartTls;
                let scheme = if l.starttls { "ldap" } else { "ldaps" };
                l.url = format!("{scheme}://localhost:{}", d.addr.port());
                l.ca = ca.cloned();
                c.ldap = Some(l);
            })
            .await;
            s.org("owner").await;
            let (_, r) = sign_in(&s, "aida", "aida-password").await;
            assert_eq!(r.status == 200, ok, "{name}: {r:?}");
            assert_eq!(d.binds_as("aida") > 0, ok, "no password to a stranger");
            assert_eq!(*d.shared.plain_binds.lock().unwrap(), 0);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_directory_does_not_hold_the_server() {
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let noise = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addrs = [silent.local_addr().unwrap(), noise.local_addr().unwrap()];
    tokio::spawn(async move {
        let mut held: Vec<TcpStream> = Vec::new();
        loop {
            held.push(silent.accept().await.unwrap().0);
        }
    });
    tokio::spawn(async move {
        loop {
            let (mut io, _) = noise.accept().await.unwrap();
            let _ = io
                .write_all(&[0x30, 0x05, 0x02, 0x01, 0x01, 0x61, 0x00])
                .await;
            let _ = io.read(&mut [0; 64]).await;
            let _ = io
                .write_all(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff, 0x01])
                .await;
        }
    });
    for addr in addrs {
        let s = TestServer::with(|_, c| c.ldap = Some(ldap(addr))).await;
        s.org("owner").await;
        let start = Instant::now();
        let (_, r) = sign_in(&s, "aida", "aida-password").await;
        assert_eq!((r.status, r.code().as_str()), (401, "invalid_credentials"));
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(sign_in(&s, "owner", PASSWORD).await.1.status, 200);
        let m = s.client().get("/metrics").await;
        let m = String::from_utf8(m.body.to_vec()).unwrap();
        assert!(m.contains("jmaps_directory_errors_total 1"), "{m}");
    }
}

#[tokio::test]
async fn unsafe_configurations_do_not_start() {
    let good = ldap(([127, 0, 0, 1], 389).into());
    let dir = tempfile::tempdir().unwrap();
    let try_with = async |l: LdapConfig, mode: Mode| {
        let mut c = config(dir.path());
        c.ldap = Some(l);
        c.mode = mode;
        match start(c).await {
            Ok(h) => {
                h.shutdown().await;
                String::new()
            }
            Err(e) => format!("{e:#}"),
        }
    };
    assert_eq!(try_with(good.clone(), Mode::AirGapped).await, "");
    let mut clear = good.clone();
    clear.insecure = false;
    assert!(
        try_with(clear, Mode::OnPremise)
            .await
            .contains("in the clear")
    );
    let mut public = good.clone();
    public.url = "ldap://203.0.113.5".into();
    let e = try_with(public.clone(), Mode::AirGapped).await;
    assert!(e.contains("private address"), "{e}");
    assert_eq!(try_with(public, Mode::OnPremise).await, "");
    let mut owners = good.clone();
    owners.roles[0].role = Role::Owner;
    assert!(try_with(owners, Mode::OnPremise).await.contains("owners"));
    let mut filter = good;
    filter.filter = "(uid={login}".into();
    assert!(try_with(filter, Mode::OnPremise).await.contains("filter"));
}
