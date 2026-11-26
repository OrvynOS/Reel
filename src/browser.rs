//! Headless Chromium over the DevTools protocol, with no browser library.
//!
//! On Unix the protocol runs on a pipe (`--remote-debugging-pipe`, fds 3 and 4), so it works when
//! the browser has no network at all (inside a sandbox). Elsewhere (Windows, for development) it
//! uses the browser's local WebSocket.
//!
//! Every request the page makes is intercepted and routed: the page's own files are answered
//! locally, data:/blob: pass, anything else is blocked unless the router allows it.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use serde_json::{json, Value};
use url::Url;

use crate::proc::Wrap;

/// What to do with a request the page made.
pub enum Route {
    /// Answer with a local file.
    File(PathBuf),
    /// Answer with these bytes and this content type.
    Bytes(Vec<u8>, &'static str),
    /// Let it through to the network.
    Continue,
    /// Refuse it.
    Block,
}

/// Decides each request. Called on a worker thread; may block (e.g. a DNS check).
pub type Router = Arc<dyn Fn(&Url) -> Route + Send + Sync>;

pub struct BrowserOptions {
    pub chrome: PathBuf,
    /// A writable directory for the browser profile (created).
    pub profile_dir: PathBuf,
    /// Working directory for the browser process.
    pub cwd: PathBuf,
    pub timeout: Duration,
    pub router: Router,
    pub wrap: Wrap,
}

type Reply = std::result::Result<Value, String>;

struct Shared {
    next: AtomicU64,
    pending: Mutex<HashMap<u64, Sender<Reply>>>,
    out: Mutex<Option<Sender<String>>>,
    session: Mutex<String>,
    errors: Mutex<Vec<String>>,
    blocked: Mutex<Vec<String>>,
    loads: Mutex<Vec<Sender<()>>>,
    router: Router,
    closed: Mutex<Option<String>>,
}

impl Shared {
    fn send(&self, method: &str, params: Value, session: Option<&str>) -> Result<(u64, Receiver<Reply>)> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, tx);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let out = self.out.lock().unwrap();
        match out.as_ref() {
            Some(o) => o.send(msg.to_string()).map_err(|_| anyhow!("the browser connection closed"))?,
            None => bail!("the browser connection closed"),
        }
        Ok((id, rx))
    }

    fn send_and_forget(&self, method: &str, params: Value) {
        let session = self.session.lock().unwrap().clone();
        if let Ok((id, _rx)) = self.send(method, params, Some(&session)) {
            // Nobody waits for the reply.
            self.pending.lock().unwrap().remove(&id);
        }
    }

    fn dispatch(self: &Arc<Self>, raw: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(raw) else { return };
        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            if let Some(tx) = self.pending.lock().unwrap().remove(&id) {
                let reply = match msg.get("error") {
                    Some(e) => Err(e.get("message").and_then(Value::as_str).unwrap_or("error").to_string()),
                    None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = tx.send(reply);
            }
            return;
        }
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let session = self.session.lock().unwrap().clone();
        if msg.get("sessionId").and_then(Value::as_str) != Some(session.as_str()) {
            return;
        }
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "Fetch.requestPaused" => {
                let me = Arc::clone(self);
                thread::spawn(move || me.route(&params));
            }
            "Page.loadEventFired" => {
                for tx in self.loads.lock().unwrap().drain(..) {
                    let _ = tx.send(());
                }
            }
            "Runtime.exceptionThrown" => {
                let d = &params["exceptionDetails"];
                let text = d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or("error");
                self.errors.lock().unwrap().push(text.lines().next().unwrap_or("").chars().take(300).collect());
            }
            "Runtime.consoleAPICalled" if params["type"] == "error" => {
                let args: Vec<String> = params["args"]
                    .as_array()
                    .map(|a| a.iter().map(|x| x.get("value").map(|v| v.as_str().map(str::to_string).unwrap_or(v.to_string())).or(x["description"].as_str().map(str::to_string)).unwrap_or_default()).collect())
                    .unwrap_or_default();
                self.errors.lock().unwrap().push(format!("console.error: {}", args.join(" ").chars().take(300).collect::<String>()));
            }
            _ => {}
        }
    }

    fn route(&self, params: &Value) {
        let request_id = params["requestId"].as_str().unwrap_or("").to_string();
        let raw = params["request"]["url"].as_str().unwrap_or("");
        let Ok(url) = Url::parse(raw) else {
            self.send_and_forget("Fetch.failRequest", json!({ "requestId": request_id, "errorReason": "BlockedByClient" }));
            return;
        };
        if matches!(url.scheme(), "data" | "blob") {
            self.send_and_forget("Fetch.continueRequest", json!({ "requestId": request_id }));
            return;
        }
        let fulfil = |bytes: Vec<u8>, mime: &str| {
            let headers = json!([{ "name": "content-type", "value": mime }, { "name": "access-control-allow-origin", "value": "*" }]);
            self.send_and_forget(
                "Fetch.fulfillRequest",
                json!({ "requestId": request_id, "responseCode": 200, "responseHeaders": headers, "body": base64::engine::general_purpose::STANDARD.encode(bytes) }),
            );
        };
        match (self.router)(&url) {
            Route::File(path) => match std::fs::read(&path) {
                Ok(bytes) => fulfil(bytes, crate::mime_of(&path)),
                Err(_) => {
                    if url.path() != "/favicon.ico" {
                        self.blocked.lock().unwrap().push(format!("{} (not found)", url.path()));
                    }
                    self.send_and_forget("Fetch.fulfillRequest", json!({ "requestId": request_id, "responseCode": 404, "body": "" }));
                }
            },
            Route::Bytes(bytes, mime) => fulfil(bytes, mime),
            Route::Continue => self.send_and_forget("Fetch.continueRequest", json!({ "requestId": request_id })),
            Route::Block => {
                self.blocked.lock().unwrap().push(url.origin().ascii_serialization());
                self.send_and_forget("Fetch.failRequest", json!({ "requestId": request_id, "errorReason": "BlockedByClient" }));
            }
        }
    }

    fn close(&self, why: String) {
        *self.out.lock().unwrap() = None;
        self.closed.lock().unwrap().get_or_insert(why.clone());
        for (_, tx) in self.pending.lock().unwrap().drain() {
            let _ = tx.send(Err(why.clone()));
        }
    }
}

pub struct Browser {
    shared: Arc<Shared>,
    child: Child,
    deadline: Instant,
    stderr: Arc<Mutex<String>>,
}

const ARGS: &[&str] = &[
    "--headless=new",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-sync",
    "--disable-component-update",
    "--disable-default-apps",
    "--mute-audio",
    "--hide-scrollbars",
    "--font-render-hinting=none",
    "--force-color-profile=srgb",
    "--autoplay-policy=no-user-gesture-required",
    // WebGL (three.js) without a GPU.
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
];

impl Browser {
    pub fn launch(opts: BrowserOptions) -> Result<Browser> {
        std::fs::create_dir_all(&opts.profile_dir)?;
        let mut args: Vec<OsString> = ARGS.iter().map(OsString::from).collect();
        args.push(format!("--user-data-dir={}", opts.profile_dir.display()).into());
        // Chromium's own sandbox needs privileges containers don't give; isolate the process instead.
        if cfg!(target_os = "linux") {
            args.push("--no-sandbox".into());
        }
        let (tx, rx) = mpsc::channel::<String>();
        let shared = Arc::new(Shared {
            next: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            out: Mutex::new(Some(tx)),
            session: Mutex::new(String::new()),
            errors: Mutex::new(Vec::new()),
            blocked: Mutex::new(Vec::new()),
            loads: Mutex::new(Vec::new()),
            router: opts.router.clone(),
            closed: Mutex::new(None),
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let child = transport::start(&opts, args, Arc::clone(&shared), rx, Arc::clone(&stderr))?;
        let mut b = Browser { shared, child, deadline: Instant::now() + opts.timeout, stderr };
        let target = b.browser_call("Target.createTarget", json!({ "url": "about:blank" }))?;
        let target_id = target["targetId"].as_str().context("no target id")?.to_string();
        let attached = b.browser_call("Target.attachToTarget", json!({ "targetId": target_id, "flatten": true }))?;
        *b.shared.session.lock().unwrap() = attached["sessionId"].as_str().context("no session id")?.to_string();
        b.call("Page.enable", json!({}))?;
        b.call("Runtime.enable", json!({}))?;
        b.call("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }] }))?;
        Ok(b)
    }

    fn wait(&mut self, rx: Receiver<Reply>, method: &str) -> Result<Value> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left.min(Duration::from_secs(120))) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => {
                let tail = crate::proc::tail(&self.stderr.lock().unwrap(), 4);
                bail!("{method}: {e}{}", if tail.is_empty() { String::new() } else { format!("\n{tail}") })
            }
            Err(_) => bail!("{method}: the browser didn't answer in time"),
        }
    }

    fn browser_call(&mut self, method: &str, params: Value) -> Result<Value> {
        let (_, rx) = self.shared.send(method, params, None)?;
        self.wait(rx, method)
    }

    /// A DevTools command on the page.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let session = self.shared.session.lock().unwrap().clone();
        let (_, rx) = self.shared.send(method, params, Some(&session))?;
        self.wait(rx, method)
    }

    pub fn errors(&self) -> Vec<String> {
        dedupe(self.shared.errors.lock().unwrap().clone())
    }

    pub fn blocked(&self) -> Vec<String> {
        dedupe(self.shared.blocked.lock().unwrap().clone())
    }

    pub fn out_of_time(&self) -> bool {
        Instant::now() >= self.deadline
    }

    pub fn viewport(&mut self, width: u32, height: u32, scale: f64) -> Result<()> {
        // Not "mobile": Chromium would zoom out to fit wide content.
        self.call("Emulation.setDeviceMetricsOverride", json!({ "width": width, "height": height, "deviceScaleFactor": scale, "mobile": false }))?;
        Ok(())
    }

    /// Run `source` before any of the page's own scripts.
    pub fn before_load(&mut self, source: &str) -> Result<()> {
        self.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": source }))?;
        Ok(())
    }

    pub fn goto(&mut self, url: &str, timeout: Duration) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.shared.loads.lock().unwrap().push(tx);
        let nav = self.call("Page.navigate", json!({ "url": url }))?;
        if let Some(e) = nav.get("errorText").and_then(Value::as_str) {
            bail!("couldn't open the page: {e}");
        }
        rx.recv_timeout(timeout).map_err(|_| anyhow!("the page didn't finish loading in {}s", timeout.as_secs()))?;
        self.evaluate("document.fonts ? document.fonts.ready.then(() => true) : true")?;
        Ok(())
    }

    /// Evaluate an expression (promises awaited) and return its JSON value.
    pub fn evaluate(&mut self, expression: &str) -> Result<Value> {
        let r = self.call("Runtime.evaluate", json!({ "expression": expression, "awaitPromise": true, "returnByValue": true }))?;
        if let Some(d) = r.get("exceptionDetails") {
            let text = d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or("error");
            bail!("page script failed: {}", text.lines().next().unwrap_or(""));
        }
        Ok(r["result"].get("value").cloned().unwrap_or(Value::Null))
    }

    /// PNG (or JPEG with a quality) of the viewport, or the whole page.
    pub fn screenshot(&mut self, jpeg_quality: Option<u8>, full_page: bool) -> Result<Vec<u8>> {
        let mut params = json!({ "format": if jpeg_quality.is_some() { "jpeg" } else { "png" } });
        if let Some(q) = jpeg_quality {
            params["quality"] = json!(q);
            params["optimizeForSpeed"] = json!(true);
        }
        if full_page {
            let m = self.call("Page.getLayoutMetrics", json!({}))?;
            let w = m["cssContentSize"]["width"].as_f64().unwrap_or(800.0).ceil();
            let h = m["cssContentSize"]["height"].as_f64().unwrap_or(600.0).ceil().min(16_000.0);
            params["clip"] = json!({ "x": 0, "y": 0, "width": w, "height": h, "scale": 1 });
            params["captureBeyondViewport"] = json!(true);
        }
        let r = self.call("Page.captureScreenshot", params)?;
        Ok(base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().context("no screenshot data")?)?)
    }

    pub fn close(mut self) {
        let _ = self.shared.send("Browser.close", json!({}), None);
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.shared.close("closed".into());
    }
}

fn dedupe(mut v: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.clone()));
    v
}

/// Usual places Chromium is installed (after CHROME_PATH).
pub fn find_chrome() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CHROME_PATH").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let candidates: &[&str] = if cfg!(windows) {
        &[
            "C:/Program Files/Google/Chrome/Application/chrome.exe",
            "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
            "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
            "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Chromium.app/Contents/MacOS/Chromium", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"]
    } else {
        &["/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome", "/usr/bin/google-chrome-stable", "/snap/bin/chromium"]
    };
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn drain_stderr(stderr: std::process::ChildStderr, into: Arc<Mutex<String>>, on_line: impl Fn(&str) + Send + 'static) {
    thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            on_line(&line);
            let mut s = into.lock().unwrap();
            if s.len() < 100_000 {
                s.push_str(&line);
                s.push('\n');
            }
        }
    });
}

#[cfg(unix)]
mod transport {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::FromRawFd;
    use std::os::unix::process::CommandExt;

    fn pipe() -> Result<(i32, i32)> {
        let mut fds = [0i32; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            bail!("pipe: {}", std::io::Error::last_os_error());
        }
        for fd in fds {
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        Ok((fds[0], fds[1]))
    }

    /// High, close-on-exec copy of `fd` (so dup2 onto 3/4 in the child can't clobber it).
    fn high(fd: i32) -> i32 {
        let h = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 10) };
        unsafe { libc::close(fd) };
        h
    }

    pub(super) fn start(opts: &BrowserOptions, mut args: Vec<OsString>, shared: Arc<Shared>, out: Receiver<String>, stderr_buf: Arc<Mutex<String>>) -> Result<Child> {
        args.push("--remote-debugging-pipe".into());
        args.push("about:blank".into());
        let (to_child_r, to_child_w) = pipe()?;
        let (from_child_r, from_child_w) = pipe()?;
        let (child_in, child_out) = (high(to_child_r), high(from_child_w));
        let mut cmd = opts.wrap.command(&opts.chrome, &args, &opts.cwd);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(child_in, 3) < 0 || libc::dup2(child_out, 4) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().with_context(|| format!("couldn't start {}", opts.chrome.display()))?;
        unsafe {
            libc::close(child_in);
            libc::close(child_out);
        }
        drain_stderr(child.stderr.take().unwrap(), stderr_buf, |_| {});
        let mut writer = unsafe { File::from_raw_fd(to_child_w) };
        let mut reader = unsafe { File::from_raw_fd(from_child_r) };
        thread::spawn(move || {
            for msg in out {
                if writer.write_all(msg.as_bytes()).and_then(|_| writer.write_all(&[0])).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = vec![0u8; 1 << 16];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        while let Some(at) = buf.iter().position(|&b| b == 0) {
                            let msg: Vec<u8> = buf.drain(..=at).collect();
                            shared.dispatch(&String::from_utf8_lossy(&msg[..msg.len() - 1]));
                        }
                    }
                }
            }
            shared.close("the browser exited".into());
        });
        Ok(child)
    }
}

#[cfg(not(unix))]
mod transport {
    use super::*;
    use std::io::ErrorKind;
    use tungstenite::protocol::WebSocketConfig;
    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::Message;

    pub(super) fn start(opts: &BrowserOptions, mut args: Vec<OsString>, shared: Arc<Shared>, out: Receiver<String>, stderr_buf: Arc<Mutex<String>>) -> Result<Child> {
        args.push("--remote-debugging-port=0".into());
        args.push("--remote-allow-origins=*".into());
        args.push("about:blank".into());
        let mut cmd = opts.wrap.command(&opts.chrome, &args, &opts.cwd);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = cmd.spawn().with_context(|| format!("couldn't start {}", opts.chrome.display()))?;
        let (url_tx, url_rx) = mpsc::channel::<String>();
        let url_tx = Mutex::new(Some(url_tx));
        drain_stderr(child.stderr.take().unwrap(), Arc::clone(&stderr_buf), move |line| {
            if let Some(at) = line.find("ws://") {
                if let Some(tx) = url_tx.lock().unwrap().take() {
                    let _ = tx.send(line[at..].trim().to_string());
                }
            }
        });
        let ws_url = url_rx.recv_timeout(Duration::from_secs(30)).map_err(|_| anyhow!("the browser didn't start: {}", crate::proc::tail(&stderr_buf.lock().unwrap(), 6)))?;
        let config = WebSocketConfig::default().max_message_size(None).max_frame_size(None);
        let (mut ws, _) = tungstenite::client::connect_with_config(ws_url.as_str(), Some(config), 3).context("couldn't connect to the browser")?;
        if let MaybeTlsStream::Plain(s) = ws.get_mut() {
            s.set_read_timeout(Some(Duration::from_millis(5)))?;
            s.set_nodelay(true)?;
        }
        thread::spawn(move || {
            loop {
                let mut gone = false;
                loop {
                    match out.try_recv() {
                        Ok(msg) => {
                            if ws.send(Message::text(msg)).is_err() {
                                gone = true;
                                break;
                            }
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            gone = true;
                            break;
                        }
                    }
                }
                if gone {
                    break;
                }
                match ws.read() {
                    Ok(Message::Text(t)) => shared.dispatch(t.as_str()),
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
            shared.close("the browser exited".into());
        });
        Ok(child)
    }
}

/// Serve `dir` (its files) and Reel's runtime at /_reel/reel.js; refuse paths that escape `dir`.
pub fn dir_router(dir: &Path, origin: &Url, extra: Option<Arc<dyn Fn(&str) -> Option<Route> + Send + Sync>>, remote: Option<Arc<dyn Fn(&Url) -> bool + Send + Sync>>) -> Router {
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let origin = origin.origin();
    Arc::new(move |url: &Url| {
        if url.origin() == origin {
            let path = percent_decode(url.path().trim_start_matches('/'));
            if path == "_reel/reel.js" {
                return Route::Bytes(crate::RUNTIME_JS.as_bytes().to_vec(), "text/javascript; charset=utf-8");
            }
            if let Some(e) = extra.as_ref().and_then(|f| f(&path)) {
                return e;
            }
            return match crate::inside(&root, if path.is_empty() { "index.html" } else { &path }) {
                Some(p) => Route::File(p),
                None => Route::Block,
            };
        }
        match &remote {
            Some(allow) if allow(url) => Route::Continue,
            _ => Route::Block,
        }
    })
}

pub(crate) fn percent_decode(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}
