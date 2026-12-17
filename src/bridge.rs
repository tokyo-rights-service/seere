//! Shared, local-only nisaba/seere v1 transport. A private rendezvous file
//! contains an ephemeral key and port only. No request is written to disk.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    env,
    fs::{self, File},
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const PROTOCOL: &str = "NISABA-SEERE-LOCAL/1/2b548728";
const COPY_LIMIT: usize = 8 * 1024 * 1024;
const CONTROL_LIMIT: usize = 128 * 1024;
const SHORT: Duration = Duration::from_secs(3);
const RESPONSE: Duration = Duration::from_secs(120);
type Token = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum App {
    Nisaba,
    Seere,
}

impl App {
    fn peer(self) -> Self {
        match self {
            Self::Nisaba => Self::Seere,
            Self::Seere => Self::Nisaba,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Nisaba => "nisaba",
            Self::Seere => "seere",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub path: PathBuf,
    pub sha256: String,
    pub encoding: String,
    pub bom: bool,
    pub delimiter: char,
    pub header: Option<usize>,
    pub line: Option<u64>,
    pub column: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Open(Source),
    Saved {
        path: PathBuf,
        sha256: String,
    },
    Copy {
        #[serde(skip)]
        text: String,
        delimiter: char,
        header: bool,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Reply {
    Opened { existing: bool, positioned: bool },
    Attention(String),
    Failed(String),
    Legacy,
    Ignored,
}

impl Request {
    fn validate(&self, from: App) -> Result<()> {
        let source = |path: &Path, hash: &str| -> Result<()> {
            ensure!(
                path.is_absolute() && path.to_str().is_some_and(|s| !s.contains('\0')),
                "連携には絶対パスが必要です"
            );
            ensure!(
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "原本の識別情報が不正です"
            );
            Ok(())
        };
        match self {
            Self::Open(s) => {
                source(&s.path, &s.sha256)?;
                ensure!(
                    matches!(
                        s.encoding.as_str(),
                        "UTF-8" | "UTF-16LE" | "UTF-16BE" | "CP932" | "EUC-JP"
                    ) && !(s.bom && matches!(s.encoding.as_str(), "CP932" | "EUC-JP"))
                        && matches!(s.delimiter, ',' | '\t'),
                    "連携できない読込設定です"
                );
                ensure!(
                    s.header != Some(0) && s.line != Some(0) && s.column != Some(0),
                    "連携位置は1から指定してください"
                );
            }
            Self::Saved { path, sha256 } => {
                ensure!(from == App::Nisaba, "保存通知の送信元が不正です");
                source(path, sha256)?;
            }
            Self::Copy {
                text, delimiter, ..
            } => {
                ensure!(
                    matches!(delimiter, ',' | '\t'),
                    "連携できない区切り文字です"
                );
                ensure!(text.len() <= COPY_LIMIT, "一時コピーは 8 MiB までです");
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Capabilities {
    protocol: String,
    app: App,
    open: bool,
    saved: bool,
    copy_limit: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    id: Token,
    from: App,
    request: Request,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    id: Token,
    result: Reply,
}

// Bind each v1 control schema to its authenticated frame label. Copy data
// travels separately and is never deserialized as a control message.
trait Control: Serialize + DeserializeOwned {
    const LABEL: &'static [u8];
}
impl Control for Capabilities {
    const LABEL: &'static [u8] = b"capabilities";
}
impl Control for Envelope {
    const LABEL: &'static [u8] = b"request";
}
impl Control for Response {
    const LABEL: &'static [u8] = b"reply";
}

pub struct Incoming {
    pub request: Request,
    response: mpsc::Sender<Reply>,
}
impl Incoming {
    pub fn reply(self, result: Reply) {
        let _ = self.response.send(result);
    }
}

fn random() -> Result<Token> {
    let mut bytes = [0; 32];
    #[cfg(unix)]
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(
                handle: *mut std::ffi::c_void,
                buf: *mut u8,
                size: u32,
                flags: u32,
            ) -> i32;
        }
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG accepts a null algorithm handle.
        let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), 32, 2) };
        ensure!(status == 0, "連携用の乱数を作成できません");
    }
    Ok(bytes)
}

#[cfg(unix)]
fn user() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // No parameters or preconditions.
    unsafe { geteuid() }
}

fn directory() -> Result<PathBuf> {
    let base = env::var_os("NISABA_SEERE_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            #[cfg(windows)]
            {
                env::var_os("LOCALAPPDATA").map(PathBuf::from)
            }
            #[cfg(target_os = "macos")]
            {
                Some(PathBuf::from(env::var_os("HOME")?).join("Library/Application Support"))
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                Some(PathBuf::from(env::var_os("HOME")?).join(".local/state"))
            }
        })
        .context("連携用のユーザーフォルダがありません")?;
    ensure!(base.is_absolute(), "連携には絶対パスのフォルダが必要です");
    prepare(&base.join("nisaba-seere-v1"))
}

fn normal(path: &Path, dir: bool) -> Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    ensure!(
        if dir { meta.is_dir() } else { meta.is_file() },
        "連携先の種類が不正です"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "リンクは連携に使えません"
        );
    }
    Ok(meta)
}

fn prepare(path: &Path) -> Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(path)?;
    let _meta = normal(path, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            _meta.uid() == user() && _meta.mode() & 0o077 == 0,
            "連携用フォルダを本人だけが利用できるようにしてください"
        );
    }
    Ok(path.canonicalize()?)
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    port: u16,
    key: Token,
}
impl Endpoint {
    fn address(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.port))
    }
}
fn endpoint_path(dir: &Path, app: App) -> PathBuf {
    dir.join(format!("{}.json", app.name()))
}

fn lock(dir: &Path, app: App, suffix: &str) -> Result<Option<File>> {
    let path = dir.join(format!("{}.{suffix}", app.name()));
    // create_new also fails on a dangling link, without creating its target.
    let file = match File::create_new(&path) {
        Ok(new) => new,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            normal(&path, false)?;
            File::options().read(true).write(true).open(&path)?
        }
        Err(e) => return Err(e.into()),
    };
    normal(&path, false)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

fn publish(dir: &Path, app: App, endpoint: &Endpoint) -> Result<()> {
    let path = endpoint_path(dir, app);
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    let bytes = serde_json::to_vec(endpoint)?;
    #[cfg(windows)]
    let bytes = protect(&bytes, true)?;
    temp.write_all(&bytes)?;
    if path.try_exists()? {
        // After a crash a valid stale descriptor can be replaced under the
        // application lock. Never overwrite an unrelated file in its place.
        lookup(dir, app).context("既存の連携情報を安全に更新できません")?;
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    Ok(())
}
fn lookup(dir: &Path, app: App) -> Result<Endpoint> {
    let path = endpoint_path(dir, app);
    normal(&path, false)?;
    let mut bytes = Vec::new();
    File::open(path)?.take(4096).read_to_end(&mut bytes)?;
    #[cfg(windows)]
    let bytes = protect(&bytes, false)?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!("連携先の認証情報を読めません"))
}

#[cfg(windows)]
fn protect(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    #[repr(C)]
    struct Blob {
        size: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            data: *const Blob,
            description: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            data: *const Blob,
            description: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(ptr: *mut c_void) -> *mut c_void;
    }
    let data = Blob {
        size: u32::try_from(input.len())?,
        data: input.as_ptr().cast_mut(),
    };
    let mut out = Blob {
        size: 0,
        data: null_mut(),
    };
    // DPAPI with user scope and CRYPTPROTECT_UI_FORBIDDEN. Input is borrowed
    // for the call only. DPAPI allocates the result with LocalAlloc.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&data, null(), null(), null_mut(), null_mut(), 1, &mut out)
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null_mut(),
                null_mut(),
                1,
                &mut out,
            )
        };
        ensure!(
            ok != 0 && !out.data.is_null(),
            "現在のユーザーで連携先を確認できません"
        );
        let bytes = std::slice::from_raw_parts(out.data, out.size as usize).to_vec();
        LocalFree(out.data.cast());
        Ok(bytes)
    }
}

// Both peers contribute a fresh nonce. Each frame uses a separate HMAC key
// so a frame cannot be reflected, reordered or replayed on a new connection.
struct Session {
    stream: TcpStream,
    context: Token,
}
impl Session {
    fn begin(mut stream: TcpStream, secret: &Token, server: bool) -> Result<Self> {
        // Winsock inherits the listener's nonblocking mode on accept.
        // All frames on the worker use blocking I/O with bounded timeouts.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(SHORT))?;
        stream.set_write_timeout(Some(SHORT))?;
        stream.set_nodelay(true)?;
        let local = random()?;
        stream.write_all(&local)?;
        let mut remote = [0; 32];
        stream.read_exact(&mut remote)?;
        let mut nonces = [0; 64];
        let (first, second) = if server {
            (local, remote)
        } else {
            (remote, local)
        };
        nonces[..32].copy_from_slice(&first);
        nonces[32..].copy_from_slice(&second);
        Ok(Self {
            stream,
            context: crate::bridge_hmac(secret, &nonces),
        })
    }

    fn tag(&self, label: &[u8], bytes: &[u8]) -> Token {
        crate::bridge_hmac(&crate::bridge_hmac(&self.context, label), bytes)
    }
    fn write(&mut self, label: &[u8], bytes: &[u8], limit: usize) -> Result<()> {
        ensure!(bytes.len() <= limit, "連携データが大きすぎます");
        let tag = self.tag(label, bytes);
        self.stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
        self.stream.write_all(&tag)?;
        self.stream.write_all(bytes)?;
        Ok(())
    }
    fn read(&mut self, label: &[u8], limit: usize) -> Result<Vec<u8>> {
        let mut length = [0; 4];
        self.stream.read_exact(&mut length)?;
        let size = u32::from_be_bytes(length) as usize;
        ensure!(size <= limit, "連携データが大きすぎます");
        let mut tag = [0; 32];
        self.stream.read_exact(&mut tag)?;
        let mut bytes = vec![0; size];
        self.stream.read_exact(&mut bytes)?;
        let expected = self.tag(label, &bytes);
        let mut difference = 0u8;
        for (a, b) in expected.into_iter().zip(tag) {
            difference |= std::hint::black_box(a ^ b);
        }
        ensure!(difference == 0, "連携先を認証できません");
        Ok(bytes)
    }
    fn put<T: Control>(&mut self, value: &T) -> Result<()> {
        let bytes =
            serde_json::to_vec(value).map_err(|_| anyhow::anyhow!("連携要求を変換できません"))?;
        self.write(T::LABEL, &bytes, CONTROL_LIMIT)
    }
    fn get<T: Control>(&mut self) -> Result<T> {
        let bytes = self.read(T::LABEL, CONTROL_LIMIT)?;
        // Serde also accepts positional arrays for structs. v1 requires a
        // single object with named fields, after size and HMAC verification.
        let invalid = || anyhow::anyhow!("連携データの形式が不正です");
        let text = std::str::from_utf8(&bytes).map_err(|_| invalid())?;
        if !text.trim_start().starts_with('{') {
            return Err(invalid());
        }
        let mut decoder = serde_json::Deserializer::from_str(text);
        let frame = T::deserialize(&mut decoder).map_err(|_| invalid())?;
        decoder.end().map_err(|_| invalid())?;
        Ok(frame)
    }
}

pub struct Server {
    queue: mpsc::Receiver<Incoming>,
    stop: Arc<AtomicBool>,
    dir: PathBuf,
    app: App,
    endpoint: Endpoint,
    _lock: File,
}
impl Server {
    pub fn start(app: App) -> Result<Self> {
        Self::start_in(app, &directory()?)
    }
    fn start_in(app: App, dir: &Path) -> Result<Self> {
        let guard =
            lock(dir, app, "lock")?.context("別のウィンドウがアプリ連携を受け付けています")?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let endpoint = Endpoint {
            port: listener.local_addr()?.port(),
            key: random()?,
        };
        let (tx, queue) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            app,
            tx,
            stop: stop.clone(),
            secret: endpoint.key,
            results: VecDeque::new(),
        };
        publish(dir, app, &endpoint)?;
        let server = Self {
            queue,
            stop,
            dir: dir.to_owned(),
            app,
            endpoint,
            _lock: guard,
        };
        thread::Builder::new()
            .name("local-bridge".into())
            .spawn(move || worker.run(listener))?;
        Ok(server)
    }

    pub fn poll(&self) -> Option<Incoming> {
        self.queue.try_recv().ok()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if lookup(&self.dir, self.app).is_ok_and(|active| active == self.endpoint) {
            let _ = fs::remove_file(endpoint_path(&self.dir, self.app));
        }
    }
}

struct Worker {
    app: App,
    tx: mpsc::SyncSender<Incoming>,
    stop: Arc<AtomicBool>,
    secret: Token,
    results: VecDeque<Response>,
}
impl Worker {
    fn run(mut self, listener: TcpListener) {
        while !self.stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, address)) if address.ip().is_loopback() => {
                    let _ = self.handle(stream);
                }
                _ => thread::sleep(Duration::from_millis(25)),
            }
        }
    }
    fn handle(&mut self, stream: TcpStream) -> Result<()> {
        let mut session = Session::begin(stream, &self.secret, true)?;
        session.read(b"hello", 0)?;
        session.put(&Capabilities {
            protocol: PROTOCOL.to_owned(),
            app: self.app,
            open: true,
            saved: self.app == App::Seere,
            copy_limit: COPY_LIMIT,
        })?;
        let Envelope {
            id,
            from,
            mut request,
        } = session.get()?;
        ensure!(from == self.app.peer(), "連携元が異なります");
        if let Request::Copy { text, .. } = &mut request {
            *text = String::from_utf8(session.read(b"copy", COPY_LIMIT)?)
                .map_err(|_| anyhow::anyhow!("一時コピーは UTF-8 が必要です"))?;
        }
        request.validate(from)?;
        if let Some(previous) = self.results.iter().find(|r| r.id == id) {
            return session.put(previous);
        }
        let (response, rx) = mpsc::channel();
        let result = if self.tx.try_send(Incoming { request, response }).is_ok() {
            let start = Instant::now();
            loop {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(reply) => break reply,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        break Reply::Failed("相手が連携を終了しました".into());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if self.stop.load(Ordering::Acquire) || start.elapsed() >= RESPONSE {
                    break Reply::Attention("連携先で処理結果を確認してください".into());
                }
            }
        } else {
            Reply::Failed("連携先が処理中です".into())
        };
        // Cache only acknowledgements. Even if the sending connection died
        // after processing, the same ID can retrieve the result exactly once.
        if self.results.len() >= 256 {
            self.results.pop_front();
        }
        self.results.push_back(Response { id, result });
        session.put(self.results.back().unwrap())
    }
}

fn exchange(endpoint: &Endpoint, request: &Envelope) -> Result<Reply> {
    let stream = TcpStream::connect_timeout(&endpoint.address(), SHORT)?;
    let mut session = Session::begin(stream, &endpoint.key, false)?;
    session.write(b"hello", &[], 0)?;
    let caps: Capabilities = session.get()?;
    ensure!(
        caps.app == request.from.peer() && caps.protocol == PROTOCOL,
        "連携先が対応していない形式です"
    );
    match &request.request {
        Request::Copy { text, .. } => ensure!(
            caps.copy_limit > 0 && text.len() <= caps.copy_limit,
            "連携先でこの一時コピーを扱えません"
        ),
        Request::Open(_) => ensure!(caps.open, "連携先でこの原本を開けません"),
        Request::Saved { .. } if !caps.saved => return Ok(Reply::Ignored),
        _ => {}
    }
    session.put(request)?;
    if let Request::Copy { text, .. } = &request.request {
        session.write(b"copy", text.as_bytes(), COPY_LIMIT)?;
    }
    session.stream.set_read_timeout(Some(RESPONSE + SHORT))?;
    let response: Response = session.get()?;
    ensure!(response.id == request.id, "連携の応答が一致しません");
    Ok(response.result)
}

fn candidates(app: App) -> Vec<String> {
    let name = app.name();
    #[cfg(windows)]
    {
        let cpu = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        vec![
            format!("{name}.exe"),
            format!("{name}-windows-{cpu}-dev.exe"),
            format!("{name}-windows-{cpu}.exe"),
        ]
    }
    #[cfg(not(windows))]
    {
        vec![name.to_owned()]
    }
}

pub fn validate_executable(from: App, path: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && !path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        "相手アプリの絶対パスを選んでください"
    );
    let leaf = path.file_name().context("実行ファイル名がありません")?;
    ensure!(
        candidates(from.peer())
            .iter()
            .any(|n| leaf.eq_ignore_ascii_case(n)),
        "相手アプリの実行ファイル名が違います"
    );
    let parent = path.parent().context("相手のフォルダがありません")?;
    #[cfg(windows)]
    {
        let s = path
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase();
        ensure!(
            !s.starts_with(r"\\")
                || s.starts_with(r"\\wsl$\")
                || s.starts_with(r"\\wsl.localhost\")
                || s.starts_with(r"\\?\unc\wsl$\")
                || s.starts_with(r"\\?\unc\wsl.localhost\")
                || (s.starts_with(r"\\?\") && s.as_bytes().get(5) == Some(&b':')),
            "リモートの実行ファイルは起動できません"
        );
    }
    let _file = normal(path, false)?;
    let _dir = normal(parent, true)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            _file.mode() & 0o111 != 0
                && [&_file, &_dir]
                    .iter()
                    .all(|m| (m.uid() == user() || m.uid() == 0) && m.mode() & 0o022 == 0),
            "実行ファイルの所有者またはアクセス権限を確認してください"
        );
    }
    Ok(())
}

pub fn discover(from: App) -> Option<PathBuf> {
    let peer = from.peer();
    let mut roots = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        // Never search PATH, a document's directory, or Downloads.
        if !parent
            .iter()
            .any(|part| part.eq_ignore_ascii_case("Downloads") || part == "ダウンロード")
        {
            roots.push(parent.to_owned());
        }
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        roots.push(local.join(peer.name()).join("current"));
        roots.push(local.join("Programs").join(peer.name()));
    }
    #[cfg(target_os = "macos")]
    {
        let bundle = format!("Applications/{}.app/Contents/MacOS", peer.name());
        roots.push(Path::new("/").join(&bundle));
        if let Some(home) = env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(&bundle));
        }
    }
    let names = candidates(peer);
    for root in roots {
        for name in &names {
            let path = root.join(name);
            if validate_executable(from, &path).is_ok() {
                return Some(path);
            }
        }
    }
    None
}

fn marked(mut reader: impl Read) -> Result<bool> {
    let marker = PROTOCOL.as_bytes();
    let mut buf = vec![0; 128 * 1024];
    let mut keep = 0;
    loop {
        let n = reader.read(&mut buf[keep..])?;
        if n == 0 {
            return Ok(false);
        }
        let total = n + keep;
        if buf[..total].windows(marker.len()).any(|w| w == marker) {
            return Ok(true);
        }
        keep = total.min(marker.len() - 1);
        buf.copy_within(total - keep..total, 0);
    }
}

fn launch(from: App, path: &Path, request: &Request) -> Result<bool> {
    validate_executable(from, path)?;
    let modern = marked(File::open(path)?)?;
    let mut command = Command::new(path);
    if !modern {
        let Request::Open(source) = request else {
            bail!("旧版には一時コピーを渡せません。相手アプリを更新してください")
        };
        ensure!(
            source.path.is_file()
                && source
                    .path
                    .extension()
                    .is_some_and(|e| ["csv", "tsv", "txt"]
                        .iter()
                        .any(|name| e.eq_ignore_ascii_case(name))),
            "旧版で開ける保存済みファイルを選択してください"
        );
        command.arg(&source.path);
    }
    let mut child = command
        .current_dir(path.parent().context("起動先がありません")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("相手アプリを起動できません")?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(modern)
}

pub fn send(from: App, executable: Option<PathBuf>, request: Request) -> Result<Reply> {
    request.validate(from)?;
    dispatch(
        &directory()?,
        executable,
        Envelope {
            id: random()?,
            from,
            request,
        },
    )
}

fn dispatch(dir: &Path, executable: Option<PathBuf>, request: Envelope) -> Result<Reply> {
    let peer = request.from.peer();
    let start = Instant::now();
    let mut launching = None;
    let endpoint = loop {
        if lock(dir, peer, "lock")?.is_none() {
            if let Ok(endpoint) = lookup(dir, peer) {
                break endpoint;
            }
        } else if matches!(request.request, Request::Saved { .. }) {
            return Ok(Reply::Ignored);
        } else if launching.is_none()
            && let Some(guard) = lock(dir, peer, "launch")?
            && lock(dir, peer, "lock")?.is_some()
        {
            let path = executable
                .as_ref()
                .cloned()
                .or_else(|| discover(request.from))
                .with_context(|| {
                    format!(
                        "{} が見つかりません。実行ファイルを指定してください",
                        peer.name()
                    )
                })?;
            if !launch(request.from, &path, &request.request)? {
                return Ok(Reply::Legacy);
            }
            launching = Some(guard);
        }
        ensure!(
            start.elapsed() < Duration::from_secs(15),
            "相手アプリの起動を確認できませんでした"
        );
        thread::sleep(Duration::from_millis(75));
    };
    drop(launching);
    // Retry only within this exact authentication session, with the same ID.
    // Never relaunch or use a legacy fallback after a possibly accepted request.
    match exchange(&endpoint, &request) {
        Ok(reply) => Ok(reply),
        Err(_) => exchange(&endpoint, &request)
            .context("連携結果を確認できません。相手アプリの表示をご確認ください"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(server: &Server) -> Result<Incoming> {
        let start = Instant::now();
        loop {
            if let Some(message) = server.poll() {
                return Ok(message);
            }
            ensure!(start.elapsed() < SHORT, "No incoming request");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn only_accept_complete_v1_reply_objects() -> Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let stream = TcpStream::connect(listener.local_addr()?)?;
        let mut peer = Session {
            stream,
            context: [7; 32],
        };
        let mut client = Session {
            stream: listener.accept()?.0,
            context: peer.context,
        };
        let valid = serde_json::json!({
            "id": vec![0; 32],
            "result": {"Opened": {"existing": true, "positioned": false}}
        });
        let mut outer = valid.clone();
        outer["extra"] = true.into();
        let mut inner = valid.clone();
        inner["result"]["Opened"]["extra"] = true.into();
        let array = serde_json::json!([valid["id"], valid["result"]]);
        let mut unexpected = Vec::new();
        for (name, data, ok) in [
            ("normal", valid.to_string(), true),
            ("outer", outer.to_string(), false),
            ("inner", inner.to_string(), false),
            ("array", array.to_string(), false),
            ("trailing", format!("{valid} {{}}"), false),
        ] {
            peer.write(b"reply", data.as_bytes(), CONTROL_LIMIT)?;
            if client.get::<Response>().is_ok() != ok {
                unexpected.push(name);
            }
        }
        assert!(
            unexpected.is_empty(),
            "Unexpected outcomes for {unexpected:?}"
        );
        Ok(())
    }

    fn sample() -> Request {
        Request::Copy {
            text: "00123\t\"麦\r\n🐭\"\t\r\n".into(),
            delimiter: '\t',
            header: true,
        }
    }

    #[test]
    fn private_copy_and_deduplication_work_both_ways() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = prepare(&temp.path().join("ipc"))?;
        for app in [App::Nisaba, App::Seere] {
            let server = Server::start_in(app, &dir)?;
            assert!(Server::start_in(app, &dir).is_err());
            let request = Envelope {
                id: random()?,
                from: app.peer(),
                request: sample(),
            };
            let endpoint = lookup(&dir, app)?;
            let mut wrong = lookup(&dir, app)?;
            wrong.key[0] ^= 1;
            assert!(exchange(&wrong, &request).is_err());
            assert!(server.poll().is_none());
            let root = dir.clone();
            let worker = thread::spawn(move || -> Result<()> {
                let result = dispatch(&root, Some(root.join("missing")), request)?;
                ensure!(
                    matches!(
                        result,
                        Reply::Opened {
                            existing: false,
                            positioned: false
                        }
                    ),
                    "wrong ack"
                );
                Ok(())
            });
            let incoming = next(&server).inspect_err(|_| {
                if worker.is_finished() {
                    eprintln!("worker exited before delivery");
                }
            })?;
            assert!(
                matches!(&incoming.request,Request::Copy{text,delimiter:'\t',header:true} if text=="00123\t\"麦\r\n🐭\"\t\r\n")
            );
            incoming.reply(Reply::Opened {
                existing: false,
                positioned: false,
            });
            worker.join().unwrap()?;
            let duplicate = Envelope {
                id: random()?,
                from: app.peer(),
                request: sample(),
            };
            let sender = thread::spawn(move || -> Result<()> {
                for _ in 0..2 {
                    ensure!(
                        matches!(exchange(&endpoint, &duplicate)?, Reply::Ignored),
                        "wrong cached ack"
                    );
                }
                Ok(())
            });
            next(&server)?.reply(Reply::Ignored);
            sender.join().unwrap()?;
            assert!(server.poll().is_none());
            for file in fs::read_dir(&dir)? {
                let path = file?.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    assert!(!fs::read(path)?.windows(5).any(|w| w == b"00123"));
                }
            }
            drop(server);
            assert!(!endpoint_path(&dir, app).exists());
        }
        Ok(())
    }

    #[test]
    fn stale_registration_is_replaced_but_an_unrelated_file_is_preserved() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = prepare(&temp.path().join("ipc"))?;
        let app = App::Seere;
        let stale = Endpoint {
            port: 1,
            key: random()?,
        };
        publish(&dir, app, &stale)?;
        let server = Server::start_in(app, &dir)?;
        assert!(lookup(&dir, app)? != stale);
        let path = endpoint_path(&dir, app);
        fs::write(&path, b"unrelated")?;
        drop(server);
        assert!(Server::start_in(app, &dir).is_err());
        assert_eq!(fs::read(path)?, b"unrelated");
        Ok(())
    }

    #[test]
    fn stale_endpoint_and_unavailable_peer_never_launch_on_saved() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = prepare(&temp.path().join("ipc"))?;
        publish(
            &dir,
            App::Seere,
            &Endpoint {
                port: 1,
                key: random()?,
            },
        )?;
        let request = Envelope {
            id: random()?,
            from: App::Nisaba,
            request: Request::Saved {
                path: dir.join("a.tsv"),
                sha256: "a".repeat(64),
            },
        };
        request.request.validate(request.from)?;
        assert!(matches!(
            dispatch(&dir, Some(dir.join("missing")), request)?,
            Reply::Ignored
        ));
        Ok(())
    }

    #[test]
    fn source_roundtrip_and_bounds() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut source = Source {
            path: temp.path().join("空 白 & / test.tsv"),
            sha256: "f".repeat(64),
            encoding: "UTF-16LE".into(),
            bom: true,
            delimiter: '\t',
            header: Some(1),
            line: Some(4),
            column: Some(2),
        };
        let encoded = serde_json::to_vec(&Request::Open(source.clone()))?;
        let decoded: Request = serde_json::from_slice(&encoded)?;
        decoded.validate(App::Seere)?;
        assert!(
            matches!(decoded,Request::Open(s) if s.path==source.path && s.line==Some(4) && s.column==Some(2) && s.header==Some(1))
        );
        source.column = Some(0);
        assert!(Request::Open(source.clone()).validate(App::Seere).is_err());
        source.column = None;
        source.sha256 = "A".repeat(64);
        assert!(Request::Open(source).validate(App::Seere).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"Execute":{"cmd":"no"}}"#).is_err());
        assert!(
            Request::Copy {
                text: "a".repeat(COPY_LIMIT + 1),
                delimiter: ',',
                header: false
            }
            .validate(App::Seere)
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn legacy_copy_is_refused_and_marker_spans_chunks() -> Result<()> {
        let mut bytes = vec![0; 128 * 1024 - 5];
        assert!(!marked(&bytes[..])?);
        bytes.extend_from_slice(PROTOCOL.as_bytes());
        assert!(marked(&bytes[..])?);
        let temp = tempfile::tempdir()?;
        let root = prepare(&temp.path().join("apps"))?;
        let peer = root.join(&candidates(App::Seere)[0]);
        fs::write(&peer, b"legacy")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&peer, fs::Permissions::from_mode(0o700))?;
        }
        validate_executable(App::Nisaba, &peer)?;
        assert!(validate_executable(App::Seere, &peer).is_err());
        assert!(
            launch(App::Nisaba, &peer, &sample())
                .unwrap_err()
                .to_string()
                .contains("旧版")
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuse_shared_state_and_executable_links() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir()?;
        let dir = prepare(&temp.path().join("ipc"))?;
        let link = dir.join("seere");
        symlink("other", &link)?;
        assert!(validate_executable(App::Nisaba, &link).is_err());
        symlink("other", dir.join("seere.lock"))?;
        assert!(lock(&dir, App::Seere, "lock").is_err());
        assert!(!dir.join("other").exists());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))?;
        assert!(prepare(&dir).is_err());
        Ok(())
    }
}
