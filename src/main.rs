//! mini-agent: a tiny terminal coding agent for a *local* LLM.
//!
//! Talks to any OpenAI-compatible endpoint (Ollama, llama.cpp, LM Studio, vLLM).
//! Blocking HTTP, no async, non-streaming tool loop — kept deliberately small so
//! it is easy to read and extend.

use clap::Parser;
use reedline::{
    default_emacs_keybindings, Completer, DescriptionMode, EditCommand, Emacs, FileBackedHistory, IdeMenu,
    KeyCode, KeyModifiers, MenuBuilder, Prompt, PromptEditMode, PromptHistorySearch,
    PromptHistorySearchStatus, Reedline, ReedlineEvent, ReedlineMenu, Signal, Span, Suggestion,
};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::os::unix::process::CommandExt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

thread_local! {
    /// True on a sub-agent's thread: it prints nothing (sub-agents can run side by
    /// side), and shows its progress as one status line instead (see set_status).
    static QUIET: Cell<bool> = const { Cell::new(false) };
    /// Which status line (sub-agent number) this thread reports to.
    static SLOT: Cell<usize> = const { Cell::new(0) };
}

fn quiet() -> bool {
    QUIET.with(|q| q.get())
}

/// print! / println! / eprint! / eprintln! that stay silent on a sub-agent's thread.
macro_rules! out { ($($t:tt)*) => { if !quiet() { print!($($t)*) } } }
macro_rules! outln { ($($t:tt)*) => { if !quiet() { println!($($t)*) } } }
macro_rules! err { ($($t:tt)*) => { if !quiet() { eprint!($($t)*) } } }
macro_rules! errln { ($($t:tt)*) => { if !quiet() { eprintln!($($t)*) } } }

const OPENAI_BASE: &str = "http://localhost:11434/v1"; // Ollama default
const SIMPLE_BASE: &str = "http://localhost:1234"; // "responses"-style API default
const DEFAULT_MODEL: &str = "qwen2.5-coder:7b";
const TOOL_NAMES: [&str; 8] =
    ["read_file", "write_file", "edit_file", "list_dir", "grep", "glob", "run_bash", "job"];

/// Request statistics for the whole process (all threads, sub-agents included).
/// Printed after a turn when config `"stats": true` or env MINI_AGENT_STATS is set.
static ST_REQ: AtomicUsize = AtomicUsize::new(0);
static ST_PROMPT: AtomicUsize = AtomicUsize::new(0);
static ST_COMPL: AtomicUsize = AtomicUsize::new(0);
static ST_TTFT_MS: AtomicUsize = AtomicUsize::new(0); // waiting for the first token ≈ prefill
static ST_GEN_MS: AtomicUsize = AtomicUsize::new(0); // first token → end ≈ decode
static ST_ON: AtomicBool = AtomicBool::new(false);

/// Sampling options from config `"sampling"` (temperature, top_p, min_p, …),
/// merged into every chat request.
static SAMPLING: Mutex<Option<Value>> = Mutex::new(None);

/// Bearer token for the active backend, applied per request (not baked into the client)
/// so switching provider/server in the REPL switches the key too.
static AUTH: Mutex<Option<String>> = Mutex::new(None);

fn auth(rb: reqwest::blocking::RequestBuilder) -> reqwest::blocking::RequestBuilder {
    match AUTH.lock().unwrap().as_ref() {
        Some(k) => match reqwest::header::HeaderValue::from_str(&format!("Bearer {k}")) {
            Ok(mut v) => {
                v.set_sensitive(true);
                rb.header(reqwest::header::AUTHORIZATION, v)
            }
            Err(_) => rb,
        },
        None => rb,
    }
}

fn apply_sampling(body: &mut Value) {
    if let Some(Value::Object(m)) = SAMPLING.lock().unwrap().as_ref() {
        for (k, v) in m {
            body[k.as_str()] = v.clone();
        }
    }
}

fn print_stats() {
    if !ST_ON.load(Ordering::Relaxed) {
        return;
    }
    let n = ST_REQ.load(Ordering::Relaxed);
    if n == 0 {
        return;
    }
    let (p, c) = (ST_PROMPT.load(Ordering::Relaxed), ST_COMPL.load(Ordering::Relaxed));
    let (ttft, gen) = (ST_TTFT_MS.load(Ordering::Relaxed), ST_GEN_MS.load(Ordering::Relaxed));
    let tps = if gen > 0 { c as f64 * 1000.0 / gen as f64 } else { 0.0 };
    eprintln!(
        "\x1b[2m[stats] requests={n} prompt_tokens={p} completion_tokens={c} wait_first_token={:.1}s decode={:.1}s ({tps:.0} tok/s)\x1b[0m",
        ttft as f64 / 1000.0,
        gen as f64 / 1000.0
    );
}

fn on_path(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
        .unwrap_or(false)
}

/// Facts about the machine, computed once and kept identical for the whole session
/// (so the KV-cache prefix stays valid): saves the model from probing for `python`.
fn env_block() -> String {
    let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default();
    let mut git = false;
    let mut d = std::env::current_dir().ok();
    while let Some(p) = d {
        if p.join(".git").exists() {
            git = true;
            break;
        }
        d = p.parent().map(|x| x.to_path_buf());
    }
    let probe = ["python3", "python", "node", "cargo", "go", "git", "rg"];
    let have: Vec<&str> = probe.iter().copied().filter(|b| on_path(b)).collect();
    let miss: Vec<&str> = probe.iter().copied().filter(|b| !on_path(b) && !matches!(*b, "go" | "rg")).collect();
    let mut s = format!(
        "\n\nEnv: cwd={cwd}; {}; {}git repo; PATH has: {}",
        std::env::consts::OS,
        if git { "" } else { "no " },
        have.join(" ")
    );
    if !miss.is_empty() {
        s.push_str(&format!("; missing: {}", miss.join(" ")));
    }
    s
}

/// Set by the SIGINT handler while the model is streaming or a command is
/// running, so either can stop early. During line editing reedline keeps the
/// terminal in raw mode, so Ctrl-C arrives there as a key event (not SIGINT)
/// and this never fires — it only trips while the terminal is in cooked mode.
static CANCEL: AtomicBool = AtomicBool::new(false);

/// Set by a sub-agent that sees Ctrl-C while sub-agents run, so all of them stop
/// (they only read CANCEL, never clear it; the main turn clears it afterwards).
static ABORT: AtomicBool = AtomicBool::new(false);

/// Has the user pressed Ctrl-C for the work running on this thread?
fn cancelled() -> bool {
    if quiet() {
        if CANCEL.load(Ordering::SeqCst) {
            ABORT.store(true, Ordering::SeqCst);
        }
        ABORT.load(Ordering::SeqCst)
    } else {
        CANCEL.load(Ordering::SeqCst)
    }
}

/// Like cancelled(), but on the main thread also clears the flag (it's handled).
fn take_cancel() -> bool {
    if quiet() {
        ABORT.load(Ordering::SeqCst)
    } else {
        CANCEL.swap(false, Ordering::SeqCst)
    }
}

/// Async-signal-safe: only stores to an atomic, nothing else.
extern "C" fn on_sigint(_sig: libc::c_int) {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Process groups of the running background jobs (0 = free slot), kept where a
/// signal handler can read them without locking.
static JOB_PGIDS: [AtomicI32; 32] = [const { AtomicI32::new(0) }; 32];

/// Terminal closed (SIGHUP) or we were told to quit (SIGTERM): stop the
/// background jobs first, so no server is left running with nobody to stop it.
/// Async-signal-safe: atomics, kill() and _exit() only.
extern "C" fn on_hangup(_sig: libc::c_int) {
    for slot in &JOB_PGIDS {
        let pgid = slot.load(Ordering::SeqCst);
        if pgid > 0 {
            unsafe { libc::kill(-pgid, libc::SIGTERM) };
        }
    }
    unsafe { libc::_exit(129) };
}

/// Install the Ctrl-C, hang-up and terminate handlers once, at startup.
fn install_sigint_handler() {
    unsafe {
        libc::signal(libc::SIGINT, on_sigint as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_hangup as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_hangup as *const () as libc::sighandler_t);
    }
}

// ---------- Esc Esc: stop the current turn from the keyboard ----------
//
// While the agent works the terminal is in its normal line mode: keys wait for
// Enter, so a lone Esc never reaches us. During a turn we switch it to cbreak
// mode (each key arrives at once, no echo; Ctrl-C still sends SIGINT) and a
// thread watches the keys: Esc twice within 2s stops the turn, like Ctrl-C.
// Anything else typed is kept and put back in the prompt when the turn ends.

/// The terminal settings to return to (saved when key watching starts).
static ORIG_TERMIOS: Mutex<Option<libc::termios>> = Mutex::new(None);
/// Held by the key watcher while it reads, and by whoever asks the user a
/// question on stdin, so the watcher never swallows the answer.
static STDIN_LOCK: Mutex<()> = Mutex::new(());
static WATCHING: AtomicBool = AtomicBool::new(false);
/// Set while a question waits for its answer: the watcher keeps off stdin.
/// (A Mutex alone isn't enough: it isn't fair, the watcher would win it back.)
static ASKING: AtomicBool = AtomicBool::new(false);
/// What the user typed while the agent was busy (goes back into the prompt).
static TYPED_AHEAD: Mutex<String> = Mutex::new(String::new());

/// cbreak on: keys one by one, no echo. Off: back to the saved settings.
fn set_cbreak(on: bool) {
    let Some(mut t) = ORIG_TERMIOS.lock().ok().and_then(|g| *g) else { return };
    if on {
        t.c_lflag &= !(libc::ICANON | libc::ECHO);
        t.c_cc[libc::VMIN] = 1;
        t.c_cc[libc::VTIME] = 0;
    }
    unsafe { libc::tcsetattr(0, libc::TCSANOW, &t) };
}

/// Read one line typed by the user (an answer to a question). None at end of
/// input (Ctrl-D), or when the user stops the turn (Esc Esc or Ctrl-C) instead
/// of answering: CANCEL is then set.
fn read_answer() -> Option<String> {
    ASKING.store(true, Ordering::SeqCst); // the watcher keeps off stdin now
    let answer = {
        let _stdin = STDIN_LOCK.lock();
        if WATCHING.load(Ordering::SeqCst) {
            read_answer_keys()
        } else {
            let mut line = String::new();
            match io::stdin().read_line(&mut line) {
                Ok(n) if n > 0 => Some(line),
                _ => None,
            }
        }
    };
    ASKING.store(false, Ordering::SeqCst);
    answer
}

/// read_answer while the terminal is in cbreak mode: we get each key, so we
/// echo it ourselves, and Esc Esc or Ctrl-C can stop the turn right here.
fn read_answer_keys() -> Option<String> {
    let mut line = String::new();
    let mut escs = 0;
    let mut buf = [0u8; 256];
    loop {
        if CANCEL.load(Ordering::SeqCst) {
            eprint!("\r\n");
            return None; // Ctrl-C (SIGINT) while waiting
        }
        let mut pfd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut pfd, 1, 100) } <= 0 {
            continue;
        }
        let n = unsafe { libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n <= 0 {
            return None;
        }
        let bytes = &buf[..n as usize];
        if bytes.iter().all(|&b| b == 0x1b) {
            escs += bytes.len();
            if escs >= 2 {
                CANCEL.store(true, Ordering::SeqCst);
                eprint!("\r\n\x1b[33m⏹ Esc Esc — đang dừng…\x1b[0m\r\n");
                return None;
            }
            continue;
        }
        escs = 0;
        if bytes[0] == 0x1b {
            continue; // an arrow or other special key: ignore
        }
        for c in String::from_utf8_lossy(bytes).chars() {
            match c {
                '\r' | '\n' => {
                    eprint!("\r\n");
                    return Some(line);
                }
                '\x7f' | '\x08' => {
                    if line.pop().is_some() {
                        eprint!("\x08 \x08");
                    }
                }
                '\x04' if line.is_empty() => return None,
                c if !c.is_control() => {
                    line.push(c);
                    eprint!("{c}");
                }
                _ => {}
            }
        }
    }
}

/// Watches the keyboard for the length of a turn; dropping it stops watching
/// and restores the terminal.
struct KeyWatch {
    stop: std::sync::Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl KeyWatch {
    /// None if stdin isn't a terminal (piped input, tests).
    fn start() -> Option<KeyWatch> {
        let mut t: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(0, &mut t) } != 0 {
            return None;
        }
        *ORIG_TERMIOS.lock().ok()? = Some(t);
        set_cbreak(true);
        WATCHING.store(true, Ordering::SeqCst);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::spawn(move || watch_keys(&flag));
        Some(KeyWatch { stop, thread: Some(thread) })
    }
}

impl Drop for KeyWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        WATCHING.store(false, Ordering::SeqCst);
        set_cbreak(false);
    }
}

fn watch_keys(stop: &AtomicBool) {
    let mut first_esc: Option<Instant> = None;
    let mut buf = [0u8; 256];
    while !stop.load(Ordering::SeqCst) {
        if ASKING.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        let n = {
            let _stdin = STDIN_LOCK.lock();
            let mut pfd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
            if unsafe { libc::poll(&mut pfd, 1, 100) } <= 0 {
                continue; // nothing typed; let go of stdin between polls
            }
            unsafe { libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) }
        };
        if n <= 0 {
            break;
        }
        let bytes = &buf[..n as usize];
        // Esc presses arrive as lone ESC bytes; an arrow key is ESC followed by
        // more bytes in the same read (ESC [ A), which is not an Esc press.
        if bytes.iter().all(|&b| b == 0x1b) {
            for _ in bytes {
                match first_esc {
                    Some(t) if t.elapsed() < Duration::from_secs(2) => {
                        CANCEL.store(true, Ordering::SeqCst);
                        eprint!("\r\n\x1b[33m⏹ Esc Esc — đang dừng…\x1b[0m\r\n");
                        first_esc = None;
                    }
                    _ => {
                        eprint!("\r\n\x1b[2m[Esc lần nữa để dừng]\x1b[0m\r\n");
                        first_esc = Some(Instant::now());
                    }
                }
            }
        } else if bytes[0] != 0x1b {
            let mut ahead = TYPED_AHEAD.lock().unwrap_or_else(|e| e.into_inner());
            for c in String::from_utf8_lossy(bytes).chars() {
                match c {
                    '\x7f' | '\x08' => {
                        ahead.pop();
                    }
                    '\r' | '\n' => ahead.push(' '),
                    c if !c.is_control() => ahead.push(c),
                    _ => {}
                }
            }
        }
    }
}

/// Backend wire protocol.
#[derive(Clone, Copy, PartialEq)]
enum Provider {
    /// OpenAI-compatible /chat/completions with messages, tools and SSE streaming.
    OpenAi,
    /// "Responses"-style /api/v1/chat: one `input` string + `system_prompt`,
    /// returns `output[]`; no native tools, no streaming.
    Simple,
}

#[derive(Parser)]
#[command(name = "mini-agent", about = "Tiny local-LLM coding agent")]
struct Cli {
    /// One-shot prompt. Omit to enter the interactive REPL.
    prompt: Option<String>,

    /// Backend: "openai", "unsloth" (OpenAI protocol + API key, default http://127.0.0.1:8888/v1)
    /// or "simple" (responses-style /api/v1/chat).
    #[arg(long, env = "LLM_PROVIDER")]
    provider: Option<String>,

    /// Base URL. Defaults per provider (Ollama …/v1, or http://localhost:1234).
    #[arg(long, env = "LLM_BASE_URL")]
    base_url: Option<String>,

    /// Model name as the backend knows it.
    #[arg(long, env = "LLM_MODEL")]
    model: Option<String>,

    /// API key sent as "Authorization: Bearer <key>" (Unsloth needs one). Also: config
    /// "api_key", or env UNSLOTH_API_KEY.
    #[arg(long, env = "LLM_API_KEY", hide_env_values = true)]
    api_key: Option<String>,

    /// Attach an image to the prompt (repeatable). Needs a vision model + openai provider.
    #[arg(long = "image", value_name = "PATH")]
    image: Vec<String>,

    /// Skip confirmations for file writes and shell commands.
    #[arg(long)]
    yolo: bool,

    /// Context budget in tokens. Default: ask LM Studio, else 8192.
    #[arg(long, env = "LLM_CONTEXT")]
    context: Option<usize>,

    /// Thinking level sent as reasoning_effort: none | low | medium | high.
    /// Default: whatever the model does on its own.
    #[arg(long, env = "LLM_THINK")]
    think: Option<String>,
}

const THINK_LEVELS: [&str; 4] = ["none", "low", "medium", "high"];

/// Parse a thinking level; "default" (or "") means "don't send one".
fn parse_think(s: &str) -> Result<Option<String>, String> {
    let s = s.trim().to_ascii_lowercase();
    match s.as_str() {
        "" | "default" => Ok(None),
        _ if THINK_LEVELS.contains(&s.as_str()) => Ok(Some(s)),
        _ => Err(format!("unknown thinking level '{s}' (none|low|medium|high|default)")),
    }
}

const UNSLOTH_BASE: &str = "http://127.0.0.1:8888/v1"; // Unsloth Studio / `unsloth` server
const UNSLOTH_MODEL: &str = "unsloth/Qwen4-35B-A3B-GGUF:UD-IQ3_S";

fn is_unsloth(s: &str) -> bool {
    s.eq_ignore_ascii_case("unsloth")
}

/// Canonical provider name: openai | simple | unsloth, or a custom name (lower-cased) that the
/// config defines under `"providers": {"<name>": {...}}` (OpenAI protocol).
fn canon_provider(s: &str) -> String {
    let l = s.trim().to_ascii_lowercase();
    if is_unsloth(&l) {
        "unsloth".into()
    } else if parse_provider(&l) == Provider::Simple {
        "simple".into()
    } else if l.is_empty() || l == "openai" {
        "openai".into()
    } else {
        l
    }
}

fn same_provider(a: &str, b: &str) -> bool {
    canon_provider(a) == canon_provider(b)
}

/// The config as seen by provider `name`: the endpoint-specific keys (base_url, model, api_key,
/// context_tokens) come from the top level only if the config's own "provider" is `name`
/// (so an LM Studio setup isn't applied to Unsloth), then from the optional section named
/// after the provider (`"unsloth": {"api_key": …}`), which wins.
fn provider_file(file: &Value, name: &str) -> Value {
    let mut f = file.clone();
    let top = file["provider"].as_str().unwrap_or("openai");
    if !same_provider(top, name) {
        for k in ["base_url", "model", "api_key", "context_tokens"] {
            f.as_object_mut().map(|o| o.remove(k));
        }
    }
    let canon = canon_provider(name);
    let custom = file["providers"].as_object().and_then(|m| m.iter().find(|(k, _)| k.to_ascii_lowercase() == canon)).map(|(_, v)| v);
    let section = match (custom, canon.as_str()) {
        (Some(v), _) if v.is_object() => v.clone(),
        (_, "unsloth" | "simple" | "openai") => file[canon.as_str()].clone(),
        _ => Value::Null,
    };
    if let (Some(sec), Some(o)) = (section.as_object(), f.as_object_mut()) {
        for (k, v) in sec {
            o.insert(k.clone(), v.clone());
        }
    }
    f
}

fn parse_provider(s: &str) -> Provider {
    match s.to_ascii_lowercase().as_str() {
        "simple" | "responses" => Provider::Simple,
        _ => Provider::OpenAi,
    }
}

/// Effective settings after merging: CLI flag / env > config file > built-in default.
#[derive(Clone)]
struct Config {
    provider: Provider,
    /// Preset name "unsloth": OpenAI protocol with other defaults and a key.
    unsloth: bool,
    /// Canonical name of the active provider (shown in the REPL).
    name: String,
    /// Bearer token for the backend (never printed).
    api_key: Option<String>,
    /// The key was given explicitly (--api-key / config), so it is sent to any provider;
    /// a key from env UNSLOTH_API_KEY is only ever sent to the unsloth provider.
    key_explicit: bool,
    /// --api-key / LLM_API_KEY as given on the command line (kept for /provider switches).
    cli_key: Option<String>,
    base: String,
    model: String,
    yolo: bool,
    /// Context budget (tokens) and where it came from: "config", "auto" or "default".
    context: usize,
    context_src: &'static str,
    /// reasoning_effort to send (None = model default) and whether to print the thinking.
    think: Option<String>,
    show_thinking: bool,
    /// Model requests per turn before we stop and ask (config "max_steps").
    max_steps: u32,
    /// Most sub-agents running at once (config "parallel_agents"); 0 = no sub-agents.
    parallel_agents: usize,
}

const DEFAULT_MAX_STEPS: u32 = 30;

/// Sent when a turn runs out of steps and won't continue: one last request,
/// with tools off, so the user (or the parent agent) gets a report, not silence.
const STEP_LIMIT_NOTE: &str = "[Step limit reached: you cannot call tools now. Reply with a \
short report: what is done, what is not done yet (with any error still open), and what you \
would do next. The user can tell you to continue.]";

/// Ask whether to keep going after `done` steps. Enter = yes.
fn ask_continue(done: u32, more: u32) -> bool {
    eprint!(
        "\x1b[33m? Đã chạy {done} bước mà chưa xong. Chạy tiếp thêm {more} bước? [Y/n] \x1b[0m"
    );
    // Ctrl-D (end of input) means no; Esc Esc / Ctrl-C (CANCEL set) stops the turn.
    let Some(line) = read_answer() else {
        eprintln!();
        return false;
    };
    matches!(line.trim(), "" | "y" | "Y" | "yes" | "c" | "có")
}

/// Path of the JSON config file: $MINI_AGENT_CONFIG, else ~/.config/mini-agent/config.json.
fn config_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("MINI_AGENT_CONFIG") {
        return Some(PathBuf::from(p));
    }
    let home = std::env::var("HOME").ok()?;
    Some(Path::new(&home).join(".config/mini-agent/config.json"))
}

/// Load the JSON config file, or an empty object if missing or unparseable.
fn load_config_file() -> Value {
    config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({}))
}

impl Config {
    fn resolve(cli: &Cli, file: &Value) -> Config {
        let provider_str = cli
            .provider
            .clone()
            .or_else(|| file["provider"].as_str().map(String::from))
            .unwrap_or_else(|| "openai".into());
        let provider = parse_provider(&provider_str);
        let unsloth = is_unsloth(&provider_str);
        let cli_key = cli.api_key.clone();
        let pfile = provider_file(file, &provider_str);
        let file = &pfile; // endpoint keys below are scoped to the chosen provider
        let explicit = cli_key.clone().or_else(|| file["api_key"].as_str().map(String::from));
        let key_explicit = explicit.as_ref().is_some_and(|k| !k.trim().is_empty());
        let api_key = explicit
            .or_else(|| std::env::var("UNSLOTH_API_KEY").ok())
            .filter(|k| !k.trim().is_empty());

        let base = cli
            .base_url
            .clone()
            .or_else(|| file["base_url"].as_str().map(String::from))
            .unwrap_or_else(|| match provider {
                Provider::OpenAi if unsloth => UNSLOTH_BASE.into(),
                Provider::OpenAi => OPENAI_BASE.into(),
                Provider::Simple => SIMPLE_BASE.into(),
            });

        let model = cli
            .model
            .clone()
            .or_else(|| file["model"].as_str().map(String::from))
            .unwrap_or_else(|| if unsloth { UNSLOTH_MODEL.into() } else { DEFAULT_MODEL.into() });

        let yolo = cli.yolo || file["yolo"].as_bool().unwrap_or(false);

        let (context, context_src) = match cli
            .context
            .or_else(|| file["context_tokens"].as_u64().map(|n| n as usize))
        {
            Some(n) => (n, "config"),
            None => (8192, "default"),
        };

        let think_str = cli
            .think
            .clone()
            .or_else(|| file["reasoning_effort"].as_str().map(String::from))
            .unwrap_or_default();
        let think = parse_think(&think_str).unwrap_or_else(|e| {
            eprintln!("\x1b[33m[warn: {e}; using the model default]\x1b[0m");
            None
        });
        let show_thinking = file["show_thinking"].as_bool().unwrap_or(true);
        let max_steps = file["max_steps"].as_u64().map_or(DEFAULT_MAX_STEPS, |n| n.max(1) as u32);
        let parallel_agents = file["parallel_agents"].as_u64().map_or(SUB_MAX_PARALLEL, |n| n as usize);

        Config { provider, unsloth, name: canon_provider(&provider_str), api_key, key_explicit, cli_key, base, model, yolo, context, context_src, think, show_thinking, max_steps,
            parallel_agents }
    }

    /// Key to send with requests for the current provider (None = send nothing).
    fn effective_key(&self) -> Option<String> {
        self.api_key.clone().filter(|_| self.unsloth || self.key_explicit)
    }

    /// Make `AUTH` match the current provider.
    fn sync_auth(&self) {
        *AUTH.lock().unwrap() = self.effective_key();
    }

    /// REPL `/provider <name>`: switch protocol AND the endpoint, model and key that go with it.
    /// If the config file itself configures that provider, its base_url/model are used;
    /// otherwise the provider's own defaults.
    fn switch_provider(&mut self, name: &str, file: &Value) {
        let f = provider_file(file, name);
        self.provider = parse_provider(name);
        self.unsloth = is_unsloth(name);
        self.name = canon_provider(name);
        self.base = f["base_url"].as_str().map(String::from).unwrap_or_else(|| {
            match (self.provider, self.unsloth) {
                (Provider::Simple, _) => SIMPLE_BASE.into(),
                (Provider::OpenAi, true) => UNSLOTH_BASE.into(),
                (Provider::OpenAi, false) => OPENAI_BASE.into(),
            }
        });
        self.model = f["model"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| if self.unsloth { UNSLOTH_MODEL.into() } else { DEFAULT_MODEL.into() });
        let explicit = self.cli_key.clone().or_else(|| f["api_key"].as_str().map(String::from));
        self.key_explicit = explicit.as_ref().is_some_and(|k| !k.trim().is_empty());
        self.api_key = explicit
            .or_else(|| if self.unsloth { std::env::var("UNSLOTH_API_KEY").ok() } else { None })
            .filter(|k| !k.trim().is_empty());
        match f["context_tokens"].as_u64() {
            Some(n) => {
                self.context = n as usize;
                self.context_src = "config";
            }
            None => {
                self.context = 8192; // re-detected by refresh_context
                self.context_src = "default";
            }
        }
        self.sync_auth();
    }

    /// Name shown for the active provider.
    fn label(&self) -> String {
        self.name.clone()
    }

    /// Unless the budget was set explicitly, follow the context the model is
    /// actually loaded with in LM Studio (it changes when you reload the model).
    fn refresh_context(&mut self, client: &reqwest::blocking::Client) {
        if self.context_src == "config" {
            return;
        }
        if let Some(n) = detect_context(client, self) {
            self.context = n;
            self.context_src = "auto";
        }
    }
}

/// Ask LM Studio how much context the model is loaded with (`/api/v0/models/<id>`).
/// Other backends don't expose it, so they keep the config value or the default.
fn detect_context(client: &reqwest::blocking::Client, cfg: &Config) -> Option<usize> {
    let root = cfg.base.trim_end_matches('/').trim_end_matches("/v1");
    let url = format!("{root}/api/v0/models/{}", cfg.model);
    let resp = auth(client.get(url)).timeout(std::time::Duration::from_secs(2)).send().ok()?;
    let v: Value = resp.json().ok()?;
    if let Some(n) = v["loaded_context_length"].as_u64() {
        return Some(n as usize);
    }
    // OpenAI-style model list with a context field (Unsloth Studio: `context_length`).
    // The id may lack the ":quant" suffix the user typed, so match loosely.
    let want = cfg.model.as_str();
    let bare = want.rsplit_once(':').map_or(want, |(a, _)| a);
    if let Ok(r) = auth(client.get(format!("{}/models", cfg.base.trim_end_matches('/')))).timeout(std::time::Duration::from_secs(2)).send() {
        if let Ok(list) = r.json::<Value>() {
            let hit = list["data"].as_array().and_then(|a| {
                a.iter().find(|m| {
                    let id = m["id"].as_str().unwrap_or("");
                    id == want || id == bare
                })
            });
            if let Some(n) = hit.and_then(|m| {
                m["loaded_context_length"].as_u64().or(m["context_length"].as_u64())
            }) {
                return Some(n as usize);
            }
        }
    }
    // llama.cpp-based servers report the context they run with at /props.
    let resp = auth(client.get(format!("{root}/props"))).timeout(std::time::Duration::from_secs(2)).send().ok()?;
    let v: Value = resp.json().ok()?;
    v["default_generation_settings"]["n_ctx"].as_u64().or(v["n_ctx"].as_u64()).map(|n| n as usize)
}

/// Project instruction files to fold into the system prompt, in order.
/// Mirrors the convention used by opencode / Claude Code (AGENTS.md, CLAUDE.md).
const RULES_FILES: [&str; 3] = ["AGENTS.md", ".mini-agent/rules.md", "CLAUDE.md"];

/// Read any project rules files present in the current directory.
/// Returns the concatenated text (empty if none), plus the names that loaded.
fn load_rules() -> (String, Vec<String>) {
    let mut text = String::new();
    let mut loaded = Vec::new();
    for name in RULES_FILES {
        if let Ok(content) = std::fs::read_to_string(name) {
            if !content.trim().is_empty() {
                text.push_str(&format!("\n\n# Project rules ({name})\n{}", content.trim()));
                loaded.push(name.to_string());
            }
        }
    }
    (text, loaded)
}

/// Read `key: value` from a leading `--- ... ---` YAML frontmatter block, if any.
fn frontmatter(content: &str, key: &str) -> Option<String> {
    let t = content.trim_start();
    let body = t.strip_prefix("---")?;
    let end = body.find("\n---")?;
    for line in body[..end].lines() {
        if let Some(rest) = line.trim().strip_prefix(&format!("{key}:")) {
            return Some(rest.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// Directories scanned for skills (*.md): project `.mini-agent/skills`, then global.
fn skill_dirs() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from(".mini-agent/skills")];
    if let Ok(home) = std::env::var("HOME") {
        v.push(Path::new(&home).join(".config/mini-agent/skills"));
    }
    v
}

/// Build a short catalog of available skills for the system prompt. Each skill is
/// a `.md` file; name/description come from `name:`/`description:` frontmatter (or
/// filename / first line). Full instructions are loaded on demand via read_file —
/// progressive disclosure, so the prompt stays small. Returns (catalog, count).
fn load_skills() -> (String, usize) {
    let mut lines = Vec::new();
    for dir in skill_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let content = std::fs::read_to_string(&path).unwrap_or_default();
            let name = frontmatter(&content, "name").unwrap_or_else(|| {
                path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
            });
            let desc = frontmatter(&content, "description")
                .or_else(|| {
                    content
                        .lines()
                        .find(|l| !l.trim().is_empty() && !l.starts_with("---"))
                        .map(|s| s.trim_start_matches('#').trim().to_string())
                })
                .unwrap_or_default();
            lines.push(format!("- {name}: {desc}  (read_file \"{}\")", path.display()));
        }
    }
    if lines.is_empty() {
        return (String::new(), 0);
    }
    let n = lines.len();
    let catalog = format!(
        "\n\n# Available skills\nWhen a task matches a skill, read_file its path to load \
the full instructions, then follow them.\n{}",
        lines.join("\n")
    );
    (catalog, n)
}

fn system_prompt(rules: &str) -> Value {
    let base = "You are a coding assistant in a terminal, working in the user's current \
directory through tools. Prefer small targeted edits; read a file before overwriting it; be \
brief; stop when done. Your context is small: find code with grep/glob, then read_file only the \
lines you need (offset/limit). read_file lines start with \"N| \" (not file content): never put \
that in edit_file; cite code as file:line. Use spawn_agent (several in ONE reply run in \
parallel) when a task needs reading more than ~3 files or a command prints long output (ask \
for the errors with file:line); sub-agents only read, you make the edits, and each task must \
be self-contained. Write files over ~150 lines in parts (write_file, then append=true), never \
in one huge call or heredoc. run_bash waits for exit: run servers/watchers with \
background=true, check them (curl, job output), and stop them (job stop) when done unless the \
user wants them running. End with a short report: what you did, what is still running (job \
id/port), what is left.";
    json!({
        "role": "system",
        "content": format!("{base}{}{rules}", env_block()),
    })
}

fn tools() -> Value {
    json!([
        {"type":"function","function":{
            "name":"read_file",
            "description":"Read a text file; lines are numbered \"N| \". Big files come in parts: use offset/limit.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"},
                "offset":{"type":"integer","description":"first line (1-based)"},
                "limit":{"type":"integer","description":"max lines"}},
                "required":["path"]}}},
        {"type":"function","function":{
            "name":"write_file",
            "description":"Create or overwrite a file (inside cwd only). Big file: first call plain, then append=true per part.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"},
                "content":{"type":"string"},
                "append":{"type":"boolean","description":"add to the end; end each part with a newline"}},
                "required":["path","content"]}}},
        {"type":"function","function":{
            "name":"edit_file",
            "description":"Replace an exact snippet in a file (prefer over write_file). 'old' must match once unless replace_all.",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"},
                "old":{"type":"string"},
                "new":{"type":"string"},
                "replace_all":{"type":"boolean"}},
                "required":["path","old","new"]}}},
        {"type":"function","function":{
            "name":"list_dir",
            "description":"List a directory (default .).",
            "parameters":{"type":"object","properties":{
                "path":{"type":"string"}}}}},
        {"type":"function","function":{
            "name":"grep",
            "description":"Regex search (ripgrep) returning file:line:text, capped. Use instead of shell grep.",
            "parameters":{"type":"object","properties":{
                "pattern":{"type":"string"},
                "path":{"type":"string","description":"default ."},
                "glob":{"type":"string","description":"e.g. *.rs"},
                "ignore_case":{"type":"boolean"}},
                "required":["pattern"]}}},
        {"type":"function","function":{
            "name":"glob",
            "description":"Find files by name pattern, e.g. **/*.py.",
            "parameters":{"type":"object","properties":{
                "pattern":{"type":"string"},
                "path":{"type":"string"}},
                "required":["pattern"]}}},
        {"type":"function","function":{
            "name":"run_bash",
            "description":"Run a shell command in cwd and wait; returns output and exit code. A timeout stops it. Servers/watchers need background=true.",
            "parameters":{"type":"object","properties":{
                "command":{"type":"string"},
                "timeout":{"type":"integer","description":"seconds (default 120, max 600)"},
                "background":{"type":"boolean","description":"return after ~3s with a job id; then use job"}},
                "required":["command"]}}},
        {"type":"function","function":{
            "name":"job",
            "description":"Background jobs: list, output (tail of log), stop.",
            "parameters":{"type":"object","properties":{
                "action":{"type":"string","enum":["list","output","stop"]},
                "id":{"type":"integer"},
                "lines":{"type":"integer","description":"output: last N lines (default 40)"}},
                "required":["action"]}}}
    ])
}

/// Tool kinds approved for the rest of this session (answered "a", or set via
/// the config's `auto_approve`). Checked before prompting. Shared by all threads.
static ALWAYS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Held by whoever writes to the terminal while sub-agents run: the status lines
/// being redrawn, or an approval question (so they never overlap).
static TERM: Mutex<()> = Mutex::new(());

/// Pre-approve a tool kind for the whole session (used by config `auto_approve`).
fn always_approve(kind: &str) {
    if let Ok(mut set) = ALWAYS.lock() {
        set.push(kind.to_string());
    }
}

/// Ask the user to approve an action of a given `kind`. Returns true to proceed.
/// `yolo` approves everything; answering `a` approves this `kind` for the session.
/// From a sub-agent, the question names it and waits its turn for the terminal.
fn approve(kind: &str, msg: &str, yolo: bool) -> bool {
    let approved = |k: &str| ALWAYS.lock().is_ok_and(|s| s.iter().any(|x| x == k));
    if yolo || approved(kind) {
        return true;
    }
    let _term = TERM.lock();
    if approved(kind) {
        return true; // another sub-agent got "a" for this kind while we waited
    }
    let who = if quiet() { format!("[sub-agent {}] ", SLOT.with(|s| s.get()) + 1) } else { String::new() };
    print!("\x1b[33m? {who}{msg} [y/N/a=always] \x1b[0m");
    io::stdout().flush().ok();
    let line = read_answer();
    STATUS_DRAWN.store(0, Ordering::SeqCst); // status lines start again below this
    let Some(line) = line else { return false };
    match line.trim() {
        "a" | "A" | "always" => {
            always_approve(kind);
            true
        }
        "y" | "Y" | "yes" | "YES" => true,
        _ => false,
    }
}

/// Lexically normalize a path (resolve `.` and `..` without touching the disk).
fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve a write target and ensure it stays inside the working directory.
/// Rejects absolute paths and `..` escapes so a tool call can't write anywhere.
fn safe_write_path(path: &str) -> anyhow::Result<PathBuf> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    let raw = Path::new(path);
    let joined = if raw.is_absolute() { raw.to_path_buf() } else { cwd.join(raw) };
    let norm = normalize(&joined);
    if norm.starts_with(&cwd) {
        Ok(norm)
    } else {
        anyhow::bail!("path '{path}' is outside the working directory")
    }
}

// ---------- Shell: commands with a timeout, and background jobs ----------
//
// Output goes to a log file, not a pipe: a pipe stays open while any process
// holding it lives, so `server &` would make us wait forever. Each command runs
// in its own process group, which lets us stop it together with everything it
// started, and keeps Ctrl-C at the terminal for us (we decide what to stop).

const BASH_TIMEOUT: u64 = 120;
const BASH_TIMEOUT_MAX: u64 = 600;
/// How long a background job gets to print its first lines before we report.
const JOB_STARTUP: Duration = Duration::from_secs(3);

/// Per-run folder for command logs (removed on exit).
fn log_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mini-agent-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Start `bash -lc cmd` in its own process group, stdin empty, output to `log`.
fn spawn_shell(cmd: &str, log: &Path) -> io::Result<Child> {
    let out = std::fs::File::create(log)?;
    let err = out.try_clone()?;
    Command::new("bash")
        .arg("-lc")
        .arg(cmd)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .env("PYTHONUNBUFFERED", "1") // so Python servers show their output right away
        .process_group(0)
        .spawn()
}

/// Is any process of this group still alive?
fn group_alive(pgid: i32) -> bool {
    unsafe { libc::kill(-pgid, 0) == 0 }
}

/// Stop a whole process group: SIGTERM, up to 2s to exit, then SIGKILL.
fn kill_group(pgid: i32) {
    unsafe { libc::kill(-pgid, libc::SIGTERM) };
    let end = Instant::now() + Duration::from_secs(2);
    while group_alive(pgid) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    if group_alive(pgid) {
        unsafe { libc::kill(-pgid, libc::SIGKILL) };
    }
}

/// The last `n` lines of a log (reads at most its last 64 KB).
fn log_tail(path: &Path, n: usize) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Run a command and wait for it, at most `timeout` seconds; Ctrl-C stops it.
/// While it runs, one dim line shows the elapsed time and its latest output.
fn run_foreground(cmd: &str, timeout: u64) -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    let log = log_dir().join(format!("cmd-{}.log", N.fetch_add(1, Ordering::SeqCst)));
    let mut child = match spawn_shell(cmd, &log) {
        Ok(c) => c,
        Err(e) => return format!("ERROR running command: {e}"),
    };
    let pgid = child.id() as i32;
    let start = Instant::now();
    let width = crossterm::terminal::size().map_or(80, |(w, _)| w as usize).max(30);
    let mut last_draw = Instant::now();
    // Ok(exit code), or Err(why it was stopped).
    let outcome = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break Ok(status.code().unwrap_or(-1));
        }
        if cancelled() {
            kill_group(pgid);
            break Err("stopped: the user stopped it (Esc Esc / Ctrl-C)".to_string());
        }
        if start.elapsed() >= Duration::from_secs(timeout) {
            kill_group(pgid);
            break Err(format!(
                "stopped: still running after {timeout}s. If it is a server or watcher, start \
it with background=true; if it just needs longer, pass a bigger timeout (max {BASH_TIMEOUT_MAX})"
            ));
        }
        if start.elapsed() > Duration::from_secs(1) && last_draw.elapsed() > Duration::from_millis(300) {
            let latest = log_tail(&log, 1);
            let line = format!("⏳ {}s · {latest}", start.elapsed().as_secs());
            let line: String = line.chars().take(width - 1).collect();
            err!("\r\x1b[2K\x1b[2m{line}\x1b[0m");
            last_draw = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = child.wait();
    err!("\r\x1b[2K");
    let secs = start.elapsed().as_secs_f32();
    // Anything the command left running in the background (`server &`) has no
    // owner once we return: stop it, and say so.
    let leftovers = outcome.is_ok() && group_alive(pgid);
    if leftovers {
        kill_group(pgid);
    }
    let mut out = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&log);
    match &outcome {
        Ok(code) => {
            out.push_str(&format!("\n[exit {code}]"));
            errln!("\x1b[2m  ↳ exit {code} · {secs:.1}s\x1b[0m");
        }
        Err(why) => {
            out.push_str(&format!("\n[{why}]"));
            errln!("\x1b[33m  ↳ đã dừng sau {secs:.0}s ({})\x1b[0m",
                if why.contains("user stopped") { "bạn dừng" } else { "hết thời gian" });
        }
    }
    if leftovers {
        out.push_str(
            "\n[note: processes this command left running in the background were stopped; \
use run_bash background=true to keep a server running]",
        );
    }
    out
}

/// A command started with background=true.
struct Job {
    id: usize,
    cmd: String,
    child: Child,
    log: PathBuf,
    started: Instant,
    /// Exit code once it has ended (or "stopped" if we stopped it).
    ended: Option<String>,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// Remember a job's process group for the SIGHUP/SIGTERM handler.
fn track_pgid(pgid: i32, on: bool) {
    let (from, to) = if on { (0, pgid) } else { (pgid, 0) };
    for slot in &JOB_PGIDS {
        if slot.compare_exchange(from, to, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            return;
        }
    }
}

/// Update `ended` for jobs that exited on their own.
fn refresh_jobs(jobs: &mut [Job]) {
    for j in jobs.iter_mut().filter(|j| j.ended.is_none()) {
        let pgid = j.child.id() as i32;
        // bash may have exited while what it started (`x &`) still runs.
        if let Ok(Some(status)) = j.child.try_wait() {
            if !group_alive(pgid) {
                j.ended = Some(format!("exit {}", status.code().unwrap_or(-1)));
                track_pgid(pgid, false);
            }
        }
    }
}

fn fmt_age(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 { format!("{s}s") } else { format!("{}m{:02}s", s / 60, s % 60) }
}

/// Start a background job; return after JOB_STARTUP (or as soon as it exits)
/// with its first output, so a crash on startup is seen right away.
fn start_job(cmd: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let log = log_dir().join(format!("job-{id}.log"));
    let mut child = match spawn_shell(cmd, &log) {
        Ok(c) => c,
        Err(e) => return format!("ERROR starting command: {e}"),
    };
    let pgid = child.id() as i32;
    track_pgid(pgid, true);
    let start = Instant::now();
    let mut exited = None;
    while start.elapsed() < JOB_STARTUP && !cancelled() {
        if let Ok(Some(status)) = child.try_wait() {
            exited = Some(status.code().unwrap_or(-1));
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let first = log_tail(&log, 30);
    if let Some(code) = exited {
        // Ended already (failed to start, or wasn't a long-running command).
        let leftovers = group_alive(pgid);
        if !leftovers {
            track_pgid(pgid, false);
            let _ = std::fs::remove_file(&log);
            errln!("\x1b[33m  ↳ kết thúc ngay (exit {code})\x1b[0m");
            return format!("{first}\n[exited during startup: exit {code}; not running]");
        }
        // bash exited but left its children running (e.g. `x &`): keep as a job.
    }
    errln!("\x1b[2m  ↳ job {id} chạy nền (pid {pgid}) · /jobs để xem\x1b[0m");
    let job = Job { id, cmd: cmd.into(), child, log, started: start, ended: None };
    if let Ok(mut jobs) = JOBS.lock() {
        jobs.push(job);
    }
    format!(
        "Started background job {id} (pid {pgid}). Output so far:\n{first}\n[job {id} is \
running; job action=output id={id} reads more, job action=stop id={id} stops it]"
    )
}

fn list_jobs() -> String {
    let Ok(mut jobs) = JOBS.lock() else { return "ERROR: job list unavailable".into() };
    refresh_jobs(&mut jobs);
    if jobs.is_empty() {
        return "No background jobs.".into();
    }
    jobs.iter()
        .map(|j| {
            let state = j.ended.clone().unwrap_or_else(|| "running".into());
            format!("{} · {state} · {} · {}", j.id, fmt_age(j.started.elapsed()), j.cmd)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn job_output(id: usize, lines: usize) -> String {
    let Ok(mut jobs) = JOBS.lock() else { return "ERROR: job list unavailable".into() };
    refresh_jobs(&mut jobs);
    match jobs.iter().find(|j| j.id == id) {
        Some(j) => {
            let state = j.ended.clone().unwrap_or_else(|| "running".into());
            format!("{}\n[job {id}: {state}, last {lines} lines]", log_tail(&j.log, lines))
        }
        None => format!("ERROR: no job {id}. Jobs:\n{}", list_jobs_locked(&jobs)),
    }
}

fn list_jobs_locked(jobs: &[Job]) -> String {
    jobs.iter().map(|j| format!("{} · {}", j.id, j.cmd)).collect::<Vec<_>>().join("\n")
}

/// Stop one job (its whole process group) and drop it from the list.
fn stop_job(id: usize) -> String {
    let Ok(mut jobs) = JOBS.lock() else { return "ERROR: job list unavailable".into() };
    let Some(pos) = jobs.iter().position(|j| j.id == id) else {
        return format!("ERROR: no job {id}. Jobs:\n{}", list_jobs_locked(&jobs));
    };
    let mut j = jobs.remove(pos);
    let pgid = j.child.id() as i32;
    kill_group(pgid);
    let _ = j.child.wait();
    track_pgid(pgid, false);
    let tail = log_tail(&j.log, 10);
    let _ = std::fs::remove_file(&j.log);
    errln!("\x1b[2m  ↳ đã dừng job {id} ({})\x1b[0m", j.cmd);
    format!("Stopped job {id} ({}). Last output:\n{tail}", j.cmd)
}

/// On exit: stop every background job (printing what was stopped), remove logs.
fn stop_all_jobs() {
    let ids: Vec<usize> = JOBS.lock().map(|j| j.iter().map(|j| j.id).collect()).unwrap_or_default();
    for id in ids {
        stop_job(id);
    }
    let _ = std::fs::remove_dir_all(log_dir());
}

/// Runs stop_all_jobs when main returns, however it returns.
struct JobsGuard;

impl Drop for JobsGuard {
    fn drop(&mut self) {
        stop_all_jobs();
    }
}

fn exec_tool(name: &str, args: &Value, yolo: bool, cap: usize) -> String {
    match name {
        "read_file" => {
            let path = args["path"].as_str().unwrap_or_default();
            let offset = args["offset"].as_u64().unwrap_or(1) as usize;
            let limit = args["limit"].as_u64().map_or(usize::MAX, |n| n as usize);
            read_file_part(path, offset, limit, cap)
        }
        "write_file" => {
            let path = args["path"].as_str().unwrap_or_default();
            let content = args["content"].as_str().unwrap_or_default();
            let append = args["append"].as_bool().unwrap_or(false);
            let safe = match safe_write_path(path) {
                Ok(p) => p,
                Err(e) => return format!("ERROR: {e}"),
            };
            let verb = if append { "Append" } else { "Write" };
            let ask = format!("{verb} {} bytes to {path}?", content.len());
            if !approve("write_file", &ask, yolo) {
                return "User declined the write.".into();
            }
            // Create missing parent dirs (still inside cwd: `safe` was checked above),
            // so a big file isn't generated twice just because its folder didn't exist.
            if let Some(dir) = safe.parent() {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    return format!("ERROR creating {}: {e}", dir.display());
                }
            }
            // append=true lets a big file be written in parts, each fitting in one reply.
            let res = if append {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&safe)
                    .and_then(|mut f| f.write_all(content.as_bytes()))
            } else {
                std::fs::write(&safe, content)
            };
            match res {
                Ok(()) => {
                    let done = if append { "Appended" } else { "Wrote" };
                    format!("{done} {} bytes to {path}", content.len())
                }
                Err(e) => format!("ERROR writing {path}: {e}"),
            }
        }
        "edit_file" => {
            let path = args["path"].as_str().unwrap_or_default();
            let mut old = args["old"].as_str().unwrap_or_default().to_string();
            let mut new = args["new"].as_str().unwrap_or_default().to_string();
            let replace_all = args["replace_all"].as_bool().unwrap_or(false);
            if old.is_empty() {
                return "ERROR: 'old' must not be empty".into();
            }
            let safe = match safe_write_path(path) {
                Ok(p) => p,
                Err(e) => return format!("ERROR: {e}"),
            };
            let content = match std::fs::read_to_string(&safe) {
                Ok(c) => c,
                Err(e) => return format!("ERROR reading {path}: {e}"),
            };
            let mut count = content.matches(old.as_str()).count();
            let mut note = "";
            let mut fuzzy: Option<String> = None;
            if count == 0 {
                // 1) the model copied read_file's "  42| " prefixes
                if let Some(o) = strip_line_numbers(&old) {
                    if content.matches(o.as_str()).count() > 0 {
                        old = o;
                        new = strip_line_numbers(&new).unwrap_or(new);
                        count = content.matches(old.as_str()).count();
                        note = ", line-number prefixes ignored";
                    }
                }
            }
            if count == 0 {
                // 2) same lines, different indentation / trailing spaces
                if let Some(u) = fuzzy_replace(&content, &old, &new) {
                    fuzzy = Some(u);
                    count = 1;
                    note = ", matched ignoring whitespace differences";
                }
            }
            if count == 0 {
                return format!("ERROR: 'old' text not found in {path}.{}", nearest_hint(&content, &old));
            }
            if count > 1 && !replace_all {
                return format!(
                    "ERROR: 'old' appears {count} times in {path}; make it unique or set replace_all"
                );
            }
            if !approve("edit_file", &format!("Edit {path} ({count} replacement)?"), yolo) {
                return "User declined the edit.".into();
            }
            let updated = match fuzzy {
                Some(u) => u,
                None if replace_all => content.replace(old.as_str(), &new),
                None => content.replacen(old.as_str(), &new, 1),
            };
            match std::fs::write(&safe, updated) {
                Ok(()) => format!("Edited {path} ({count} replacement{note})"),
                Err(e) => format!("ERROR writing {path}: {e}"),
            }
        }
        "grep" | "glob" => search_tool(name, args),
        "list_dir" => {
            let path = args["path"].as_str().unwrap_or(".");
            match std::fs::read_dir(path) {
                Ok(rd) => {
                    let mut out = String::new();
                    for e in rd.flatten() {
                        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                        out.push_str(&e.file_name().to_string_lossy());
                        out.push_str(if is_dir { "/\n" } else { "\n" });
                    }
                    if out.is_empty() { "(empty)".into() } else { out }
                }
                Err(e) => format!("ERROR listing {path}: {e}"),
            }
        }
        "run_bash" => {
            let cmd = args["command"].as_str().unwrap_or_default();
            if cmd.trim().is_empty() {
                return "ERROR: 'command' is missing or empty; nothing was run.".into();
            }
            let background = args["background"].as_bool().unwrap_or(false);
            let how = if background { "Run in background" } else { "Run" };
            if !approve("run_bash", &format!("{how}: {cmd}"), yolo) {
                return "User declined the command.".into();
            }
            if background {
                start_job(cmd)
            } else {
                let timeout = args["timeout"].as_u64().unwrap_or(BASH_TIMEOUT).clamp(1, BASH_TIMEOUT_MAX);
                run_foreground(cmd, timeout)
            }
        }
        "job" => {
            let id = args["id"].as_u64().unwrap_or(0) as usize;
            match args["action"].as_str().unwrap_or("list") {
                "output" => job_output(id, args["lines"].as_u64().unwrap_or(40) as usize),
                "stop" => stop_job(id),
                _ => list_jobs(),
            }
        }
        other => format!("Unknown tool: {other}"),
    }
}

fn compact(args: &Value) -> String {
    let s = args.to_string();
    let short: String = s.chars().take(100).collect();
    if short.len() < s.len() { format!("{short}…") } else { short }
}

/// Standard base64 (with padding). Hand-rolled to avoid an extra dependency.
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Longest side an image is sent at. Measured on qwen4 in LM Studio: a 2880×1800
/// Retina screenshot costs ~4k tokens (half an 8k context), 1440×900 ~1.3k.
const IMAGE_MAX_SIDE: u32 = 1280;

/// A PNG copy of a big image, shrunk with macOS `sips` so its longest side is
/// IMAGE_MAX_SIDE. None if it's small enough already or `sips` isn't available
/// (other systems): then the image is sent as it is.
fn shrink_image(path: &str) -> Option<Vec<u8>> {
    let info = Command::new("sips").args(["-g", "pixelWidth", "-g", "pixelHeight", path]).output().ok()?;
    let info = String::from_utf8_lossy(&info.stdout);
    let dim = |key: &str| {
        info.lines().find_map(|l| l.trim().strip_prefix(key)?.trim().parse::<u32>().ok())
    };
    let (w, h) = (dim("pixelWidth:")?, dim("pixelHeight:")?);
    if w.max(h) <= IMAGE_MAX_SIDE {
        return None;
    }
    let tmp = std::env::temp_dir().join(format!("mini-agent-{}.png", std::process::id()));
    let side = IMAGE_MAX_SIDE.to_string();
    let ok = Command::new("sips")
        .args(["-Z", &side, "-s", "format", "png", path, "--out"])
        .arg(&tmp)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let bytes = if ok { std::fs::read(&tmp).ok() } else { None };
    let _ = std::fs::remove_file(&tmp);
    if bytes.is_some() {
        eprintln!("\x1b[2m[ảnh {w}×{h} → thu nhỏ còn cạnh dài {side}px cho đỡ tốn context]\x1b[0m");
    }
    bytes
}

/// Read an image file and encode it as a `data:` URL for the OpenAI image_url field.
fn image_data_url(path: &str) -> anyhow::Result<String> {
    if let Some(png) = shrink_image(path) {
        return Ok(format!("data:image/png;base64,{}", base64_encode(&png)));
    }
    let bytes = std::fs::read(path)?;
    let mime = match Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    };
    Ok(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

/// Build a user message. With images, uses the multimodal content-array form.
fn user_message(text: &str, images: &[String]) -> anyhow::Result<Value> {
    if images.is_empty() {
        return Ok(json!({"role": "user", "content": text}));
    }
    let mut parts = vec![json!({"type": "text", "text": text})];
    for path in images {
        let url = image_data_url(path)?;
        parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
    }
    Ok(json!({"role": "user", "content": parts}))
}

/// Extract plain text from a message's content, whether a string or a
/// multimodal parts array (used when flattening for the `simple` provider).
fn content_text(m: &Value) -> String {
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

/// Index of the `}` that closes the `{` at `start`, respecting JSON strings.
fn match_brace(s: &str, start: usize) -> Option<usize> {
    let b = s.as_bytes();
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for i in start..b.len() {
        let c = b[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else {
            match c {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Fallback for weak local models that print tool calls as text instead of
/// returning native `tool_calls`: scan content for `{"name": ..., "arguments": ...}`
/// objects whose name is a known tool. Structural chars are ASCII, so byte
/// indexing into UTF-8 content is safe here.
fn extract_text_tool_calls(content: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(end) = match_brace(content, i) {
                if let Ok(v) = serde_json::from_str::<Value>(&content[i..=end]) {
                    if let Some(name) = v["name"].as_str() {
                        if TOOL_NAMES.contains(&name) {
                            let args = v.get("arguments").cloned().unwrap_or_else(|| json!({}));
                            out.push((name.to_string(), args));
                            i = end + 1;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Turn a failed HTTP response into a readable error. A bare HTML error page
/// (what LM Studio sends on a 500) says nothing useful, so point at its log.
fn api_error(resp: reqwest::blocking::Response) -> anyhow::Error {
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    if text.trim_start().starts_with('<') {
        anyhow::anyhow!(
            "API error {status} (server returned an HTML error page; the real cause is in the \
server log — LM Studio: Developer → Logs)"
        )
    } else {
        anyhow::anyhow!("API error {status}: {}", text.trim())
    }
}

/// Errors worth retrying: gateway/overload statuses and dropped connections.
/// (Not a bare 500 HTML page: that is LM Studio choking on the history; retrying won't help.)
fn is_transient(e: &anyhow::Error) -> bool {
    let m = e.to_string();
    ["API error 429", "API error 502", "API error 503", "API error 504", "error sending request",
     "connection closed", "connection reset"].iter().any(|k| m.contains(k))
}

/// One tool call assembled from streamed deltas (fields arrive piecemeal).
#[derive(Default)]
struct ToolCallAcc {
    id: String,
    name: String,
    arguments: String,
}

/// POST `body` and wait for the response, but stop waiting as soon as the user
/// presses Ctrl-C. With a long history the server can read the prompt for a
/// minute before it answers anything; the request waits on a helper thread
/// meanwhile, and if we give up, its connection is dropped (the server stops too).
fn post_cancellable(
    client: &reqwest::blocking::Client,
    url: &str,
    body: &Value,
) -> anyhow::Result<reqwest::blocking::Response> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    let (tx, rx) = channel();
    let request = auth(client.post(url)).json(body);
    std::thread::spawn(move || {
        let _ = tx.send(request.send());
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => return Ok(result?),
            Err(RecvTimeoutError::Timeout) if cancelled() => anyhow::bail!("cancelled"),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => anyhow::bail!("request thread ended"),
        }
    }
}

/// Stream a single completion: print text as it arrives, accumulate any
/// tool_calls, and return the assembled assistant message.
/// A reasoning model's thinking (`reasoning_content`, or `reasoning` on some
/// backends) is printed dim when `show_thinking`, else shown as one "thinking…"
/// line that is erased when the answer starts. It is never kept in the history.
fn stream_completion(
    client: &reqwest::blocking::Client,
    url: &str,
    body: &Value,
    show_thinking: bool,
) -> anyhow::Result<(Value, Option<u64>, bool)> {
    let t0 = Instant::now();
    let mut t_first: Option<Instant> = None;
    let mut completion_tokens = 0usize;
    let resp = match post_cancellable(client, url, body) {
        Ok(r) => r,
        Err(_) if cancelled() => {
            take_cancel();
            outln!("\x1b[33m⏹ đã dừng lượt trả lời\x1b[0m");
            return Ok((json!({"role": "assistant", "content": "[đã huỷ]"}), None, false));
        }
        Err(e) => return Err(e),
    };
    if !resp.status().is_success() {
        return Err(api_error(resp));
    }

    let mut content = String::new();
    let mut calls: Vec<ToolCallAcc> = Vec::new();
    let mut printed = false;
    let mut prompt_tokens = None; // real count, from the final `usage` chunk
    let mut thinking = false; // currently inside a block of thinking output
    let mut truncated = false; // reply stopped because it ran out of room
    // Leave a thinking block: newline after the dim text, or erase the indicator.
    let end_thinking = |thinking: &mut bool| {
        if *thinking {
            out!("{}", if show_thinking { "\x1b[0m\n" } else { "\r\x1b[K" });
            out!("\x1b[32m");
            *thinking = false;
        }
    };

    out!("\x1b[32m"); // green for streamed model text
    let reader = io::BufReader::new(resp);
    for line in reader.lines() {
        if cancelled() {
            break; // Ctrl-C: stop reading, keep whatever was printed so far
        }
        let line = line?;
        // SSE data lines; tolerate "data:" with or without a space.
        let data = match line
            .strip_prefix("data: ")
            .or_else(|| line.strip_prefix("data:"))
        {
            Some(d) => d.trim(),
            None => continue,
        };
        if data == "[DONE]" {
            break;
        }
        let chunk: Value = match serde_json::from_str(data) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some(pt) = chunk["usage"]["prompt_tokens"].as_u64() {
            prompt_tokens = Some(pt);
        }
        if let Some(ct) = chunk["usage"]["completion_tokens"].as_u64() {
            completion_tokens = ct as usize;
        }
        if t_first.is_none() && chunk["choices"][0]["delta"].as_object().is_some_and(|d| {
            d.values().any(|v| v.as_str().is_some_and(|x| !x.is_empty()) || v.is_array())
        }) {
            t_first = Some(Instant::now());
        }
        if chunk["choices"][0]["finish_reason"] == "length" {
            truncated = true;
        }
        let delta = &chunk["choices"][0]["delta"];

        let reasoning = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str());
        if let Some(r) = reasoning.filter(|r| !r.is_empty()) {
            if !thinking {
                thinking = true;
                out!("\x1b[0m\x1b[2m💭 {}", if show_thinking { "" } else { "đang nghĩ…" });
            }
            if show_thinking {
                out!("{r}");
            }
            io::stdout().flush().ok();
        }

        if let Some(c) = delta["content"].as_str() {
            if !c.is_empty() {
                end_thinking(&mut thinking);
                out!("{c}");
                io::stdout().flush().ok();
                content.push_str(c);
                printed = true;
            }
        }

        if let Some(tcs) = delta["tool_calls"].as_array() {
            end_thinking(&mut thinking);
            for tc in tcs {
                let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                while calls.len() <= idx {
                    calls.push(ToolCallAcc::default());
                }
                let acc = &mut calls[idx];
                if let Some(id) = tc["id"].as_str() {
                    acc.id.push_str(id);
                }
                if let Some(name) = tc["function"]["name"].as_str() {
                    acc.name.push_str(name);
                }
                if let Some(args) = tc["function"]["arguments"].as_str() {
                    acc.arguments.push_str(args);
                }
            }
        }
    }
    ST_REQ.fetch_add(1, Ordering::Relaxed);
    ST_PROMPT.fetch_add(prompt_tokens.unwrap_or(0) as usize, Ordering::Relaxed);
    ST_COMPL.fetch_add(completion_tokens, Ordering::Relaxed);
    let tf = t_first.unwrap_or_else(Instant::now);
    ST_TTFT_MS.fetch_add(tf.duration_since(t0).as_millis() as usize, Ordering::Relaxed);
    ST_GEN_MS.fetch_add(tf.elapsed().as_millis() as usize, Ordering::Relaxed);
    end_thinking(&mut thinking); // stream ended (or was cancelled) mid-thought
    out!("\x1b[0m");
    if take_cancel() {
        // Drop any half-built tool call (incomplete JSON) and end the turn on the
        // partial text. Ensure content is non-empty so the message stays valid.
        calls.clear();
        if content.is_empty() {
            content.push_str("[đã huỷ]");
        }
        outln!("\n\x1b[33m⏹ đã dừng lượt trả lời\x1b[0m");
    } else if printed {
        outln!();
    }
    io::stdout().flush().ok();

    // Reassemble into a standard (non-streamed) assistant message.
    let mut msg = json!({
        "role": "assistant",
        "content": if content.is_empty() { Value::Null } else { json!(content) }
    });
    if !calls.is_empty() {
        let arr: Vec<Value> = calls
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "type": "function",
                    "function": {"name": t.name, "arguments": t.arguments}
                })
            })
            .collect();
        msg["tool_calls"] = json!(arr);
    }
    Ok((msg, prompt_tokens, truncated))
}

/// Extra system text for the `simple` provider: it has no native tool API, so
/// we teach the model to emit tool calls as JSON that the fallback parser reads.
fn simple_tool_guide() -> &'static str {
    "You have NO native tool API. To call a tool, output ONE JSON object alone, nothing else:\n\
{\"name\": \"<tool>\", \"arguments\": { ... }}\n\
Available tools:\n\
- read_file   {\"path\": string}\n\
- write_file  {\"path\": string, \"content\": string}\n\
- list_dir    {\"path\": string}\n\
- run_bash    {\"command\": string}\n\
Emit only the JSON when calling a tool (no prose around it). The result is appended \
and you continue. When the task is done, reply in plain prose with no JSON."
}

/// Flatten the message history into (system_prompt, input) for the `simple` API,
/// which takes a single string instead of a messages array.
fn render_for_simple(messages: &[Value]) -> (String, String) {
    let base = messages
        .first()
        .and_then(|m| m["content"].as_str())
        .unwrap_or("");
    let system = format!("{base}\n\n{}", simple_tool_guide());

    let mut input = String::new();
    for m in messages.iter().skip(1) {
        match m["role"].as_str().unwrap_or("") {
            "user" => {
                input.push_str("User: ");
                input.push_str(&content_text(m));
            }
            "assistant" => {
                if let Some(c) = m["content"].as_str() {
                    input.push_str("Assistant: ");
                    input.push_str(c);
                } else if let Some(tcs) = m["tool_calls"].as_array() {
                    input.push_str("Assistant (tool call): ");
                    input.push_str(&serde_json::to_string(tcs).unwrap_or_default());
                }
            }
            "tool" => {
                input.push_str("Tool result: ");
                input.push_str(m["content"].as_str().unwrap_or(""));
            }
            _ => {}
        }
        input.push_str("\n\n");
    }
    input.push_str("Assistant:");
    (system, input)
}

/// Collect the text from a `responses`-style `output[]` array (skips reasoning).
fn parse_responses_output(v: &Value) -> String {
    let mut out = String::new();
    if let Some(arr) = v["output"].as_array() {
        for item in arr {
            if item["type"] == "message" {
                if let Some(c) = item["content"].as_str() {
                    out.push_str(c);
                }
            }
        }
    }
    out
}

/// One completion from the `simple` provider (non-streaming).
fn simple_completion(
    client: &reqwest::blocking::Client,
    url: &str,
    model: &str,
    messages: &[Value],
) -> anyhow::Result<Value> {
    let (system_prompt, input) = render_for_simple(messages);
    let body = json!({"model": model, "system_prompt": system_prompt, "input": input});
    let resp = auth(client.post(url)).json(&body).send()?;
    if !resp.status().is_success() {
        return Err(api_error(resp));
    }
    let v: Value = resp.json()?;
    let text = parse_responses_output(&v);
    // Only print prose; if the text is just a tool-call JSON, run_turn's fallback
    // handles it and the ⚙ line shows what ran, so don't dump the raw JSON.
    let is_tool_call = !extract_text_tool_calls(&text).is_empty();
    if !is_tool_call && !text.trim().is_empty() {
        println!("\x1b[32m{text}\x1b[0m");
    }
    Ok(json!({
        "role": "assistant",
        "content": if text.is_empty() { Value::Null } else { json!(text) }
    }))
}

// ---------------------------------------------------------------------------
// MCP (Model Context Protocol) client — JSON-RPC 2.0 over stdio or Streamable HTTP.
// ---------------------------------------------------------------------------

/// How we talk to one MCP server.
enum Transport {
    /// A subprocess: newline-delimited JSON-RPC on its stdin/stdout.
    Stdio {
        child: Child,
        stdin: ChildStdin,
        stdout: io::BufReader<ChildStdout>,
    },
    /// A remote endpoint: POST JSON-RPC, reply as JSON or an SSE stream.
    Http {
        client: reqwest::blocking::Client,
        url: String,
        headers: Vec<(String, String)>,
        session: Option<String>, // Mcp-Session-Id, set by the server on initialize
    },
}

struct McpServer {
    name: String,
    transport: Transport,
    next_id: i64,
    tools: Vec<Value>, // raw tool defs from tools/list
}

impl Drop for McpServer {
    fn drop(&mut self) {
        if let Transport::Stdio { child, .. } = &mut self.transport {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Find the JSON-RPC message with `id` in an SSE body, reading lines lazily.
fn sse_find_response<R: BufRead>(reader: R, id: i64, name: &str) -> anyhow::Result<Value> {
    for line in reader.lines() {
        let line = line?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(data.trim()) else {
            continue;
        };
        if v.get("id").and_then(|i| i.as_i64()) != Some(id) {
            continue;
        }
        if let Some(err) = v.get("error") {
            anyhow::bail!("MCP error from '{name}': {err}");
        }
        return Ok(v.get("result").cloned().unwrap_or_else(|| json!({})));
    }
    anyhow::bail!("MCP server '{name}' sent no response for request {id}")
}

impl McpServer {
    /// Send a JSON-RPC request and return its result (both transports).
    fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let name = self.name.clone();
        let req = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        match &mut self.transport {
            Transport::Stdio { stdin, stdout, .. } => {
                writeln!(stdin, "{}", serde_json::to_string(&req)?)?;
                stdin.flush()?;
                loop {
                    let mut line = String::new();
                    if stdout.read_line(&mut line)? == 0 {
                        anyhow::bail!("MCP server '{name}' closed the connection");
                    }
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let Ok(v) = serde_json::from_str::<Value>(line) else {
                        continue;
                    };
                    if v.get("id").and_then(|i| i.as_i64()) != Some(id) {
                        continue;
                    }
                    if let Some(err) = v.get("error") {
                        anyhow::bail!("MCP error from '{name}': {err}");
                    }
                    return Ok(v.get("result").cloned().unwrap_or_else(|| json!({})));
                }
            }
            Transport::Http { client, url, headers, session } => {
                let mut rb = client
                    .post(url.as_str())
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json, text/event-stream")
                    .json(&req);
                if let Some(sid) = session.as_ref() {
                    rb = rb.header("Mcp-Session-Id", sid);
                }
                for (k, v) in headers.iter() {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                let resp = rb.send()?;
                if !resp.status().is_success() {
                    anyhow::bail!("MCP HTTP {} from '{name}'", resp.status());
                }
                if let Some(sid) = resp
                    .headers()
                    .get("Mcp-Session-Id")
                    .and_then(|h| h.to_str().ok())
                {
                    *session = Some(sid.to_string());
                }
                let is_sse = resp
                    .headers()
                    .get("content-type")
                    .and_then(|h| h.to_str().ok())
                    .is_some_and(|ct| ct.contains("text/event-stream"));
                if is_sse {
                    sse_find_response(io::BufReader::new(resp), id, &name)
                } else {
                    let v: Value = resp.json()?;
                    if let Some(err) = v.get("error") {
                        anyhow::bail!("MCP error from '{name}': {err}");
                    }
                    Ok(v.get("result").cloned().unwrap_or_else(|| json!({})))
                }
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> anyhow::Result<()> {
        let req = json!({"jsonrpc":"2.0","method":method,"params":params});
        match &mut self.transport {
            Transport::Stdio { stdin, .. } => {
                writeln!(stdin, "{}", serde_json::to_string(&req)?)?;
                stdin.flush()?;
            }
            Transport::Http { client, url, headers, session } => {
                let mut rb = client
                    .post(url.as_str())
                    .header("Content-Type", "application/json")
                    .header("Accept", "application/json, text/event-stream")
                    .json(&req);
                if let Some(sid) = session.as_ref() {
                    rb = rb.header("Mcp-Session-Id", sid);
                }
                for (k, v) in headers.iter() {
                    rb = rb.header(k.as_str(), v.as_str());
                }
                let _ = rb.send()?; // server replies 202 Accepted with no body
            }
        }
        Ok(())
    }

    /// Run the MCP handshake over the given transport, then fetch its tools.
    fn handshake(name: &str, transport: Transport) -> anyhow::Result<McpServer> {
        let mut s = McpServer {
            name: name.to_string(),
            transport,
            next_id: 1,
            tools: Vec::new(),
        };
        s.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "mini-agent", "version": "0.1.0"}
            }),
        )?;
        s.notify("notifications/initialized", json!({}))?;
        let list = s.request("tools/list", json!({}))?;
        if let Some(arr) = list["tools"].as_array() {
            s.tools = arr.clone();
        }
        Ok(s)
    }

    /// Spawn a subprocess server (stdio transport).
    fn start_stdio(name: &str, command: &str, args: &[String]) -> anyhow::Result<McpServer> {
        let mut child = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = io::BufReader::new(child.stdout.take().expect("piped stdout"));
        Self::handshake(name, Transport::Stdio { child, stdin, stdout })
    }

    /// Connect to a remote server over Streamable HTTP.
    fn start_http(name: &str, url: String, headers: Vec<(String, String)>) -> anyhow::Result<McpServer> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()?;
        Self::handshake(name, Transport::Http { client, url, headers, session: None })
    }

    /// Call a tool and flatten its `content` array into text.
    fn call_tool(&mut self, tool: &str, args: &Value) -> String {
        match self.request("tools/call", json!({"name": tool, "arguments": args})) {
            Ok(res) => {
                let mut out = String::new();
                if let Some(arr) = res["content"].as_array() {
                    for item in arr {
                        if let Some(t) = item["text"].as_str() {
                            out.push_str(t);
                            out.push('\n');
                        }
                    }
                }
                if out.trim().is_empty() {
                    out = serde_json::to_string(&res).unwrap_or_default();
                }
                if res["isError"].as_bool().unwrap_or(false) {
                    format!("[tool error] {}", out.trim())
                } else {
                    out
                }
            }
            Err(e) => format!("MCP call failed: {e}"),
        }
    }
}

/// All configured MCP servers plus the routing from exposed tool name back to
/// (server index, original tool name).
struct Mcp {
    servers: Vec<McpServer>,
    routes: HashMap<String, (usize, String)>,
    tool_defs: Vec<Value>, // OpenAI-format tool definitions to send to the model
}

impl Mcp {
    /// Read `config["mcp"]` and start each server. An entry with `url` uses the
    /// HTTP transport (optional `headers`); otherwise `command` + `args` is stdio.
    /// A server that fails to start is warned about and skipped.
    fn load(config: &Value) -> Mcp {
        let mut mcp = Mcp {
            servers: Vec::new(),
            routes: HashMap::new(),
            tool_defs: Vec::new(),
        };
        let Some(map) = config["mcp"].as_object() else {
            return mcp;
        };
        for (name, spec) in map {
            let started = if let Some(url) = spec["url"].as_str() {
                let headers: Vec<(String, String)> = spec["headers"]
                    .as_object()
                    .map(|o| {
                        o.iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                McpServer::start_http(name, url.to_string(), headers)
            } else {
                let command = spec["command"].as_str().unwrap_or_default();
                if command.is_empty() {
                    continue;
                }
                let args: Vec<String> = spec["args"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                McpServer::start_stdio(name, command, &args)
            };
            match started {
                Ok(server) => {
                    let idx = mcp.servers.len();
                    for tool in &server.tools {
                        let raw = tool["name"].as_str().unwrap_or_default().to_string();
                        if raw.is_empty() {
                            continue;
                        }
                        let exposed = format!("{name}__{raw}");
                        let params = if tool["inputSchema"].is_object() {
                            tool["inputSchema"].clone()
                        } else {
                            json!({"type": "object", "properties": {}})
                        };
                        mcp.tool_defs.push(json!({
                            "type": "function",
                            "function": {
                                "name": exposed,
                                "description": tool["description"].as_str().unwrap_or(""),
                                "parameters": params
                            }
                        }));
                        mcp.routes.insert(exposed, (idx, raw));
                    }
                    eprintln!(
                        "\x1b[2m[mcp: {name} — {} tool(s)]\x1b[0m",
                        server.tools.len()
                    );
                    mcp.servers.push(server);
                }
                Err(e) => eprintln!("\x1b[33m[mcp: {name} failed: {e}]\x1b[0m"),
            }
        }
        mcp
    }

    fn is_mcp(&self, name: &str) -> bool {
        self.routes.contains_key(name)
    }

    fn call(&mut self, name: &str, args: &Value) -> String {
        match self.routes.get(name).cloned() {
            Some((idx, raw)) => self.servers[idx].call_tool(&raw, args),
            None => format!("Unknown MCP tool: {name}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Context budget. A short context (8k–16k) keeps a local model fast, so instead
// of a bigger window we keep the tokens actually sent small: cap each tool
// result, and when the history nears the budget, shrink old bulky messages.
// ---------------------------------------------------------------------------

thread_local! {
    /// Bytes per token, re-learned from every real `usage.prompt_tokens`.
    /// Starts low on purpose (over-estimates tokens) until the first reply.
    static BYTES_PER_TOKEN: Cell<f64> = Cell::new(3.0);
    /// Size of the tool definitions sent with every request.
    static TOOLS_BYTES: Cell<usize> = Cell::new(0);
}

/// An image's base64 says nothing about its token cost; count a fixed amount.
const IMAGE_BYTES: usize = 3000;
/// Messages smaller than this are never shrunk.
const SHRINK_MIN: usize = 400;

/// Size of one message as the estimator sees it: text, tool-call args, images.
fn msg_bytes(m: &Value) -> usize {
    let mut n = 16; // role + chat-template overhead
    match &m["content"] {
        Value::String(s) => n += s.len(),
        Value::Array(parts) => {
            for p in parts {
                n += p["text"].as_str().map_or(IMAGE_BYTES, str::len);
            }
        }
        _ => {}
    }
    if let Some(tcs) = m["tool_calls"].as_array() {
        for tc in tcs {
            n += tc["function"]["name"].as_str().map_or(0, str::len);
            n += tc["function"]["arguments"].as_str().map_or(0, str::len);
        }
    }
    n
}

fn request_bytes(messages: &[Value]) -> usize {
    messages.iter().map(msg_bytes).sum::<usize>() + TOOLS_BYTES.with(Cell::get)
}

/// Estimated prompt tokens for sending `messages` (tool definitions included).
fn estimate_tokens(messages: &[Value]) -> usize {
    (request_bytes(messages) as f64 / BYTES_PER_TOKEN.with(Cell::get)) as usize
}

/// Learn bytes/token from the server's real count for the request just sent.
fn calibrate(messages: &[Value], prompt_tokens: u64) {
    if prompt_tokens > 200 {
        let r = request_bytes(messages) as f64 / prompt_tokens as f64;
        BYTES_PER_TOKEN.with(|c| c.set(r.clamp(1.5, 6.0)));
    }
}

/// Most bytes one tool result may take: about a sixth of the budget.
fn tool_cap(cfg: &Config) -> usize {
    (cfg.context as f64 / 6.0 * BYTES_PER_TOKEN.with(Cell::get)) as usize
}

/// "3.2k" (in units of 1024, so budgets read as 8k / 16k / 32k).
fn fmt_k(n: usize) -> String {
    if n < 1024 {
        return n.to_string();
    }
    let s = format!("{:.1}", n as f64 / 1024.0);
    format!("{}k", s.trim_end_matches(".0"))
}

/// Largest char boundary at or below `i`.
fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Cap a tool result at `max` bytes, keeping the head and the tail (command
/// errors tend to be at the end).
fn cap_text(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let head = floor_boundary(s, max * 2 / 3);
    let tail = floor_boundary(s, s.len() - max / 3);
    format!(
        "{}\n\n[... {} bytes cut from the middle to save context ...]\n\n{}",
        &s[..head],
        tail - head,
        &s[tail..]
    )
}

/// Read lines `offset..offset+limit` (1-based) of a file, stopping early at `cap`
/// bytes. When only part is returned, a footer says how to read the next part.
fn read_file_part(path: &str, offset: usize, limit: usize, cap: usize) -> String {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return format!("ERROR reading {path}: {e}"),
    };
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let start = offset.max(1) - 1;
    if start >= total && total > 0 {
        return format!("ERROR: offset {offset} is past the end of {path} ({total} lines)");
    }
    // Every line carries its number ("  42| code") so the model can cite file:line
    // exactly instead of guessing; edit_file strips the prefix if it is copied.
    let mut out = String::new();
    let mut end = start;
    while end < total && end - start < limit {
        let line = format!("{:>4}| {}\n", end + 1, lines[end]);
        if end > start && out.len() + line.len() > cap {
            break;
        }
        out.push_str(&line);
        end += 1;
    }
    if start == 0 && end == total {
        return out; // whole file fits
    }
    out.push_str(&format!("[lines {}-{end} of {total}", start + 1));
    if end < total {
        out.push_str(&format!("; call read_file with offset={} to continue", end + 1));
    }
    out.push(']');
    out
}

/// "  42| code" lines copied from read_file → plain code. None if `s` isn't such text.
fn strip_line_numbers(s: &str) -> Option<String> {
    let mut out = Vec::new();
    for l in s.lines() {
        if l.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        let t = l.trim_start();
        let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || !t[digits..].starts_with('|') {
            return None;
        }
        let rest = &t[digits + 1..];
        out.push(rest.strip_prefix(' ').unwrap_or(rest).to_string());
    }
    let mut r = out.join("\n");
    if s.ends_with('\n') {
        r.push('\n');
    }
    Some(r)
}

/// Replace the one run of lines that equals `old` ignoring indentation/trailing
/// spaces (models often get whitespace wrong). None unless exactly one run matches.
fn fuzzy_replace(content: &str, old: &str, new: &str) -> Option<String> {
    let lines: Vec<&str> = content.split('\n').collect();
    let want: Vec<&str> = old.trim_matches('\n').split('\n').map(|l| l.trim()).collect();
    if want.iter().all(|l| l.is_empty()) || want.len() > lines.len() {
        return None;
    }
    let hits: Vec<usize> = (0..=lines.len() - want.len())
        .filter(|&i| (0..want.len()).all(|j| lines[i + j].trim() == want[j]))
        .collect();
    if hits.len() != 1 {
        return None;
    }
    let i = hits[0];
    // Re-indent `new` from the indentation the model used to the file's real one.
    let indent = |l: &str| l[..l.len() - l.trim_start().len()].to_string();
    let model_base = old.trim_matches('\n').lines().next().map(indent).unwrap_or_default();
    let real_base = indent(lines[i]);
    let new_fixed: Vec<String> = new
        .trim_end_matches('\n')
        .split('\n')
        .map(|l| match l.strip_prefix(model_base.as_str()) {
            Some(rest) if !l.trim().is_empty() => format!("{real_base}{rest}"),
            _ => l.to_string(),
        })
        .collect();
    let mut out: Vec<String> = lines[..i].iter().map(|l| l.to_string()).collect();
    out.push(new_fixed.join("\n"));
    out.extend(lines[i + want.len()..].iter().map(|l| l.to_string()));
    Some(out.join("\n"))
}

/// Why an edit didn't match: the lines of `content` closest to the start of `old`.
fn nearest_hint(content: &str, old: &str) -> String {
    let key = old.lines().map(|l| l.trim()).find(|l| l.len() > 3).unwrap_or("");
    let lines: Vec<&str> = content.lines().collect();
    let mut hits: Vec<usize> = lines.iter().enumerate()
        .filter(|(_, l)| !key.is_empty() && l.contains(key)).map(|(i, _)| i).collect();
    if hits.is_empty() {
        let head: String = key.chars().take(12).collect();
        hits = lines.iter().enumerate()
            .filter(|(_, l)| head.len() > 3 && l.contains(&head)).map(|(i, _)| i).collect();
    }
    if hits.is_empty() {
        return " No similar line found: read_file the region again.".into();
    }
    let mut s = String::from(" Closest lines (copy the text exactly):");
    for &i in hits.iter().take(2) {
        let to = (i + 4).min(lines.len());
        s.push_str(&format!("\n--- from line {}", i + 1));
        for (k, l) in lines[i..to].iter().enumerate() {
            s.push_str(&format!("\n{:>4}| {l}", i + k + 1));
        }
    }
    s
}

/// grep / glob: run ripgrep (fall back to grep / find), capped so a broad search
/// can't flood the context.
fn search_tool(name: &str, args: &Value) -> String {
    const MAX_LINES: usize = 100;
    let path = args["path"].as_str().filter(|p| !p.is_empty()).unwrap_or(".");
    let pat = args["pattern"].as_str().unwrap_or_default();
    if pat.is_empty() {
        return "ERROR: 'pattern' is missing".into();
    }
    let have_rg = on_path("rg");
    let mut cmd;
    if name == "grep" {
        if have_rg {
            cmd = Command::new("rg");
            cmd.args(["-n", "--no-heading", "--color=never", "-M", "300", "--max-count", "40"]);
            if args["ignore_case"].as_bool().unwrap_or(false) {
                cmd.arg("-i");
            }
            if let Some(g) = args["glob"].as_str().filter(|g| !g.is_empty()) {
                cmd.args(["-g", g]);
            }
            cmd.args(["-e", pat, "--", path]);
        } else {
            cmd = Command::new("grep");
            cmd.args(["-rnIE", "--exclude-dir=.git", "--exclude-dir=target", "--exclude-dir=node_modules"]);
            if args["ignore_case"].as_bool().unwrap_or(false) {
                cmd.arg("-i");
            }
            if let Some(g) = args["glob"].as_str().filter(|g| !g.is_empty()) {
                cmd.arg(format!("--include={g}"));
            }
            cmd.args(["-e", pat, "--", path]);
        }
    } else if have_rg {
        cmd = Command::new("rg");
        cmd.args(["--files", "--color=never", "-g", pat, "--", path]);
    } else {
        cmd = Command::new("find");
        let name_pat = pat.rsplit('/').next().unwrap_or(pat);
        cmd.args([path, "-name", name_pat, "-not", "-path", "*/.git/*", "-not", "-path", "*/target/*"]);
    }
    let out = match cmd.stdin(Stdio::null()).output() {
        Ok(o) => o,
        Err(e) => return format!("ERROR running search: {e}"),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines: Vec<&str> = text.lines().collect();
    if name == "glob" {
        lines.sort();
    }
    if lines.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return if err.trim().is_empty() { "No matches.".into() } else { format!("ERROR: {}", err.trim()) };
    }
    let total = lines.len();
    let mut res = lines.iter().take(MAX_LINES).copied().collect::<Vec<_>>().join("\n");
    if total > MAX_LINES {
        res.push_str(&format!("\n[{} more; narrow the pattern, path or glob]", total - MAX_LINES));
    }
    res
}

/// Replace one message's bulky content with a short stub. Returns true if changed.
fn shrink_message(m: &mut Value) -> bool {
    let mut changed = false;
    if m["content"].as_array().is_some_and(|p| p.iter().any(|x| x["type"] == "image_url")) {
        let text = content_text(m);
        m["content"] = json!(format!("{text}\n[image removed to save context]"));
        changed = true;
    }
    if let Some(s) = m["content"].as_str() {
        if s.len() > SHRINK_MIN {
            let head = &s[..floor_boundary(s, 200)];
            let stub = format!(
                "{head}\n[... older content elided ({} bytes) to save context; \
re-run the tool if you need it again]",
                s.len()
            );
            m["content"] = json!(stub);
            changed = true;
        }
    }
    // Big tool-call arguments (e.g. a whole file passed to write_file).
    if let Some(tcs) = m["tool_calls"].as_array_mut() {
        for tc in tcs {
            let raw = tc["function"]["arguments"].as_str().unwrap_or("");
            if raw.len() <= SHRINK_MIN {
                continue;
            }
            if let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(raw) {
                for v in obj.values_mut() {
                    if let Some(s) = v.as_str().filter(|s| s.len() > 200) {
                        *v = json!(format!("[elided {} bytes]", s.len()));
                    }
                }
                tc["function"]["arguments"] = json!(Value::Object(obj).to_string());
            } else {
                // Not a JSON object: the server can't parse it either, so drop it.
                tc["function"]["arguments"] = json!("{}");
            }
            changed = true;
        }
    }
    changed
}

/// Shrink old messages, oldest first, until the history fits `target` tokens.
/// The system prompt, the latest user message and the last `keep` messages stay
/// intact. Called in one batch when the budget runs low, not on every step: the
/// server reuses its cache for the unchanged start of the history, and every
/// rewrite of old messages forces it to re-read everything after that point.
/// Returns how many messages were shrunk.
fn shrink_history(messages: &mut [Value], target: usize, keep: usize) -> usize {
    let last_user = messages.iter().rposition(|m| m["role"] == "user").unwrap_or(0);
    let stop = messages.len().saturating_sub(keep);
    let mut n = 0;
    for i in 1..stop {
        if estimate_tokens(messages) <= target {
            break;
        }
        if i != last_user && shrink_message(&mut messages[i]) {
            n += 1;
        }
    }
    n
}

/// Sent (as the last message) when the history must be replaced by notes.
const SUMMARY_REQUEST: &str = "[Context is almost full, so everything above will now be \
replaced by your notes. Write them without calling tools, as compact bullet points: \
1) the task, in the user's words; 2) what is done: files created or changed, commands that \
worked; 3) key facts you found, with file:line; 4) what is not working yet, with the exact \
error; 5) the very next step, or \"finished: give the final answer\" if nothing is left. At \
most ~350 words: these notes are all you will remember.]";

/// How a compacted history reads: the request, the notes, then what to do now.
const REQUEST_MARK: &str = "[This conversation was compacted to save context. The user's \
request:]\n";
const NOTES_MARK: &str = "\n\n[Your progress notes so far:]\n";
const CONTINUE_NOTE: &str = "\n\n[Continue from the next step in your notes. Work the notes \
list as done IS done: don't redo or re-check it. If the notes say the task is finished, give \
your final answer now.]";

/// Sent instead of another summary when the history keeps filling up anyway.
const CONTEXT_LIMIT_NOTE: &str = "[Stopping here: the context is too small for this task. \
You cannot call tools now. Reply with a short report: what is done, what is not done yet, \
and what you would do next. The user can tell you to continue.]";
/// Summaries allowed in one turn before giving up with a report.
const MAX_SUMMARIES: u32 = 3;

/// Replace the whole conversation after the system prompt with one user message:
/// the model's progress notes plus the user's latest request. On error the
/// history is left as it was.
fn summarize_history(
    client: &reqwest::blocking::Client,
    cfg: &Config,
    tools: &Value,
    messages: &mut Vec<Value>,
) -> anyhow::Result<()> {
    let latest = messages
        .iter()
        .rev()
        .find(|m| m["role"] == "user")
        .map(content_text)
        .unwrap_or_default();
    let mut request = messages.clone();
    request.push(json!({"role": "user", "content": SUMMARY_REQUEST}));
    let mut body = json!({
        "model": cfg.model,
        "messages": request,
        "tools": tools,
        "tool_choice": "none",
        "stream": false
    });
    if let Some(level) = &cfg.think {
        body["reasoning_effort"] = json!(level);
    }
    apply_sampling(&mut body);
    let url = format!("{}/chat/completions", cfg.base.trim_end_matches('/'));
    let resp = post_cancellable(client, &url, &body)?;
    if !resp.status().is_success() {
        return Err(api_error(resp));
    }
    let v: Value = resp.json()?;
    let notes = v["choices"][0]["message"]["content"].as_str().unwrap_or("").trim();
    if notes.is_empty() {
        anyhow::bail!("the model wrote no notes");
    }
    // If the latest request is an earlier compacted one, keep just the request part.
    let request = match latest.split_once(REQUEST_MARK) {
        Some((_, rest)) => rest.split(NOTES_MARK).next().unwrap_or(rest),
        None => latest.as_str(),
    };
    let request = &request[..floor_boundary(request, 3000)];
    let merged = format!("{REQUEST_MARK}{request}{NOTES_MARK}{notes}{CONTINUE_NOTE}");
    messages.truncate(1);
    messages.push(json!({"role": "user", "content": merged}));
    Ok(())
}

/// Built-in tools, the optional sub-agent tool, plus any MCP tools. Also records
/// their size, since they are sent (and count against the budget) every request.
/// A sub-agent (no `can_spawn`) only gets SUB_TOOLS: it looks things up and runs
/// commands, the main agent makes the edits (so parallel ones never clash).
/// `spawn`: offer spawn_agent (main agent, and config "parallel_agents" isn't 0).
fn all_tools(mcp: Option<&Mcp>, can_spawn: bool, spawn: bool) -> Value {
    let mut v = tools().as_array().cloned().unwrap_or_default();
    if can_spawn {
        if spawn {
            v.push(spawn_agent_tool());
        }
        if let Some(mcp) = mcp {
            v.extend(mcp.tool_defs.iter().cloned());
        }
    } else {
        v.retain(|t| SUB_TOOLS.contains(&t["function"]["name"].as_str().unwrap_or("")));
    }
    let v = Value::Array(v);
    TOOLS_BYTES.with(|c| c.set(v.to_string().len()));
    v
}

/// Run one user turn to completion, looping while the model keeps calling tools.
/// Returns the final assistant text. `can_spawn` gates the sub-agent tool (off
/// inside a sub-agent, so sub-agents can't recurse); sub-agents get no `mcp`.
fn run_turn(
    client: &reqwest::blocking::Client,
    cfg: &Config,
    mut mcp: Option<&mut Mcp>,
    messages: &mut Vec<Value>,
    can_spawn: bool,
) -> anyhow::Result<String> {
    let base = cfg.base.trim_end_matches('/');
    let openai_url = format!("{base}/chat/completions");
    let simple_url = format!("{base}/api/v1/chat");
    let all_tools = all_tools(mcp.as_deref(), can_spawn, cfg.parallel_agents > 0);
    // Out of steps: in the REPL ask whether to go on; otherwise (no terminal to
    // ask, or a sub-agent) make one last tool-less request for a report.
    let mut limit = cfg.max_steps;
    let mut step = 0;
    let mut reporting = false;
    let mut summaries = 0; // times the history was replaced by notes this turn
    // Identical tool calls seen since the last file change: repeating one is a loop.
    let mut seen: HashMap<String, u32> = HashMap::new();
    if !quiet() {
        CANCEL.store(false, Ordering::SeqCst); // a new turn: forget any earlier Ctrl-C
    }
    loop {
        step += 1;
        // Ctrl-C at any point of the turn stops it at the next step.
        if cancelled() {
            if quiet() {
                return Ok("(sub-agent stopped: the user pressed Ctrl-C)".into());
            }
            take_cancel();
            eprintln!("\x1b[33m⏹ đã dừng — gõ tiếp để chat\x1b[0m");
            return Ok(String::new());
        }
        if step > limit && !reporting {
            use std::io::IsTerminal;
            if can_spawn && io::stdin().is_terminal() && ask_continue(limit, cfg.max_steps) {
                limit += cfg.max_steps;
            } else if cancelled() {
                continue; // stopped at the question: the top of the loop returns
            } else {
                errln!("\x1b[33m[hết {limit} bước — model viết báo cáo]\x1b[0m");
                set_status("hết bước, đang viết báo cáo".into());
                reporting = true;
                messages.push(json!({"role": "user", "content": STEP_LIMIT_NOTE}));
            }
        }
        // Stay inside the budget: past 70%, shrink old messages down to 50% in one go
        // (the rest is headroom for the reply, including a reasoning model's thinking).
        let budget = cfg.context;
        let before = estimate_tokens(messages);
        if before > budget * 7 / 10 {
            let n = shrink_history(messages, budget / 2, 3);
            let mut after = estimate_tokens(messages);
            if n > 0 {
                errln!(
                    "\x1b[2m[context: lược {n} tin nhắn cũ, {} → {}]\x1b[0m",
                    fmt_k(before),
                    fmt_k(after)
                );
            }
            // Eliding wasn't enough: a long task piles up hundreds of small steps,
            // each still a few lines after eliding. Replace them with the model's
            // own progress notes.
            if after > budget * 6 / 10 && summaries >= MAX_SUMMARIES && !reporting {
                errln!(
                    "\x1b[33m[context quá nhỏ cho việc này (đã tóm tắt {summaries} lần trong lượt) — \
model viết báo cáo; tăng context hoặc chia nhỏ việc]\x1b[0m"
                );
                reporting = true;
                messages.push(json!({"role": "user", "content": CONTEXT_LIMIT_NOTE}));
            } else if after > budget * 6 / 10 && cfg.provider == Provider::OpenAi && !reporting {
                summaries += 1;
                errln!("\x1b[2m[context vẫn {} — model đang ghi lại tiến độ để thay lịch sử cũ…]\x1b[0m", fmt_k(after));
                set_status("📝 ghi lại tiến độ".into());
                match summarize_history(client, cfg, &all_tools, messages) {
                    Ok(()) => {
                        let now = estimate_tokens(messages);
                        errln!("\x1b[2m[context: {} → {}, lịch sử cũ đã thay bằng ghi chú tiến độ]\x1b[0m", fmt_k(after), fmt_k(now));
                        after = now;
                    }
                    Err(e) => errln!("\x1b[33m[không tóm tắt được: {e}]\x1b[0m"),
                }
            }
            if after > budget * 9 / 10 {
                errln!(
                    "\x1b[33m[context gần đầy ({}/{}) — /clear để bắt đầu lại, hoặc tăng \
context của model]\x1b[0m",
                    fmt_k(after),
                    fmt_k(budget)
                );
            }
        }
        let mut truncated = false;
        let mut msg = match cfg.provider {
            Provider::OpenAi => {
                let mut body = json!({
                    "model": cfg.model,
                    "messages": messages,
                    "tools": all_tools,
                    "stream": true,
                    "stream_options": {"include_usage": true}
                });
                // Standard OpenAI knob; backends that don't know it just ignore it.
                if let Some(level) = &cfg.think {
                    body["reasoning_effort"] = json!(level);
                }
                apply_sampling(&mut body);
                if reporting {
                    body["tool_choice"] = json!("none"); // text only: the report
                }
                if !reporting {
                    set_status("💭 đang nghĩ".into());
                }
                // Transient server trouble (overloaded, model still loading, connection
                // reset) is retried a couple of times instead of killing the turn.
                let mut attempt = 0;
                let (m, prompt_tokens, cut) = loop {
                    match stream_completion(client, &openai_url, &body, cfg.show_thinking) {
                        Ok(r) => break r,
                        Err(e) if attempt < 2 && !cancelled() && is_transient(&e) => {
                            attempt += 1;
                            errln!("\x1b[33m[lỗi tạm thời: {e} — thử lại {attempt}/2]\x1b[0m");
                            std::thread::sleep(Duration::from_secs(2 * attempt));
                        }
                        Err(e) => return Err(e),
                    }
                };
                if let Some(pt) = prompt_tokens {
                    calibrate(messages, pt);
                }
                truncated = cut;
                m
            }
            Provider::Simple => simple_completion(client, &simple_url, &cfg.model, messages)?,
        };

        // Native tool_calls, or fall back to parsing them out of the text.
        let mut calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        if calls.is_empty() {
            if let Some(content) = msg["content"].as_str() {
                let found = extract_text_tool_calls(content);
                if !found.is_empty() {
                    calls = found
                        .iter()
                        .enumerate()
                        .map(|(k, (name, args))| {
                            json!({
                                "id": format!("call_{k}"),
                                "type": "function",
                                "function": {"name": name, "arguments": args.to_string()}
                            })
                        })
                        .collect();
                    // Rewrite the message so history looks like a native tool call.
                    msg = json!({"role":"assistant","content":Value::Null,"tool_calls":calls});
                }
            }
        }

        // Arguments that aren't a JSON object (usually cut off because the reply ran
        // out of room) must not run — and must not stay in the history as-is: the
        // server re-reads every past call's arguments and fails with HTTP 500.
        let mut broken = vec![false; calls.len()];
        for (k, call) in calls.iter().enumerate() {
            let raw = call["function"]["arguments"].as_str().unwrap_or("");
            let valid = serde_json::from_str::<Value>(raw).is_ok_and(|v| v.is_object());
            if !valid {
                msg["tool_calls"][k]["function"]["arguments"] = json!("{}");
                broken[k] = !raw.trim().is_empty(); // "" just means "no arguments"
            }
        }

        messages.push(msg.clone());

        // The report request must end the turn even if the model calls a tool anyway.
        if reporting && !calls.is_empty() {
            for call in &calls {
                let id = call["id"].as_str().unwrap_or_default();
                messages.push(json!({"role": "tool", "tool_call_id": id,
                    "content": "Not run: the step limit was reached."}));
            }
            let text = content_text(&msg);
            return Ok(if text.trim().is_empty() { "(stopped at the step limit)".into() } else { text });
        }

        if !calls.is_empty() {
            // All spawn_agent calls of this reply run first, side by side.
            let tasks: Vec<(usize, String)> = calls
                .iter()
                .enumerate()
                .filter(|(k, c)| can_spawn && !broken[*k] && c["function"]["name"] == "spawn_agent")
                .map(|(k, c)| {
                    let raw = c["function"]["arguments"].as_str().unwrap_or("{}");
                    let args: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
                    (k, args["task"].as_str().unwrap_or_default().to_string())
                })
                .collect();
            let mut spawned: HashMap<usize, String> = HashMap::new();
            if !tasks.is_empty() {
                let texts: Vec<String> = tasks.iter().map(|(_, t)| t.clone()).collect();
                let results = run_subagents(client, cfg, estimate_tokens(messages), &texts);
                spawned = tasks.iter().map(|(k, _)| *k).zip(results).collect();
            }
            for (k, call) in calls.iter().enumerate() {
                let id = call["id"].as_str().unwrap_or_default();
                let name = call["function"]["name"].as_str().unwrap_or_default();
                // Ctrl-C during an earlier call of this batch: answer the rest
                // without running them (every call needs a result in history).
                if cancelled() {
                    messages.push(json!({"role": "tool", "tool_call_id": id,
                        "content": "Not run: the user pressed Ctrl-C."}));
                    continue;
                }
                if broken[k] {
                    let why = if truncated { "bị cắt vì hết chỗ" } else { "không phải JSON hợp lệ" };
                    outln!("\x1b[33m⚙ {name}(…) — tham số {why}, không chạy\x1b[0m");
                    let left = cfg.context.saturating_sub(estimate_tokens(messages));
                    let err = if truncated {
                        format!(
                            "ERROR: this tool call was cut off — your reply hit the context limit \
before its arguments were complete, so nothing was run. Only about {left} tokens fit in one \
reply right now. Split big content into parts well under that: write_file the first part, \
then write_file with append=true for each next part."
                        )
                    } else {
                        "ERROR: the arguments were not valid JSON, so nothing was run. Call the \
tool again with a valid JSON object."
                            .to_string()
                    };
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": err}));
                    continue;
                }
                let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
                let args: Value = serde_json::from_str(raw).unwrap_or_else(|_| json!({}));
                if let Some(result) = spawned.remove(&k) {
                    // Already run above (its progress was shown as a status line).
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": result}));
                    continue;
                }
                outln!("\x1b[36m⚙ {name}({})\x1b[0m", compact(&args));
                set_status(format!("⚙ {name} {}", compact(&args)));
                let mcp_tool = mcp.as_deref_mut().filter(|m| m.is_mcp(name));
                let result = if !can_spawn && !SUB_TOOLS.contains(&name) {
                    format!(
                        "ERROR: a sub-agent can only use {}. Don't edit files: say in your \
result exactly what should change and where.",
                        SUB_TOOLS.join(", ")
                    )
                } else if let Some(mcp) = mcp_tool {
                    if approve("mcp", &format!("MCP call {name}?"), cfg.yolo) {
                        mcp.call(name, &args)
                    } else {
                        "User declined the MCP call.".into()
                    }
                } else {
                    // Leave room for read_file's footer so the cap below never cuts it.
                    exec_tool(name, &args, cfg.yolo, tool_cap(cfg).saturating_sub(200))
                };
                let mut result = result;
                if matches!(name, "write_file" | "edit_file") && !result.starts_with("ERROR") {
                    seen.clear(); // the files changed: re-running a test or read is legitimate
                } else {
                    let n = seen.entry(format!("{name}{raw}")).or_insert(0);
                    *n += 1;
                    if *n >= 3 {
                        result.push_str(&format!(
                            "\n[NOTE: you have made this exact call {n} times with no file change in \
between, so the result will not change. Do something different: another file or search, a \
different fix, or tell the user what blocks you.]"
                        ));
                    }
                }
                let result = cap_text(&result, tool_cap(cfg));
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": id,
                    "content": result
                }));
            }
            // Ctrl-C while a command ran: back to the prompt, don't ask the model again.
            if take_cancel() {
                errln!("\x1b[33m⏹ đã dừng — gõ tiếp để chat\x1b[0m");
                return Ok(String::new());
            }
            continue; // feed tool results back to the model
        }

        // Final assistant text was already streamed/printed to the terminal.
        return Ok(content_text(&msg));
    }
}

/// Tool definition for delegating a subtask to a fresh sub-agent.
fn spawn_agent_tool() -> Value {
    json!({
        "type": "function",
        "function": {
            "name": "spawn_agent",
            "description": "Give a self-contained job to a sub-agent with fresh context (reads \
files, runs commands, cannot edit); returns a short result. Use for searching code or \
long-output commands. Several calls in one reply run in parallel. It does not see this \
conversation.",
            "parameters": {
                "type": "object",
                "properties": {
                    "task": {
                        "type": "string",
                        "description": "Complete instructions, incl. what to report back."
                    }
                },
                "required": ["task"]
            }
        }
    })
}

// ---------- Sub-agents: several at once, each with its own slice of context ----------
//
// Measured on LM Studio (qwen4, 32k loaded): requests running at the same time share
// the loaded context (2 × 11k worked, 4 × 18k failed: "Context size has been exceeded"),
// and together they generate faster (1 → 44 tok/s, 4 → 88 tok/s total, ~22 each).
// So: run as many as fit beside the main conversation, at most `parallel_agents`.

/// Tools a sub-agent may use.
const SUB_TOOLS: [&str; 5] = ["read_file", "list_dir", "grep", "glob", "run_bash"];
/// Default for config "parallel_agents".
const SUB_MAX_PARALLEL: usize = 3;
/// Smallest context worth giving a sub-agent that runs beside others, and the most.
const SUB_MIN_CONTEXT: usize = 6 * 1024;
const SUB_MAX_CONTEXT: usize = 12 * 1024;

const SUB_SYSTEM: &str = "You are a sub-agent helping a coding assistant with ONE task in \
the current directory. You can read files, list directories and run shell commands (grep, \
builds, tests), but you must not change any file: if something should change, say exactly \
what and where. Your context is small: read only the parts of files you need (read_file \
offset/limit, grep first). When done, reply with a short result the caller can use directly: \
at most ~200 words, cite file:line for what you found, quote error messages exactly. Do not \
ask questions.";

/// One status line per sub-agent while they run.
struct SubStatus {
    head: String,
    action: String,
    started: Option<Instant>,
    done: Option<String>,
}

static SUBS: Mutex<Vec<SubStatus>> = Mutex::new(Vec::new());
/// How many status lines are on screen right under the cursor (0: draw fresh).
static STATUS_DRAWN: AtomicUsize = AtomicUsize::new(0);

/// On a sub-agent's thread: what it is doing now, for its status line.
fn set_status(action: String) {
    if quiet() {
        let slot = SLOT.with(|s| s.get());
        if let Ok(mut subs) = SUBS.lock() {
            if let Some(s) = subs.get_mut(slot) {
                s.action = action;
            }
        }
    }
}

/// Redraw the status lines in place (under the TERM lock, so an approval
/// question never gets drawn over).
fn draw_status() {
    let _term = TERM.lock();
    let Ok(subs) = SUBS.lock() else { return };
    let width = crossterm::terminal::size().map_or(80, |(w, _)| w as usize).max(30);
    let up = STATUS_DRAWN.load(Ordering::SeqCst);
    let mut s = if up > 0 { format!("\x1b[{up}A") } else { String::new() };
    for (i, st) in subs.iter().enumerate() {
        let state = match (&st.done, st.started) {
            (Some(done), _) => done.clone(),
            (None, Some(t)) => format!("{} · {}", st.action, fmt_age(t.elapsed())),
            (None, None) => "chờ tới lượt".into(),
        };
        let line: String = format!("  [{}] {}  \x1b[2m{state}", i + 1, st.head).chars().take(width + 4).collect();
        s.push_str(&format!("\r\x1b[2K\x1b[35m{line}\x1b[0m\n"));
    }
    eprint!("{s}");
    STATUS_DRAWN.store(subs.len(), Ordering::SeqCst);
}

/// Run sub-agents on `tasks`, as many at once as fit in the context left beside
/// the main conversation (`main_tokens`); returns their results in order.
fn run_subagents(
    client: &reqwest::blocking::Client,
    cfg: &Config,
    main_tokens: usize,
    tasks: &[String],
) -> Vec<String> {
    let n = tasks.len();
    let free = cfg.context.saturating_sub(main_tokens);
    // Too little room for two side by side: one at a time, each with the whole
    // context (the main conversation is waiting, not generating).
    let (parallel, budget) = if free / SUB_MIN_CONTEXT < 2 || n == 1 || cfg.parallel_agents <= 1 {
        (1, cfg.context.min(SUB_MAX_CONTEXT.max(free)))
    } else {
        let p = (free / SUB_MIN_CONTEXT).min(cfg.parallel_agents).min(n);
        (p, (free / p).min(SUB_MAX_CONTEXT))
    };
    let mut sub_cfg = cfg.clone();
    sub_cfg.context = budget;
    sub_cfg.context_src = "config";

    let head = |t: &String| t.lines().next().unwrap_or("").chars().take(48).collect::<String>();
    if let Ok(mut subs) = SUBS.lock() {
        *subs = tasks
            .iter()
            .map(|t| SubStatus { head: head(t), action: String::new(), started: None, done: None })
            .collect();
    }
    let together = if parallel > 1 { format!(", {parallel} chạy cùng lúc") } else { String::new() };
    eprintln!(
        "\x1b[35m╭ {n} sub-agent{together} · context mỗi cái ~{}\x1b[0m",
        fmt_k(budget)
    );
    ABORT.store(false, Ordering::SeqCst);
    STATUS_DRAWN.store(0, Ordering::SeqCst);
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let results: Vec<Mutex<String>> = (0..n).map(|_| Mutex::new(String::new())).collect();
    let ratio = BYTES_PER_TOKEN.with(|c| c.get());
    std::thread::scope(|scope| {
        for _ in 0..parallel {
            scope.spawn(|| {
                QUIET.with(|q| q.set(true));
                BYTES_PER_TOKEN.with(|c| c.set(ratio)); // start from the main thread's estimate
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= n {
                        break;
                    }
                    SLOT.with(|s| s.set(i));
                    let t0 = Instant::now();
                    if let Ok(mut subs) = SUBS.lock() {
                        subs[i].started = Some(t0);
                    }
                    let task = &tasks[i];
                    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut msgs = vec![
                            json!({"role": "system", "content": SUB_SYSTEM}),
                            json!({"role": "user", "content": task}),
                        ];
                        run_turn(client, &sub_cfg, None, &mut msgs, false)
                    }));
                    let (text, mark) = match run {
                        _ if ABORT.load(Ordering::SeqCst) => {
                            ("(sub-agent stopped: the user pressed Ctrl-C)".into(), "✗ huỷ")
                        }
                        Ok(Ok(t)) if !t.trim().is_empty() => (t, "✓"),
                        Ok(Ok(_)) => ("(sub-agent returned no text)".into(), "✗"),
                        Ok(Err(e)) => (format!("sub-agent error: {e}"), "✗"),
                        Err(_) => ("sub-agent crashed".into(), "✗"),
                    };
                    if let Ok(mut subs) = SUBS.lock() {
                        subs[i].done = Some(format!("{mark} {}", fmt_age(t0.elapsed())));
                    }
                    *results[i].lock().unwrap() = text;
                    finished.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
        // This thread keeps the status lines fresh until every task is done.
        while finished.load(Ordering::SeqCst) < n {
            draw_status();
            std::thread::sleep(Duration::from_millis(250));
        }
    });
    draw_status();
    STATUS_DRAWN.store(0, Ordering::SeqCst);
    eprintln!("\x1b[35m╰ sub-agent xong · {}\x1b[0m", fmt_age(start.elapsed()));
    results.into_iter().map(|m| m.into_inner().unwrap_or_default()).collect()
}

/// Shallow recursive search under cwd for files whose relative path contains
/// `query` (case-insensitive). Skips heavy/hidden dirs. For `@` mentions.
fn find_files(query: &str, max: usize) -> Vec<PathBuf> {
    let ql = query.to_ascii_lowercase();
    let skip = ["target", "node_modules", "dist", "build"];
    let mut out = Vec::new();
    let mut stack = vec![(PathBuf::from("."), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 6 || out.len() >= max {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            if is_dir {
                if name.starts_with('.') || skip.contains(&name.as_str()) {
                    continue;
                }
                stack.push((e.path(), depth + 1));
            } else if e.path().to_string_lossy().to_ascii_lowercase().contains(&ql) {
                out.push(e.path());
                if out.len() >= max {
                    break;
                }
            }
        }
    }
    out
}

/// Expand `@path` mentions in a REPL line: inline each referenced file's content.
/// An exact path is used directly; otherwise cwd is searched (unique match wins).
/// A big file is inlined only up to `cap` bytes, with a footer to read the rest.
fn expand_mentions(line: &str, cap: usize) -> String {
    let mut attached = String::new();
    for token in line.split_whitespace() {
        let Some(q) = token.strip_prefix('@') else {
            continue;
        };
        if q.is_empty() {
            continue;
        }
        let path = if Path::new(q).is_file() {
            Some(PathBuf::from(q))
        } else {
            let hits = find_files(q, 10);
            match hits.len() {
                1 => Some(hits[0].clone()),
                0 => {
                    eprintln!("\x1b[33m[@{q}: no file found]\x1b[0m");
                    None
                }
                n => {
                    eprintln!("\x1b[33m[@{q}: {n} matches — be more specific]\x1b[0m");
                    for h in hits.iter().take(8) {
                        eprintln!("   {}", h.display());
                    }
                    None
                }
            }
        };
        if let Some(p) = path {
            attached.push_str(&attach_file(&p, cap));
        }
    }
    format!("{line}{attached}")
}

/// A file as a `<file path=…>` block to append to the user's message (empty,
/// with a warning, if it can't be read as text). Big files: only the start.
fn attach_file(p: &Path, cap: usize) -> String {
    let shown = p.to_string_lossy();
    let content = read_file_part(&shown, 1, usize::MAX, cap);
    if content.starts_with("ERROR") {
        eprintln!("\x1b[33m[{shown}: {content}]\x1b[0m");
        return String::new();
    }
    let partial = if content.ends_with(']') && content.contains("call read_file with offset=") {
        " (một phần — file lớn)"
    } else {
        ""
    };
    eprintln!("\x1b[2m[📎 {shown}{partial}]\x1b[0m");
    format!("\n\n<file path=\"{shown}\">\n{content}\n</file>")
}

// ---------- Dropped files: what a terminal pastes on drag-and-drop ----------
//
// Dropping a file on a terminal just types its path into the line. Terminals
// write it differently: Terminal.app / iTerm2 / Ghostty escape spaces (`My\ File.png`),
// VS Code quotes it ('My File.png'), a few send `file://` URLs. So: when a line is
// sent, any token that is an absolute path of an existing file gets attached.

/// Split a line into tokens like a shell would for a dropped path: ASCII spaces
/// separate, `\x` escapes x, '…' or "…" quote a whole token. Returns each token's
/// byte range in `line` and its unescaped text. Only ASCII whitespace splits, so
/// a macOS screenshot name (which has U+202F, a narrow no-break space) stays whole.
fn shell_tokens(line: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    let mut it = line.char_indices().peekable();
    while let Some(&(start, first)) = it.peek() {
        if first.is_ascii_whitespace() {
            it.next();
            continue;
        }
        let mut text = String::new();
        let mut end = start;
        if first == '\'' || first == '"' {
            it.next();
            end += 1;
            for (i, c) in it.by_ref() {
                end = i + c.len_utf8();
                if c == first {
                    break;
                }
                text.push(c);
            }
        } else {
            while let Some(&(i, c)) = it.peek() {
                if c.is_ascii_whitespace() {
                    break;
                }
                it.next();
                end = i + c.len_utf8();
                if c == '\\' {
                    if let Some((j, next)) = it.next() {
                        end = j + next.len_utf8();
                        text.push(next);
                        continue;
                    }
                }
                text.push(c);
            }
        }
        out.push((start..end, text));
    }
    out
}

/// Decode `%20`-style escapes in a `file://` URL path.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The existing file a token names by absolute path (`/…`, `~/…`, `file:///…`).
fn dropped_file(token: &str) -> Option<PathBuf> {
    let path = if let Some(rest) = token.strip_prefix("file://") {
        percent_decode(rest)
    } else if let Some(rest) = token.strip_prefix("~/") {
        format!("{}/{rest}", std::env::var("HOME").ok()?)
    } else {
        token.to_string()
    };
    (path.starts_with('/') && Path::new(&path).is_file()).then(|| PathBuf::from(path))
}

const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

fn is_image(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Files dropped (or typed by absolute path) in a line, split into images and
/// other files. The path text stays in the message, so the model knows the name.
fn dropped_files(line: &str) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut images, mut files) = (Vec::new(), Vec::new());
    for (_, token) in shell_tokens(line) {
        if let Some(p) = dropped_file(&token) {
            let list = if is_image(&p) { &mut images } else { &mut files };
            if !list.contains(&p) {
                list.push(p);
            }
        }
    }
    (images, files)
}

// ---------- Picker: an inline ↑↓ list for /model and /think ----------

/// One entry of a picker or of the Tab menu: the value and a short note.
#[derive(Clone)]
struct Choice {
    value: String,
    note: String,
}

impl Choice {
    fn new(value: &str, note: &str) -> Choice {
        Choice { value: value.into(), note: note.into() }
    }
}

/// Show `items` as a list under the prompt and let the user pick one:
/// ↑↓ move, Enter picks, Esc / Ctrl-C cancels, typing filters. Returns the index
/// into `items`. Drawn on stderr in raw mode and erased when done.
fn pick(title: &str, items: &[Choice], current: usize) -> Option<usize> {
    use crossterm::event::{self, Event, KeyCode as K, KeyEventKind, KeyModifiers as M};
    use crossterm::terminal;
    const ROWS: usize = 10;
    if items.is_empty() || terminal::enable_raw_mode().is_err() {
        return None;
    }
    let width = terminal::size().map_or(80, |(w, _)| w as usize).max(20);
    let name_w = items.iter().map(|c| c.value.chars().count()).max().unwrap_or(0).min(40);
    let mut err = io::stderr();
    let mut query = String::new();
    let mut sel = current.min(items.len() - 1); // index into `items`
    let mut drawn = 0; // lines below the first one, to move back up before redrawing
    let picked = loop {
        let q = query.to_lowercase();
        let shown: Vec<usize> = (0..items.len())
            .filter(|&i| {
                let c = &items[i];
                c.value.to_lowercase().contains(&q) || c.note.to_lowercase().contains(&q)
            })
            .collect();
        if !shown.contains(&sel) {
            sel = shown.first().copied().unwrap_or(sel);
        }
        let pos = shown.iter().position(|&i| i == sel).unwrap_or(0);

        let mut lines = vec![if query.is_empty() {
            format!("\x1b[1m{title}\x1b[0m\x1b[2m   ↑↓ chọn · Enter · Esc huỷ · gõ để lọc\x1b[0m")
        } else {
            format!("\x1b[1m{title}\x1b[0m   lọc: {query}\x1b[2m ({} khớp)\x1b[0m", shown.len())
        }];
        if shown.is_empty() {
            lines.push("\x1b[2m  (không có mục nào khớp)\x1b[0m".into());
        }
        let first = (pos + 1).saturating_sub(ROWS);
        for &i in shown.iter().skip(first).take(ROWS) {
            let c = &items[i];
            let row = format!("{:<name_w$}  {}", c.value, c.note);
            let row: String = row.chars().take(width - 3).collect();
            lines.push(if i == sel {
                format!("\x1b[36m› {row}\x1b[0m")
            } else {
                format!("  {row}")
            });
        }
        let up = if drawn > 0 { format!("\x1b[{drawn}A") } else { String::new() };
        let _ = write!(err, "{up}\r\x1b[J{}", lines.join("\r\n"));
        let _ = err.flush();
        drawn = lines.len() - 1;

        let Ok(Event::Key(k)) = event::read() else { continue };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        let ctrl = k.modifiers.contains(M::CONTROL);
        let n = shown.len();
        match k.code {
            K::Enter => break shown.get(pos).copied(),
            K::Esc => break None,
            K::Char('c') | K::Char('d') if ctrl => break None,
            // ↑↓ (or Ctrl-P / Ctrl-N) wrap around the filtered list
            K::Up if n > 0 => sel = shown[(pos + n - 1) % n],
            K::Char('p') if ctrl && n > 0 => sel = shown[(pos + n - 1) % n],
            K::Down if n > 0 => sel = shown[(pos + 1) % n],
            K::Char('n') if ctrl && n > 0 => sel = shown[(pos + 1) % n],
            K::Backspace => {
                query.pop();
            }
            K::Char(c) if !ctrl => query.push(c),
            _ => {}
        }
    };
    let up = if drawn > 0 { format!("\x1b[{drawn}A") } else { String::new() };
    let _ = write!(err, "{up}\r\x1b[J");
    let _ = err.flush();
    let _ = terminal::disable_raw_mode();
    picked
}

/// Models the server offers, for the /model picker and Tab. LM Studio's
/// `/api/v0/models` also tells type, load state and context; other servers only
/// give ids (`/v1/models`). Embedding models can't chat, so they're left out.
fn list_models(client: &reqwest::blocking::Client, cfg: &Config) -> Vec<Choice> {
    let get = |url: String| -> Option<Value> {
        let resp = auth(client.get(url)).timeout(std::time::Duration::from_secs(2)).send().ok()?;
        resp.json().ok()
    };
    let root = cfg.base.trim_end_matches('/').trim_end_matches("/v1");
    if let Some(list) = get(format!("{root}/api/v0/models")).and_then(|v| v["data"].as_array().cloned()) {
        return list
            .iter()
            .filter(|m| m["type"] != "embeddings")
            .filter_map(|m| {
                let kind = if m["type"] == "vlm" { "vision" } else { "text" };
                let state = match (m["loaded_context_length"].as_u64(), m["max_context_length"].as_u64()) {
                    (Some(n), _) => format!("đang load · ctx {}", fmt_k(n as usize)),
                    (None, Some(n)) => format!("chưa load · max {}", fmt_k(n as usize)),
                    _ => "chưa load".into(),
                };
                Some(Choice::new(m["id"].as_str()?, &format!("{kind} · {state}")))
            })
            .collect();
    }
    let list = get(format!("{}/models", cfg.base.trim_end_matches('/')))
        .and_then(|v| v["data"].as_array().cloned())
        .unwrap_or_default();
    list.iter()
        .filter(|m| !m["id"].as_str().unwrap_or("").contains("embed"))
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            let state = match (m["loaded"].as_bool(), m["context_length"].as_u64()) {
                (Some(true), Some(n)) => format!("đang load · ctx {}", fmt_k(n as usize)),
                (Some(true), None) => "đang load".to_string(),
                (Some(false), _) => "chưa load".to_string(),
                _ => String::new(),
            };
            Some(Choice::new(id, &state))
        })
        .collect()
}

/// Last model list fetched, shared with the Tab completer (which has no client).
static MODELS: Mutex<Vec<Choice>> = Mutex::new(Vec::new());

/// Provider names for `/provider` Tab completion (set at startup from the config).
static PROVIDERS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Providers defined under `"providers"` first, then the built-in presets.
fn provider_names(file: &Value) -> Vec<String> {
    let mut v: Vec<String> = file["providers"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    for b in ["openai", "unsloth", "simple"] {
        if !v.iter().any(|n| n.eq_ignore_ascii_case(b)) {
            v.push(b.into());
        }
    }
    v
}

/// Choices for /think, for the picker and for Tab.
const THINK_CHOICES: [(&str, &str); 7] = [
    ("none", "không suy nghĩ — nhanh nhất, dễ sai hơn"),
    ("low", "suy nghĩ ngắn"),
    ("medium", "suy nghĩ vừa"),
    ("high", "suy nghĩ kỹ — chậm nhất"),
    ("default", "không gửi mức, để model tự quyết"),
    ("hide", "ẩn phần suy nghĩ (model vẫn suy nghĩ)"),
    ("show", "hiện phần suy nghĩ"),
];

const SLASH_CMDS: &[(&str, &str)] = &[
    ("model", "chọn model (không tham số: mở danh sách)"),
    ("think", "mức suy nghĩ (không tham số: mở danh sách)"),
    ("compact", "lược lịch sử cũ cho nhẹ context"),
    ("clear", "xoá hội thoại"),
    ("img", "/img <ảnh> <câu hỏi> — hoặc kéo thả ảnh"),
    ("jobs", "tiến trình chạy nền: /jobs · /jobs log <id> · /jobs stop <id|all>"),
    ("tools", "liệt kê tool"),
    ("yolo", "bật/tắt tự duyệt mọi tool"),
    ("provider", "đổi provider (Tab để chọn)"),
    ("base", "đổi URL server"),
    ("help", "trợ giúp"),
    ("quit", "thoát"),
];

/// "low", or "default" when no level is sent; plus "(ẩn)" when thinking is hidden.
fn think_label(cfg: &Config) -> String {
    let level = cfg.think.as_deref().unwrap_or("default");
    if cfg.show_thinking {
        level.to_string()
    } else {
        format!("{level} (ẩn)")
    }
}

/// reedline completer: `/` at line start → slash commands; `/think ` and
/// `/model ` → their values; `@token` → files in cwd. Each with a short note.
struct ReplCompleter;

impl Completer for ReplCompleter {
    fn complete(&mut self, line: &str, pos: usize) -> Vec<Suggestion> {
        let start = line[..pos]
            .rfind(|c: char| c.is_whitespace())
            .map(|i| i + 1)
            .unwrap_or(0);
        let token = &line[start..pos];
        let span = Span::new(start, pos);
        let mk = |value: String, note: &str| Suggestion {
            value,
            description: (!note.is_empty()).then(|| note.to_string()),
            style: None,
            extra: None,
            span,
            append_whitespace: true,
        };
        if start == 0 {
            let only_provider = token.strip_prefix('/').is_some_and(|pre| {
                let m: Vec<_> = SLASH_CMDS.iter().filter(|(c, _)| c.starts_with(pre)).collect();
                m.len() == 1 && m[0].0 == "provider"
            });
            if only_provider {
                // "/p", "/pro", "/provider": list the providers right away (no extra Tab).
                if let Ok(ps) = PROVIDERS.lock() {
                    return ps.iter().map(|n| mk(format!("/provider {n}"), "")).collect();
                }
            }
            if let Some(prefix) = token.strip_prefix('/') {
                return SLASH_CMDS
                    .iter()
                    .filter(|(c, _)| c.starts_with(prefix))
                    .map(|(c, note)| mk(format!("/{c}"), note))
                    .collect();
            }
        }
        // The argument of /think or /model (second word on the line).
        match line[..start].trim_end() {
            "/think" => {
                return THINK_CHOICES
                    .iter()
                    .filter(|(v, _)| v.starts_with(token))
                    .map(|(v, note)| mk(v.to_string(), note))
                    .collect();
            }
            "/provider" => {
                return PROVIDERS
                    .lock()
                    .map(|ps| ps.iter().filter(|n| n.starts_with(token)).map(|n| mk(n.clone(), "")).collect())
                    .unwrap_or_default();
            }
            "/model" => {
                let q = token.to_lowercase();
                return MODELS
                    .lock()
                    .map(|models| {
                        models
                            .iter()
                            .filter(|c| c.value.to_lowercase().contains(&q))
                            .map(|c| mk(c.value.clone(), &c.note))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            _ => {}
        }
        if let Some(prefix) = token.strip_prefix('@') {
            return find_files(prefix, 20)
                .iter()
                .map(|p| {
                    let rel = p.to_string_lossy();
                    mk(format!("@{}", rel.strip_prefix("./").unwrap_or(&rel)), "")
                })
                .collect();
        }
        Vec::new()
    }
}

/// The `[3.1k/8k] › ` prompt: context used / budget, then the indicator.
struct AgentPrompt {
    left: String,
}

impl Prompt for AgentPrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.left)
    }
    fn render_prompt_right(&self) -> Cow<'_, str> {
        Cow::Borrowed("")
    }
    fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
        Cow::Borrowed("› ")
    }
    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        Cow::Borrowed("… ")
    }
    fn render_prompt_history_search_indicator(&self, h: PromptHistorySearch) -> Cow<'_, str> {
        let failing = if matches!(h.status, PromptHistorySearchStatus::Failing) { "failing " } else { "" };
        Cow::Owned(format!("({failing}search: {}) ", h.term))
    }
}

/// Build a reedline editor with completion menu (Tab), history file and keybindings.
fn build_line_editor() -> Reedline {
    // A vertical list with each suggestion's note beside it.
    let menu = Box::new(
        IdeMenu::default()
            .with_name("completion_menu")
            .with_default_border()
            .with_description_mode(DescriptionMode::PreferRight),
    );
    let mut kb = default_emacs_keybindings();
    kb.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![
            ReedlineEvent::Menu("completion_menu".to_string()),
            ReedlineEvent::MenuNext,
        ]),
    );
    let mut editor = Reedline::create()
        // A paste (and a file dropped on the terminal) arrives as one piece:
        // multi-line text stays in the line instead of being sent line by line.
        .use_bracketed_paste(true)
        .with_completer(Box::new(ReplCompleter))
        .with_menu(ReedlineMenu::EngineCompleter(menu))
        .with_edit_mode(Box::new(Emacs::new(kb)));
    if let Ok(home) = std::env::var("HOME") {
        let path = Path::new(&home).join(".config/mini-agent/history.txt");
        if let Ok(hist) = FileBackedHistory::with_file(1000, path) {
            editor = editor.with_history(Box::new(hist));
        }
    }
    editor
}

fn main() -> anyhow::Result<()> {
    install_sigint_handler(); // Ctrl-C cancels a streaming reply or a running command
    let _jobs = JobsGuard; // background jobs are stopped when main returns
    let cli = Cli::parse();
    let file = load_config_file();
    let mut cfg = Config::resolve(&cli, &file);
    // Pre-approve tool kinds listed in config `auto_approve` (e.g. ["write_file","edit_file"]).
    if let Some(arr) = file["auto_approve"].as_array() {
        for v in arr {
            if let Some(kind) = v.as_str() {
                always_approve(kind);
            }
        }
    }
    if file["sampling"].is_object() {
        *SAMPLING.lock().unwrap() = Some(file["sampling"].clone());
    }
    if file["stats"].as_bool().unwrap_or(false) || std::env::var_os("MINI_AGENT_STATS").is_some() {
        ST_ON.store(true, Ordering::Relaxed);
    }
    let mut mcp = Mcp::load(&file);
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()?;
    cfg.sync_auth();
    *PROVIDERS.lock().unwrap() = provider_names(&file);
    if cfg.unsloth && cfg.api_key.is_none() {
        eprintln!("\x1b[33m[unsloth: no API key — set \"api_key\" in the config, --api-key, or env UNSLOTH_API_KEY]\x1b[0m");
    }
    cfg.refresh_context(&client);
    all_tools(Some(&mcp), true, cfg.parallel_agents > 0); // record the tool-definition size for the estimator

    // Fold project rules + available skills into the system prompt.
    let (rules, loaded) = load_rules();
    let (skills, n_skills) = load_skills();
    if !loaded.is_empty() {
        eprintln!("\x1b[2m[rules: {}]\x1b[0m", loaded.join(", "));
    }
    if n_skills > 0 {
        eprintln!("\x1b[2m[skills: {n_skills}]\x1b[0m");
    }
    let mut messages = vec![system_prompt(&format!("{rules}{skills}"))];

    // Images are only supported on the openai (multimodal) provider.
    let images_supported = cfg.provider == Provider::OpenAi;
    if !cli.image.is_empty() && !images_supported {
        eprintln!("\x1b[33m[warn: images need the openai provider; ignoring them]\x1b[0m");
    }

    // One-shot mode.
    if let Some(prompt) = cli.prompt.clone() {
        let imgs = if images_supported { cli.image.clone() } else { vec![] };
        messages.push(user_message(&prompt, &imgs)?);
        let r = run_turn(&client, &cfg, Some(&mut mcp), &mut messages, true);
        print_stats();
        r?;
        return Ok(());
    }

    // Interactive REPL (reedline: @/ completion menu via Tab, history, Ctrl-C/D).
    let proto = cfg.label();
    eprintln!(
        "mini-agent · {proto} · model={} · base={} · ctx={} ({}) · think={} · /help · @file · \
kéo thả file · Tab · Esc Esc dừng · Ctrl-D to exit",
        cfg.model,
        cfg.base,
        fmt_k(cfg.context),
        cfg.context_src,
        think_label(&cfg)
    );
    if let Ok(mut cache) = MODELS.lock() {
        *cache = list_models(&client, &cfg); // for Tab after "/model "
    }
    let mut editor = build_line_editor();
    loop {
        let prompt = AgentPrompt {
            left: format!("[{}/{}] ", fmt_k(estimate_tokens(&messages)), fmt_k(cfg.context)),
        };
        let ahead = std::mem::take(&mut *TYPED_AHEAD.lock().unwrap_or_else(|e| e.into_inner()));
        if !ahead.trim().is_empty() {
            editor.run_edit_commands(&[EditCommand::InsertString(ahead.trim_start().to_string())]);
        }
        let line = match editor.read_line(&prompt) {
            Ok(Signal::Success(buf)) => buf,
            Ok(Signal::CtrlC) => continue, // cancel current line
            Ok(Signal::CtrlD) => break,
            Err(e) => {
                eprintln!("\x1b[31minput error: {e}\x1b[0m");
                break;
            }
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Slash commands (but not "/img ", which builds a message below, nor a
        // line that starts with a dropped path such as "/Users/me/a.png what is it").
        let first_word = line.split_whitespace().next().unwrap_or("");
        if line.starts_with('/') && !line.starts_with("/img ") && !first_word[1..].contains('/') {
            let mut parts = line[1..].splitn(2, char::is_whitespace);
            let cmd = parts.next().unwrap_or("");
            let mut arg = parts.next().unwrap_or("").trim().to_string();
            match cmd {
                "quit" | "exit" => break,
                "help" => eprintln!(
                    "commands: /model [name] · /think [none|low|medium|high|default|show|hide] · \
/compact · /clear · /jobs [log <id>|stop <id|all>] · /tools · /yolo · /provider [openai|simple] · \
/base [url] · /img <path> <prompt> · /quit\nEsc Esc (or Ctrl-C) stops the reply or the command running now \
and returns to the prompt; \
background jobs are stopped on exit\n/model and /think with no name open a list (↑↓ Enter) · Tab \
completes commands, their values and @files\nmention a file with @path (or @name to search) · \
drop a file or image on the terminal to attach it · prompt shows [context used/budget]"
                ),
                "think" => {
                    if arg.is_empty() {
                        let current = cfg.think.as_deref().unwrap_or("default");
                        let items: Vec<Choice> = THINK_CHOICES
                            .iter()
                            .filter(|(v, _)| *v != if cfg.show_thinking { "show" } else { "hide" })
                            .map(|(v, note)| {
                                let mark = if *v == current { " (hiện tại)" } else { "" };
                                Choice::new(v, &format!("{note}{mark}"))
                            })
                            .collect();
                        let at = items.iter().position(|c| c.value == current).unwrap_or(0);
                        if let Some(i) = pick("Mức suy nghĩ", &items, at) {
                            arg = items[i].value.clone();
                        }
                    }
                    match arg.as_str() {
                        "" => {}
                        "show" => cfg.show_thinking = true,
                        "hide" => cfg.show_thinking = false,
                        _ => match parse_think(&arg) {
                            Ok(level) => cfg.think = level,
                            Err(e) => eprintln!("\x1b[33m[{e}]\x1b[0m"),
                        },
                    }
                    eprintln!("\x1b[2m[think = {}]\x1b[0m", think_label(&cfg));
                }
                "clear" => {
                    messages.truncate(1);
                    eprintln!("\x1b[2m[context cleared]\x1b[0m");
                }
                "compact" => {
                    // The model writes progress notes that replace the history; if
                    // that fails (or with the simple provider), elide old content.
                    let before = estimate_tokens(&messages);
                    if messages.len() < 3 {
                        eprintln!("\x1b[2m[compact: chưa có gì để gọn]\x1b[0m");
                        continue;
                    }
                    let mut how = "ghi chú tiến độ".to_string();
                    let tools = all_tools(Some(&mcp), true, cfg.parallel_agents > 0);
                    CANCEL.store(false, Ordering::SeqCst);
                    let summarized = cfg.provider == Provider::OpenAi && {
                        eprintln!("\x1b[2m[compact: model đang ghi lại tiến độ…]\x1b[0m");
                        match summarize_history(&client, &cfg, &tools, &mut messages) {
                            Ok(()) => true,
                            Err(e) => {
                                eprintln!("\x1b[33m[không tóm tắt được: {e}]\x1b[0m");
                                false
                            }
                        }
                    };
                    if !summarized {
                        let n = shrink_history(&mut messages, 0, 1);
                        how = format!("lược {n} tin nhắn");
                    }
                    eprintln!(
                        "\x1b[2m[compact: {how}, {} → {}]\x1b[0m",
                        fmt_k(before),
                        fmt_k(estimate_tokens(&messages))
                    );
                }
                "model" => {
                    let models = list_models(&client, &cfg);
                    if let Ok(mut cache) = MODELS.lock() {
                        *cache = models.clone();
                    }
                    if arg.is_empty() {
                        if models.is_empty() {
                            eprintln!(
                                "\x1b[33m[server không trả danh sách model — gõ /model <tên>]\x1b[0m"
                            );
                        } else {
                            let items: Vec<Choice> = models
                                .iter()
                                .map(|c| {
                                    let mark = if c.value == cfg.model { " (hiện tại)" } else { "" };
                                    Choice::new(&c.value, &format!("{}{mark}", c.note))
                                })
                                .collect();
                            let at = items.iter().position(|c| c.value == cfg.model).unwrap_or(0);
                            if let Some(i) = pick("Chọn model", &items, at) {
                                arg = items[i].value.clone();
                            }
                        }
                    }
                    if !arg.is_empty() && arg != cfg.model {
                        cfg.model = arg.clone();
                        cfg.refresh_context(&client);
                        let note = models.iter().find(|c| c.value == arg).map(|c| c.note.as_str());
                        if note.is_none() && !models.is_empty() {
                            eprintln!("\x1b[33m[{arg}: server không có model tên này — Tab để xem danh sách]\x1b[0m");
                        }
                        if note.is_some_and(|n| n.contains("chưa load")) {
                            eprintln!(
                                "\x1b[33m[{arg} chưa load: LM Studio sẽ load nó khi gửi câu đầu — \
lần đó sẽ chậm]\x1b[0m"
                            );
                        }
                    }
                    eprintln!("\x1b[2m[model = {} · ctx {}]\x1b[0m", cfg.model, fmt_k(cfg.context));
                }
                "provider" => {
                    if !arg.is_empty() {
                        cfg.switch_provider(&arg, &file);
                        cfg.refresh_context(&client);
                        if cfg.unsloth && cfg.api_key.is_none() {
                            eprintln!("\x1b[33m[unsloth: no API key — set \"api_key\" in the config or env UNSLOTH_API_KEY, then restart]\x1b[0m");
                        }
                    }
                    eprintln!(
                        "\x1b[2m[provider = {} · base = {} · model = {} · ctx {}]\x1b[0m",
                        cfg.label(),
                        cfg.base,
                        cfg.model,
                        fmt_k(cfg.context)
                    );
                    if arg.is_empty() {
                        let names = PROVIDERS.lock().map(|p| p.clone()).unwrap_or_default();
                        let list: Vec<String> = names
                            .iter()
                            .map(|n| if canon_provider(n) == cfg.name { format!("\x1b[1m{n}*\x1b[0m\x1b[2m") } else { n.clone() })
                            .collect();
                        eprintln!("\x1b[2m[providers: {} — /provider <tên> để chuyển]\x1b[0m", list.join(" · "));
                    }
                }
                "base" => {
                    if !arg.is_empty() {
                        cfg.base = arg.clone();
                    }
                    eprintln!("\x1b[2m[base = {}]\x1b[0m", cfg.base);
                }
                "yolo" => {
                    cfg.yolo = !cfg.yolo;
                    eprintln!("\x1b[2m[yolo = {}]\x1b[0m", cfg.yolo);
                }
                "jobs" => {
                    let mut words = arg.split_whitespace();
                    let action = words.next().unwrap_or("");
                    let target = words.next().unwrap_or("");
                    let id: usize = target.parse().unwrap_or(0);
                    match action {
                        "stop" if target == "all" => stop_all_jobs(),
                        "stop" => eprintln!("{}", stop_job(id)),
                        "log" => eprintln!("{}", job_output(id, 40)),
                        _ => eprintln!("\x1b[2m{}\x1b[0m", list_jobs()),
                    }
                }
                "tools" => {
                    let mut names: Vec<String> =
                        TOOL_NAMES.iter().map(|s| s.to_string()).collect();
                    names.push("spawn_agent".into());
                    names.extend(mcp.routes.keys().cloned());
                    eprintln!("\x1b[2m[tools: {}]\x1b[0m", names.join(", "));
                }
                _ => eprintln!("\x1b[33m[unknown command /{cmd} — try /help]\x1b[0m"),
            }
            continue;
        }
        cfg.refresh_context(&client); // follow a model reloaded with another context
        // "/img <path> <prompt>" attaches an image (the path may be quoted or
        // escaped, as a drop writes it); otherwise expand @file mentions and
        // attach files dropped on the terminal.
        let (text, imgs) = match line.strip_prefix("/img ") {
            Some(rest) if images_supported => {
                let tokens = shell_tokens(rest);
                let (span, path) = tokens.first().cloned().unwrap_or_default();
                (rest[span.end..].trim().to_string(), vec![path])
            }
            _ => {
                let cap = tool_cap(&cfg);
                let mut text = expand_mentions(line, cap);
                let (images, files) = dropped_files(line);
                for f in &files {
                    text.push_str(&attach_file(f, cap));
                }
                let mut imgs = Vec::new();
                for p in images {
                    if images_supported {
                        eprintln!("\x1b[2m[📎 ảnh {}]\x1b[0m", p.display());
                        imgs.push(p.to_string_lossy().into_owned());
                    } else {
                        eprintln!("\x1b[33m[bỏ qua ảnh {}: provider này không nhận ảnh]\x1b[0m", p.display());
                    }
                }
                (text, imgs)
            }
        };
        match user_message(&text, &imgs) {
            Ok(msg) => messages.push(msg),
            Err(e) => {
                eprintln!("\x1b[31merror: {e}\x1b[0m");
                continue;
            }
        }
        // Esc Esc stops the turn; keys typed meanwhile come back in the prompt.
        let watch = KeyWatch::start();
        let result = run_turn(&client, &cfg, Some(&mut mcp), &mut messages, true);
        drop(watch);
        print_stats();
        if let Err(e) = result {
            eprintln!("\x1b[31merror: {e}\x1b[0m");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_providers_in_one_section() {
        let file = json!({
            "provider": "lmstudio", "reasoning_effort": "low",
            "providers": {
                "lmstudio": {"base_url": "http://localhost:1234/v1", "model": "lm"},
                "unsloth": {"api_key": "k", "base_url": "http://127.0.0.1:8888/v1", "model": "un"}
            }
        });
        let mut c = Config::resolve(&Cli::parse_from(["mini-agent"]), &file);
        assert_eq!((c.name.as_str(), c.base.as_str(), c.model.as_str()), ("lmstudio", "http://localhost:1234/v1", "lm"));
        assert_eq!(c.think.as_deref(), Some("low"));
        assert!(c.effective_key().is_none());
        c.switch_provider("unsloth", &file);
        assert!(c.unsloth && c.model == "un" && c.effective_key().as_deref() == Some("k"));
        c.switch_provider("lmstudio", &file);
        assert!(!c.unsloth && c.model == "lm" && c.effective_key().is_none());
    }

    #[test]
    fn custom_provider_from_providers_section() {
        let file = json!({
            "provider": "openai", "base_url": "http://localhost:1234/v1", "model": "lm",
            "providers": {"Splash": {"base_url": "http://127.0.0.1:8000/v1", "model": "sp", "api_key": "k"}}
        });
        assert_eq!(provider_names(&file), ["Splash", "openai", "unsloth", "simple"]);
        let cli = Cli::parse_from(["mini-agent", "--provider", "splash"]);
        let c = Config::resolve(&cli, &file);
        assert_eq!((c.name.as_str(), c.base.as_str(), c.model.as_str()), ("splash", "http://127.0.0.1:8000/v1", "sp"));
        assert_eq!(c.effective_key().as_deref(), Some("k"));
        let mut c2 = Config::resolve(&Cli::parse_from(["mini-agent"]), &file);
        assert_eq!((c2.name.as_str(), c2.base.as_str()), ("openai", "http://localhost:1234/v1"));
        assert!(c2.effective_key().is_none());
        c2.switch_provider("splash", &file);
        assert_eq!((c2.name.as_str(), c2.model.as_str()), ("splash", "sp"));
        c2.switch_provider("openai", &file);
        assert_eq!((c2.base.as_str(), c2.model.as_str()), ("http://localhost:1234/v1", "lm"));
        assert!(c2.effective_key().is_none());
    }

    use super::*;

    /// Paths as terminals paste them on drag-and-drop are found and unescaped.
    #[test]
    fn dropped_paths() {
        let dir = std::env::temp_dir().join("mini-agent-drop-test");
        std::fs::create_dir_all(&dir).unwrap();
        let shot = dir.join("Screenshot 2026-12-08 at 10.15.32\u{202f}AM.png");
        let spaced = dir.join("My File.txt");
        for p in [&shot, &spaced] {
            std::fs::write(p, "x\n").unwrap();
        }
        let d = dir.display();
        // Terminal.app / iTerm2 style: spaces escaped, the U+202F left as is.
        let line = format!("xem {d}/Screenshot\\ 2026-12-08\\ at\\ 10.15.32\u{202f}AM.png nhé");
        assert_eq!(dropped_files(&line), (vec![shot.clone()], vec![]));
        // VS Code style: quoted; and two files at once.
        let line = format!("'{}' \"{}\" so sánh", shot.display(), spaced.display());
        assert_eq!(dropped_files(&line), (vec![shot.clone()], vec![spaced.clone()]));
        // file:// URL with %20.
        let line = format!("file://{}", spaced.display().to_string().replace(' ', "%20"));
        assert_eq!(dropped_files(&line), (vec![], vec![spaced.clone()]));
        // Not attached: relative paths, missing files, directories, ordinary text.
        let line = format!("src/main.rs /no/such/file.png {d} don't \\d+ 'abc");
        assert_eq!(dropped_files(&line), (vec![], vec![]));
        // Token spans point back into the original line.
        let toks = shell_tokens("a 'b c' d\\ e");
        let got: Vec<_> = toks.iter().map(|(r, t)| (r.clone(), t.as_str())).collect();
        assert_eq!(got, vec![(0..1, "a"), (2..7, "b c"), (8..12, "d e")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn numbered_prefixes_are_stripped() {
        assert_eq!(strip_line_numbers("  12| a\n  13|     b\n").unwrap(), "a\n    b\n");
        assert!(strip_line_numbers("plain text").is_none());
    }

    #[test]
    fn fuzzy_edit_keeps_the_files_indentation() {
        let file = "def f():\n    if x:\n        return 1\n    return 2\n";
        // the whole block is shifted by 2 columns relative to the file
        let got = fuzzy_replace(file, "  if x:\n      return 1", "  if y:\n      return 3").unwrap();
        assert_eq!(got, "def f():\n    if y:\n        return 3\n    return 2\n");
    }

    #[test]
    fn fuzzy_edit_refuses_ambiguous_matches() {
        assert!(fuzzy_replace("a\n b\na\n b\n", "a\nb", "z").is_none());
    }

    #[test]
    fn missing_text_gets_a_hint_with_line_numbers() {
        let h = nearest_hint("x = 1\ndef tax(total, rate=0.1):\n    pass\n", "def tax(total, rate=0.5):");
        assert!(h.contains("2| def tax"), "{h}");
    }

    #[test]
    fn read_file_numbers_lines() {
        let p = std::env::temp_dir().join("ma_read_test.txt");
        std::fs::write(&p, "a\nb\nc\n").unwrap();
        let out = read_file_part(p.to_str().unwrap(), 2, 1, 10_000);
        assert!(out.starts_with("   2| b\n[lines 2-2 of 3; call read_file with offset=3"), "{out}");
    }
}
