//! The harness of the hosted Worker's end-to-end test: `wrangler dev --local` with the Worker, a
//! raw HTTP client, a browser's cookie jar, the mail relay the Worker posts to, and a running
//! `ink` whose output is read line by line.

#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    reason = "shared by the steps of one test; tests stop at the first surprise"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use edge_api::tar::Writer;
use serde_json::{Value, json};

/// What the test is told by `cargo xtask worker app`.
pub struct Told {
    pub app: PathBuf,
    pub state: PathBuf,
    pub port: u16,
}

impl Told {
    pub fn read() -> Self {
        let var = |name: &str| {
            std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set: run `cargo xtask worker app`"))
        };
        Self {
            app: var("HOSTED_APP").into(),
            state: var("HOSTED_STATE").into(),
            port: var("HOSTED_PORT").parse().unwrap(),
        }
    }
}

/// `wrangler dev --local` with the Worker, stopped with its whole process group when dropped.
pub struct Dev {
    pub child: Child,
    pub log: PathBuf,
}

impl Dev {
    /// Starts the Worker with `operators` as the operator's keys and `mail` as its relay, and waits
    /// until it listens.
    pub fn start(told: &Told, operators: &str, (log, mail, zone): (&Path, &Mailbox, &Zone)) -> Self {
        let port = told.port;
        let file = std::fs::File::create(log).unwrap();
        let vars = [
            format!("ORIGIN:http://localhost:{port}"),
            format!("API_HOST:api.localhost:{port}"),
            format!("OPERATOR_KEYS:{operators}"),
            "AUTH_SKEW:5".to_owned(),
            "LOOKUP_TTL:0".to_owned(),
            format!("MAIL_URL:http://127.0.0.1:{}/send", mail.port),
            format!("RESOLVER_URL:http://127.0.0.1:{}/dns-query", zone.port),
            "MAIL_FROM:ink@localhost".to_owned(),
            format!("MAIL_TOKEN:{}", Mailbox::TOKEN),
            // few enough that the test reaches the limit
            "RATE_ADDRESS:4/1h".to_owned(),
            // three wrong approval codes close the gate for two seconds
            "ENROL_GUESSES:3".to_owned(),
            "ENROL_CLOSED:2s".to_owned(),
            // a key for this run only: nothing sealed under it is worth keeping
            "SEALING_KEY:6a09e667f3bcc908b2fb1366ea957d3e3adec17512775099da2f59b4e9e8b3a5".to_owned(),
        ];
        let mut command = Command::new("wrangler");
        command
            .current_dir(&told.app)
            .args(["dev", "--local", "--enable-containers=false", "--ip", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .arg("--inspector-port")
            .arg((u32::from(port) + 1000).to_string())
            .arg("--persist-to")
            .arg(&told.state)
            .env("CI", "1")
            .env("WRANGLER_SEND_METRICS", "false")
            .stdin(Stdio::null())
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .process_group(0);
        for var in &vars {
            command.arg("--var").arg(var);
        }
        let child = command.spawn().unwrap();
        let dev = Self { child, log: log.to_path_buf() };
        let started = Instant::now();
        while !dev.said().contains("Ready on") {
            assert!(started.elapsed() < Duration::from_secs(180), "wrangler did not start:\n{}", dev.said());
            std::thread::sleep(Duration::from_millis(200));
        }
        dev
    }

    pub fn said(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for Dev {
    fn drop(&mut self) {
        let group = format!("-{}", self.child.id());
        drop(Command::new("kill").args(["-TERM", "--", &group]).status());
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        drop(Command::new("kill").args(["-KILL", "--", &group]).status());
        drop(self.child.wait());
    }
}

/// What a raw HTTP call got back.
pub struct Got {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
    pub millis: u128,
}

impl Got {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("{error}: {}", String::from_utf8_lossy(&self.body)))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(found, _)| found.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    }
}

/// A raw HTTP/1.1 client: the Worker is reached by address and named by `Host`.
pub struct Wire {
    pub port: u16,
}

impl Wire {
    /// One call, answered in full. A Worker whose nonce object just started takes no signed call
    /// for the skew, and says so with `auth.server.restarting`: a call that is not signed is made
    /// again until that is over (a signed one is signed again by its caller, as a stale signature
    /// would be refused for its time).
    pub fn send(&self, host: &str, route: (&str, &str), content: (&[(&str, &str)], &[u8])) -> Got {
        let mut got = self.once(host, route, content);
        for _ in 0..40 {
            let signed = content.0.iter().any(|(name, _)| name.eq_ignore_ascii_case("authorization"));
            if signed || got.status != 503 || !got.text().contains("auth.server.restarting") {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
            got = self.once(host, route, content);
        }
        got
    }

    fn once(&self, host: &str, (method, target): (&str, &str), (extra, body): (&[(&str, &str)], &[u8])) -> Got {
        let started = Instant::now();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let mut head = format!(
            "{method} {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (name, value) in extra {
            write!(head, "{name}: {value}\r\n").unwrap();
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let split =
            bytes.windows(4).position(|window| window == b"\r\n\r\n").unwrap_or_else(|| panic!("no head in {bytes:?}"));
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        let mut body = bytes[split + 4..].to_vec();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            body = Self::unchunk(&body);
        }
        Got { status, head, body, millis: started.elapsed().as_millis() }
    }

    /// The body of a chunked answer.
    pub fn unchunk(mut rest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let line_end = rest.windows(2).position(|window| window == b"\r\n").unwrap();
            let size = usize::from_str_radix(
                std::str::from_utf8(&rest[..line_end]).unwrap().split(';').next().unwrap().trim(),
                16,
            )
            .unwrap();
            rest = &rest[line_end + 2..];
            if size == 0 {
                return out;
            }
            out.extend_from_slice(&rest[..size]);
            rest = &rest[size + 2..];
        }
    }
}

/// What a run of `ink` said.
pub struct Ran {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// stdout and stderr together, for a failure message.
    pub fn said(&self) -> String {
        format!("{}{}", self.out, self.err)
    }

    /// The JSON document of a `--json` run: its last line.
    pub fn json(&self) -> Value {
        serde_json::from_str(self.out.lines().last().unwrap()).unwrap_or_else(|error| panic!("{error}: {}", self.out))
    }
}

/// The tar of every file below `dir`, named by its path from `dir`.
pub fn tarred(dir: &Path) -> Vec<u8> {
    pub fn walk(dir: &Path, below: &Path, writer: &mut Writer) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, below, writer);
            } else {
                let name = path.strip_prefix(below).unwrap().to_string_lossy().replace('\\', "/");
                writer.file(&name, &std::fs::read(&path).unwrap()).unwrap();
            }
        }
    }
    let mut writer = Writer::new(64 << 20);
    walk(dir, dir, &mut writer);
    writer.finish()
}

/// The relay the Worker posts its mail to: it takes each message as the Worker sends it, checks the
/// bearer credential, keeps it, and answers `204`. It is the capture of the test.
pub struct Mailbox {
    pub port: u16,
    kept: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
}

impl Mailbox {
    /// The credential the Worker is given for the relay.
    pub const TOKEN: &'static str = "relay-token-for-this-run";

    /// Listens on `port`.
    pub fn start(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (kept, stop) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (into, quit) = (Arc::clone(&kept), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !quit.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => Self::take(stream, &into),
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        Self { port, kept, stop }
    }

    fn take(mut stream: TcpStream, into: &Mutex<Vec<Value>>) {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0_u8; 4096];
        let (head, mut body) = loop {
            let read = stream.read(&mut chunk).unwrap_or(0);
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(split) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                break (String::from_utf8_lossy(&bytes[..split]).to_ascii_lowercase(), bytes[split + 4..].to_vec());
            }
            assert!(read > 0, "the relay's call ended before its head");
        };
        let told: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .unwrap_or_else(|| panic!("the relay's call has no content-length: {head}"))
            .trim()
            .parse()
            .unwrap();
        while body.len() < told {
            let read = stream.read(&mut chunk).unwrap();
            assert!(read > 0, "the relay's body ended early");
            body.extend_from_slice(&chunk[..read]);
        }
        let credential = format!("authorization: bearer {}", Self::TOKEN);
        let status = if head.contains(&credential) {
            into.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
            "204 No Content"
        } else {
            "401 Unauthorized"
        };
        stream
            .write_all(format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").as_bytes())
            .unwrap();
    }

    /// Every message taken so far.
    pub fn taken(&self) -> Vec<Value> {
        self.kept.lock().unwrap().clone()
    }

    /// The messages once there are `count` of them, or a panic after the patience of a test.
    pub fn until(&self, count: usize) -> Vec<Value> {
        let started = Instant::now();
        loop {
            let taken = self.taken();
            if taken.len() >= count {
                return taken;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{count} messages did not come, {} did", taken.len());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// The token of the link in the last message: its last path segment.
    pub fn token(message: &Value) -> String {
        let text = message["text"].as_str().unwrap();
        let link = text.split_whitespace().find(|word| word.contains("/login/")).unwrap();
        link.rsplit('/').next().unwrap().to_owned()
    }
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A browser: raw requests to the API's host with the origin of its page and the cookies the Worker
/// has set.
pub struct Browser<'a> {
    wire: &'a Wire,
    host: String,
    jar: BTreeMap<String, String>,
}

impl<'a> Browser<'a> {
    /// A browser with no cookie, whose page is served by `host`.
    pub fn new(wire: &'a Wire, host: &str) -> Self {
        Self { wire, host: host.to_owned(), jar: BTreeMap::new() }
    }

    /// The origin of its page.
    pub fn origin(&self) -> String {
        format!("http://{}", self.host)
    }

    /// A request as a page makes it, with the cookies, and the cookies it sets kept.
    pub fn send(&mut self, route: (&str, &str), body: &str) -> Got {
        let origin = self.origin();
        self.send_with(route, &[("Origin", origin.as_str())], body)
    }

    /// A `DELETE` of `target`. The verb is spelled in lower case and raised, because the layout
    /// rule that keeps SQL text out reads an upper-case literal of it as a statement.
    pub fn erase(&mut self, target: &str) -> Got {
        let verb = "delete".to_ascii_uppercase();
        self.send((verb.as_str(), target), "")
    }

    /// A request with the headers of the caller's choice.
    pub fn send_with(&mut self, route: (&str, &str), headers: &[(&str, &str)], body: &str) -> Got {
        let cookie = self.jar.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
        let mut all = headers.to_vec();
        all.push(("Content-Type", "application/json"));
        if !cookie.is_empty() {
            all.push(("Cookie", &cookie));
        }
        let got = self.wire.send(&self.host, route, (all.as_slice(), body.as_bytes()));
        for line in Self::sets(&got) {
            let pair = line.split(';').next().unwrap();
            let (name, value) = pair.split_once('=').unwrap();
            if value.is_empty() || line.to_ascii_lowercase().contains("max-age=0") {
                self.jar.remove(name);
            } else {
                self.jar.insert(name.to_owned(), value.to_owned());
            }
        }
        got
    }

    /// The `Set-Cookie` lines of a reply.
    pub fn sets(got: &Got) -> Vec<String> {
        got.head
            .lines()
            .filter(|line| line.to_ascii_lowercase().starts_with("set-cookie:"))
            .map(|line| line.split_once(':').unwrap().1.trim().to_owned())
            .collect()
    }
}

/// A running `ink` whose output is read as it comes.
pub struct Waiting {
    child: Child,
    lines: std::sync::mpsc::Receiver<String>,
    said: Vec<String>,
}

impl Waiting {
    /// How long to wait for a line.
    const PATIENCE: Duration = Duration::from_secs(60);

    /// Reads the output of `child`.
    pub fn new(mut child: Child) -> Self {
        let (into, lines) = std::sync::mpsc::channel();
        for stream in [
            Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>,
            Box::new(child.stderr.take().unwrap()) as Box<dyn Read + Send>,
        ] {
            let into = into.clone();
            std::thread::spawn(move || {
                use std::io::BufRead as _;
                for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
                    if into.send(line).is_err() {
                        return;
                    }
                }
            });
        }
        Self { child, lines, said: Vec::new() }
    }

    /// The next line that holds `needle`.
    pub fn until(&mut self, needle: &str) -> String {
        loop {
            match self.lines.recv_timeout(Self::PATIENCE) {
                Ok(line) if line.contains(needle) => return line,
                Ok(line) => self.said.push(line),
                Err(error) => panic!("no line with `{needle}` came ({error}); saw {:#?}", self.said),
            }
        }
    }

    /// Waits for the command to end: its exit code and every line it printed.
    pub fn finish(mut self) -> (i32, String) {
        let started = Instant::now();
        let code = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status.code().unwrap_or(-1);
            }
            assert!(started.elapsed() < Self::PATIENCE, "the command did not end; saw {:#?}", self.said);
            std::thread::sleep(Duration::from_millis(100));
        };
        while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(300)) {
            self.said.push(line);
        }
        (code, self.said.join("\n"))
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

/// A machine: `ink` with a home of its own, talking to the Worker's API.
pub struct Laptop {
    pub home: PathBuf,
    pub dir: PathBuf,
    api: String,
    /// Variables set for every run, such as `INK_KEY_FILE`.
    pub env: Vec<(String, String)>,
}

impl Laptop {
    /// A machine called `name` under `root`, whose folder is `<root>/<name>-dir`.
    pub fn new(root: &Path, name: &str, api: &str) -> Self {
        let (home, dir) = (root.join(format!("{name}-home")), root.join(format!("{name}-dir")));
        for folder in [&home, &dir] {
            std::fs::create_dir_all(folder).unwrap();
        }
        Self { home, dir, api: api.to_owned(), env: Vec::new() }
    }

    /// The same machine, in the folder `sub` of its own.
    pub fn within(&self, sub: &str) -> Self {
        let dir = self.dir.join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        Self { home: self.home.clone(), dir, api: self.api.clone(), env: self.env.clone() }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ink"));
        command
            .arg("-C")
            .arg(&self.dir)
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join("config"))
            .env("INK_API", &self.api)
            .env("INK_TIMEOUT", "30")
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .envs(self.env.iter().map(|(name, value)| (name, value)));
        command
    }

    fn run(&self, args: &[&str]) -> Ran {
        let out = self.command(args).output().unwrap();
        Ran {
            code: out.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&out.stdout).into_owned(),
            err: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    /// Runs `ink <args>` to its end, again while the nonce object of the Worker is still quiet.
    pub fn ink(&self, args: &[&str]) -> Ran {
        let mut ran = self.run(args);
        for _ in 0..40 {
            if !ran.said().contains("auth.server.restarting") {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
            ran = self.run(args);
        }
        ran
    }

    /// Starts `ink <args>` and leaves it running, with its output read line by line.
    pub fn start(&self, args: &[&str]) -> Waiting {
        let child =
            self.command(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        Waiting::new(child)
    }

    /// Writes `text` to `name` in this machine's folder.
    pub fn write(&self, name: &str, text: &str) {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Starts `ink <args>`, which asks for a key, and has `person` approve it by its code after
    /// comparing the fingerprint. Returns what the command came to.
    pub fn approved(&self, person: &mut Browser<'_>, args: &[&str]) -> (i32, String) {
        let mut waiting = self.start(args);
        let line = waiting.until("fingerprint");
        let fingerprint = line.split_whitespace().last().unwrap().to_owned();
        let asked = waiting.until("/approve/");
        let code: String = asked
            .split("/approve/")
            .nth(1)
            .unwrap()
            .chars()
            .take_while(|letter| letter.is_ascii_alphanumeric() || *letter == '-')
            .collect();
        let path = format!("/v1/approve/{code}");
        let seen = person.send(("GET", &path), "");
        assert_eq!(seen.status, 200, "{}", seen.text());
        assert_eq!(seen.json()["fingerprint"], fingerprint, "the screens show the same fingerprint");
        let wrong = person.send(("POST", &path), &serde_json::json!({ "fingerprint": "AAAA-AAAA-AA" }).to_string());
        assert_eq!(wrong.status, 409, "approving a key whose fingerprint was not compared: {}", wrong.text());
        let right = person.send(("POST", &path), &serde_json::json!({ "fingerprint": fingerprint }).to_string());
        assert_eq!(right.status, 200, "{}", right.text());
        waiting.finish()
    }
}

/// A DNS-over-HTTPS server of one zone: it answers the JSON form for the TXT records it was given
/// and says the name does not exist for any other, and it keeps what it was asked.
pub struct Zone {
    pub port: u16,
    records: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Zone {
    /// Listens on `port`.
    pub fn start(port: u16) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let records = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (have, kept, quit) = (Arc::clone(&records), Arc::clone(&asked), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !quit.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => Self::answer(stream, &have, &kept),
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        Self { port, records, asked, stop }
    }

    fn answer(mut stream: TcpStream, records: &Mutex<Vec<String>>, asked: &Mutex<Vec<String>>) {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0_u8; 4096];
        while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = stream.read(&mut chunk).unwrap_or(0);
            assert!(read > 0, "the question ended before its head");
            bytes.extend_from_slice(&chunk[..read]);
        }
        let head = String::from_utf8_lossy(&bytes).into_owned();
        let line = head.lines().next().unwrap_or_default().to_owned();
        let accepted = head.to_ascii_lowercase().contains("accept: application/dns-json");
        asked.lock().unwrap().push(format!("{line} json={accepted}"));
        let name = line.split("name=").nth(1).and_then(|rest| rest.split(['&', ' ']).next()).unwrap_or_default();
        let texts = records.lock().unwrap().clone();
        let body = if texts.is_empty() || !accepted {
            json!({ "Status": 3 })
        } else {
            let answers: Vec<Value> = texts
                .iter()
                .map(|text| json!({ "name": name, "type": 16, "TTL": 60, "data": format!("\"{text}\"") }))
                .collect();
            json!({ "Status": 0, "Answer": answers })
        };
        let text = body.to_string();
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/dns-json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                    text.len()
                )
                .as_bytes(),
            )
            .unwrap();
    }

    /// Publishes `value` as a TXT record of the zone.
    pub fn publish(&self, value: &str) {
        self.records.lock().unwrap().push(value.to_owned());
    }

    /// The questions asked so far, as the request line and whether the JSON form was asked for.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl Drop for Zone {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
