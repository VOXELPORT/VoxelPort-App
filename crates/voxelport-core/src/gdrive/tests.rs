//! Tests against a small fake of Google's sign-in and Drive endpoints.

use super::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener as StdListener;
use std::sync::atomic::AtomicBool;

struct Secrets(bool);
impl SecretBox for Secrets {
    fn available(&self) -> bool {
        self.0
    }
    fn encrypt(&self, plain: &str) -> Option<Vec<u8>> {
        self.0.then(|| plain.bytes().rev().map(|b| b ^ 0x5a).collect())
    }
    fn decrypt(&self, cipher: &[u8]) -> Option<String> {
        String::from_utf8(cipher.iter().rev().map(|b| b ^ 0x5a).collect()).ok()
    }
}

#[derive(Clone, Default)]
struct FakeFile {
    id: String,
    name: String,
    parents: Vec<String>,
    mime: String,
    props: serde_json::Map<String, Value>,
    data: Vec<u8>,
}

#[derive(Default)]
struct Fake {
    port: u16,
    next: u32,
    files: Vec<FakeFile>,
    sessions: HashMap<String, (Value, u64, Vec<u8>)>,
    challenge: Option<String>,
    refreshes: u32,
    invalid_grant: bool,
    revoked: Option<String>,
    fail_puts: u32,
    reject_token_once: bool,
    corrupt_downloads: bool,
    grant_scope: String,
}

type Shared = Arc<Mutex<Fake>>;

fn start_fake() -> (Shared, String) {
    let l = StdListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let fake: Shared = Arc::new(Mutex::new(Fake { port, grant_scope: SCOPE.into(), ..Fake::default() }));
    let f2 = fake.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let f = f2.clone();
            std::thread::spawn(move || serve(s, f));
        }
    });
    (fake, format!("http://127.0.0.1:{port}"))
}

fn serve(mut s: std::net::TcpStream, fake: Shared) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    if r.read_line(&mut line).is_err() {
        return;
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        r.read_line(&mut h).unwrap();
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers.get("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).unwrap();
    let (status, extra, out) = route(&fake, &method, &target, &headers, &body);
    let mut resp = format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n", out.len());
    for (k, v) in extra {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str("\r\n");
    let _ = s.write_all(resp.as_bytes());
    let _ = s.write_all(&out);
}

fn file_json(f: &FakeFile) -> Value {
    json!({ "id": f.id, "name": f.name, "size": f.data.len().to_string(), "appProperties": f.props })
}

fn route(fake: &Shared, method: &str, target: &str, headers: &HashMap<String, String>, body: &[u8]) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let mut f = fake.lock().unwrap();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let q: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let ok = |v: Value| (200u16, vec![], v.to_string().into_bytes());
    let authed = headers.get("authorization").is_some_and(|a| a.starts_with("Bearer at-"));

    if path == "/token" {
        let form: HashMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
        assert_eq!(form["client_id"], "cid");
        assert_eq!(form["client_secret"], "csecret");
        if form["grant_type"] == "authorization_code" {
            assert_eq!(form["code"], "4/good code");
            let expect = f.challenge.clone().unwrap();
            assert_eq!(B64.encode(Sha256::digest(form["code_verifier"].as_bytes())), expect, "PKCE verifier must match the challenge");
            assert!(form["redirect_uri"].starts_with("http://127.0.0.1:"));
            return ok(json!({ "access_token": "at-0", "expires_in": 3600, "refresh_token": "rt-secret", "scope": f.grant_scope }));
        }
        assert_eq!(form["grant_type"], "refresh_token");
        assert_eq!(form["refresh_token"], "rt-secret");
        if f.invalid_grant {
            return (400, vec![], json!({ "error": "invalid_grant" }).to_string().into_bytes());
        }
        f.refreshes += 1;
        return ok(json!({ "access_token": format!("at-{}", f.refreshes), "expires_in": 3600 }));
    }
    if path == "/revoke" {
        let form: HashMap<String, String> = url::form_urlencoded::parse(body).into_owned().collect();
        f.revoked = form.get("token").cloned();
        return ok(json!({}));
    }
    if let Some(sid) = path.strip_prefix("/upload/session/") {
        let range = headers.get("content-range").cloned().unwrap_or_default();
        if method == "DELETE" {
            f.sessions.remove(sid);
            return (499, vec![], vec![]);
        }
        let Some((meta, total, mut data)) = f.sessions.get(sid).cloned() else { return (404, vec![], vec![]) };
        if !range.starts_with("bytes */") {
            if f.fail_puts > 0 {
                f.fail_puts -= 1;
                return (503, vec![], vec![]);
            }
            let spec = range.trim_start_matches("bytes ").split('/').next().unwrap();
            let (a, _) = spec.split_once('-').unwrap();
            if a.parse::<usize>().unwrap() == data.len() {
                data.extend_from_slice(body);
            }
        }
        if data.len() as u64 == total {
            f.sessions.remove(sid);
            f.next += 1;
            let file = FakeFile {
                id: format!("file-{:06}", f.next),
                name: meta["name"].as_str().unwrap().into(),
                parents: meta["parents"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().to_string()).collect(),
                mime: "application/zip".into(),
                props: meta["appProperties"].as_object().cloned().unwrap_or_default(),
                data,
            };
            let j = file_json(&file);
            f.files.push(file);
            return (200, vec![], j.to_string().into_bytes());
        }
        let hdr = if data.is_empty() { vec![] } else { vec![("range".to_string(), format!("bytes=0-{}", data.len() - 1))] };
        f.sessions.insert(sid.to_string(), (meta, total, data));
        return (308, hdr, vec![]);
    }

    if !authed {
        return (401, vec![], json!({ "error": { "message": "no auth" } }).to_string().into_bytes());
    }
    if f.reject_token_once && headers["authorization"] == "Bearer at-0" {
        f.reject_token_once = false;
        return (401, vec![], json!({ "error": { "message": "expired" } }).to_string().into_bytes());
    }
    if path == "/upload/drive/v3/files" && method == "POST" {
        assert_eq!(q["uploadType"], "resumable");
        let meta: Value = serde_json::from_slice(body).unwrap();
        let total: u64 = headers["x-upload-content-length"].parse().unwrap();
        f.next += 1;
        let sid = format!("s{}", f.next);
        f.sessions.insert(sid.clone(), (meta, total, vec![]));
        let loc = format!("http://127.0.0.1:{}/upload/session/{sid}", f.port);
        return (200, vec![("location".into(), loc)], vec![]);
    }
    if path == "/drive/v3/about" {
        return ok(json!({ "user": { "emailAddress": "player@example.com" } }));
    }
    if path == "/drive/v3/files" && method == "GET" {
        let query = &q["q"];
        let re = regex::Regex::new(r"key='([^']+)' and value='([^']+)'").unwrap();
        let conds: Vec<(String, String)> = re.captures_iter(query).map(|c| (c[1].to_string(), c[2].to_string())).collect();
        let parent = regex::Regex::new(r"'([^']+)' in parents").unwrap().captures(query).map(|c| c[1].to_string());
        let folders_only = query.contains("mimeType='application/vnd.google-apps.folder'");
        let files: Vec<Value> = f
            .files
            .iter()
            .filter(|x| conds.iter().all(|(k, v)| x.props.get(k).and_then(Value::as_str) == Some(v)))
            .filter(|x| parent.as_ref().is_none_or(|p| x.parents.contains(p)))
            .filter(|x| !folders_only || x.mime == FOLDER_MIME)
            .map(file_json)
            .collect();
        return ok(json!({ "files": files }));
    }
    if path == "/drive/v3/files" && method == "POST" {
        let meta: Value = serde_json::from_slice(body).unwrap();
        f.next += 1;
        let file = FakeFile {
            id: format!("fold-{:06}", f.next),
            name: meta["name"].as_str().unwrap().into(),
            parents: meta["parents"].as_array().map(|a| a.iter().map(|p| p.as_str().unwrap().to_string()).collect()).unwrap_or_default(),
            mime: meta["mimeType"].as_str().unwrap().into(),
            props: meta["appProperties"].as_object().cloned().unwrap_or_default(),
            data: vec![],
        };
        let id = file.id.clone();
        f.files.push(file);
        return ok(json!({ "id": id }));
    }
    if let Some(id) = path.strip_prefix("/drive/v3/files/") {
        let Some(i) = f.files.iter().position(|x| x.id == id) else { return (404, vec![], json!({ "error": { "message": "nf" } }).to_string().into_bytes()) };
        return match method {
            "DELETE" => {
                f.files.remove(i);
                (204, vec![], vec![])
            }
            "PATCH" => {
                let meta: Value = serde_json::from_slice(body).unwrap();
                f.files[i].name = meta["name"].as_str().unwrap().into();
                ok(json!({ "id": id }))
            }
            _ if q.get("alt").map(String::as_str) == Some("media") => {
                let mut d = f.files[i].data.clone();
                if f.corrupt_downloads {
                    d[0] ^= 1;
                }
                (200, vec![], d)
            }
            _ => ok(file_json(&f.files[i])),
        };
    }
    (404, vec![], vec![])
}

const PROFILE: &str = "0123abcd-0123-4567-89ab-0123456789ab";

fn drive_with(base: &str, dir: &Path, secure: bool, fake: Shared) -> Drive {
    let open: OpenExternal = Arc::new(move |u: &str| {
        let url = url::Url::parse(u).unwrap();
        let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(q["scope"], SCOPE);
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["access_type"], "offline");
        fake.lock().unwrap().challenge = Some(q["code_challenge"].clone());
        let back = format!("{}?state={}&code={}", q["redirect_uri"], url::form_urlencoded::byte_serialize(q["state"].as_bytes()).collect::<String>(), url::form_urlencoded::byte_serialize(b"4/good code").collect::<String>());
        std::thread::spawn(move || {
            // A stray request with the wrong state is ignored first.
            let wrong = back.replace("state=", "state=x");
            let _ = ureq::get(&wrong).call();
            let _ = ureq::get(&back).call();
        });
        true
    });
    Drive::new(DriveOptions {
        endpoints: Endpoints::local(base),
        client: Some(ClientId { id: "cid".into(), secret: "csecret".into() }),
        user_data_dir: dir.to_path_buf(),
        secrets: Arc::new(Secrets(secure)),
        open_external: open,
        now: crate::account::system_clock(),
        sign_in_timeout: Duration::from_secs(20),
        user_agent: "VoxelPort-Test".into(),
    })
}

fn backup_file(dir: &Path, name: &str, size: usize) -> PathBuf {
    let p = dir.join(name);
    let data: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
    fs::write(&p, data).unwrap();
    p
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_uploads_in_pieces_lists_downloads_and_prunes() {
    let (fake, base) = start_fake();
    let tmp = tempfile::tempdir().unwrap();
    let d = drive_with(&base, tmp.path(), true, fake.clone());
    assert!(d.available() && !d.connected());
    assert_eq!(d.connect().await.unwrap().as_deref(), Some("player@example.com"));
    assert!(d.connected());

    // The refresh token is only on disk encrypted.
    let saved = fs::read_to_string(tmp.path().join(FILE_NAME)).unwrap();
    assert!(!saved.contains("rt-secret"));
    let again = drive_with(&base, tmp.path(), true, fake.clone());
    assert!(again.connected());
    assert_eq!(again.status()["email"], "player@example.com");

    let d2 = d.clone();
    let work = tempfile::tempdir().unwrap();
    let wp = work.path().to_path_buf();
    let fake2 = fake.clone();
    tokio::task::spawn_blocking(move || {
        let folder = d2.server_folder(PROFILE, "My World", "java", true).unwrap().unwrap();
        // The same folder is found the next time, and renamed with the server.
        assert_eq!(d2.server_folder(PROFILE, "Renamed", "java", true).unwrap().unwrap(), folder);
        assert_eq!(d2.servers().unwrap()[0].name, "Renamed");

        // 20 MiB: three pieces, and one piece fails once and is resumed.
        fake2.lock().unwrap().fail_puts = 1;
        let names = ["2026-12-14_10-00-00_auto.zip", "2026-12-15_10-00-00_manual.zip", "2026-12-16_10-00-00_stop.zip"];
        let seen = Mutex::new(Vec::new());
        let never = AtomicBool::new(false);
        let big = backup_file(&wp, names[0], 20 * 1024 * 1024 + 7);
        let up = d2.upload(&folder, &big, PROFILE, &|done, total| seen.lock().unwrap().push((done, total)), &never).unwrap();
        assert_eq!(up.size, 20 * 1024 * 1024 + 7);
        assert_eq!(seen.lock().unwrap().last().copied(), Some((up.size, up.size)));
        for n in &names[1..] {
            d2.upload(&folder, &backup_file(&wp, n, 1000), PROFILE, &|_, _| {}, &never).unwrap();
        }
        let list = d2.backups(&folder).unwrap();
        assert_eq!(list.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), vec![names[2], names[1], names[0]]);

        // Download into another folder: same bytes.
        let into = wp.join("restore");
        let got = d2.download(&list[2], &into, &|_, _| {}, &never).unwrap();
        assert_eq!(fs::read(&got).unwrap(), fs::read(&big).unwrap());
        // Never over a file that is already there.
        assert!(d2.download(&list[2], &into, &|_, _| {}, &never).is_err());

        // A download that does not match what was uploaded is thrown away.
        fake2.lock().unwrap().corrupt_downloads = true;
        let other = wp.join("other");
        let e = d2.download(&list[1], &other, &|_, _| {}, &never).unwrap_err();
        assert_eq!(e.code, "bad-data");
        assert!(!other.join(names[1]).exists());
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0, "no partial file is left behind");
        fake2.lock().unwrap().corrupt_downloads = false;

        assert_eq!(d2.prune(&folder, 2).unwrap(), vec![names[0].to_string()]);
        assert_eq!(d2.backups(&folder).unwrap().len(), 2);
    })
    .await
    .unwrap();

    d.disconnect();
    assert!(!d.connected());
    assert!(!tmp.path().join(FILE_NAME).exists());
    assert_eq!(fake.lock().unwrap().revoked.as_deref(), Some("rt-secret"));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_os_encryption_the_token_is_never_written() {
    let (fake, base) = start_fake();
    let tmp = tempfile::tempdir().unwrap();
    let d = drive_with(&base, tmp.path(), false, fake);
    d.connect().await.unwrap();
    assert!(d.connected());
    assert_eq!(d.status()["remembered"], false);
    assert!(!tmp.path().join(FILE_NAME).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_permission_is_refused_and_nothing_is_kept() {
    let (fake, base) = start_fake();
    fake.lock().unwrap().grant_scope = "openid".into();
    let tmp = tempfile::tempdir().unwrap();
    let d = drive_with(&base, tmp.path(), true, fake);
    assert_eq!(d.connect().await.unwrap_err().code, "permission");
    assert!(!d.connected());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_token_is_refreshed_and_a_revoked_grant_disconnects() {
    let (fake, base) = start_fake();
    let tmp = tempfile::tempdir().unwrap();
    let d = drive_with(&base, tmp.path(), true, fake.clone());
    d.connect().await.unwrap();
    fake.lock().unwrap().reject_token_once = true;
    let d2 = d.clone();
    let f2 = fake.clone();
    tokio::task::spawn_blocking(move || {
        assert!(d2.servers().unwrap().is_empty());
        assert_eq!(f2.lock().unwrap().refreshes, 1);
        d2.inner.expire_access();
        f2.lock().unwrap().invalid_grant = true;
        assert_eq!(d2.servers().unwrap_err().code, "auth");
        assert!(!d2.connected());
    })
    .await
    .unwrap();
    assert!(!tmp.path().join(FILE_NAME).exists());
}

#[test]
fn addresses_outside_google_are_refused() {
    let e = Endpoints::google();
    assert!(e.check("https://www.googleapis.com/upload/drive/v3/files?upload_id=x").is_ok());
    assert!(e.check("http://www.googleapis.com/x").is_err());
    assert!(e.check("https://www.googleapis.com.evil.example/x").is_err());
    assert!(e.check("https://127.0.0.1/x").is_err());
    assert!(!is_drive_id("abc'or'1"));
    assert!(!is_drive_id("../../etc"));
    assert!(is_drive_id("1AbC-dEf_0123456789"));
}
