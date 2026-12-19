use std::ffi::OsStr;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

/// Logs `$GH_HOST $*` per call and keeps the repository's state, the login and its
/// organizations in `$GH_STATE`.
#[allow(dead_code)]
pub const FAKE_GH: &str = r##"#!/bin/sh
printf '%s %s\n' "$GH_HOST" "$*" >> "$GH_ARGS_LOG"
case "$1 $2" in
  "auth status")
    if [ -e "$GH_STATE/offline" ]; then
      printf '%s\n' "error connecting to api.github.com" >&2
      exit 1
    fi
    if [ -e "$GH_STATE/logged-out" ]; then
      printf '%s\n' "You are not logged into any GitHub hosts. To log in, run: gh auth login" >&2
      exit 1
    fi
    ;;
  "repo view")
    # The tests' PATH has no `sleep`, so the hold loops call /bin/sleep by absolute path.
    # Stands in for a slow lookup until the test removes the hold-view file.
    while [ -e "$GH_STATE/hold-view" ]; do /bin/sleep 0.05; done
    if [ -e "$GH_STATE/free" ] && [ "$3" = "$(cat "$GH_STATE/free")" ]; then
      printf '%s\n' "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2
      exit 1
    fi
    if [ -e "$GH_STATE/broken" ] && [ "$3" = "$(cat "$GH_STATE/broken")" ]; then
      printf '%s\n' "HTTP 502: Bad Gateway (https://api.github.com/graphql)" >&2
      exit 1
    fi
    # A path listed in readable answers even while `missing` makes every other path not found.
    if [ -e "$GH_STATE/missing" ] && [ ! -e "$GH_STATE/created" ] && ! { [ -e "$GH_STATE/readable" ] && grep -qx -- "$3" "$GH_STATE/readable"; }; then
      printf '%s\n' "GraphQL: Could not resolve to a Repository with the name '$3'. (repository)" >&2
      exit 1
    fi
    # A `from to` line in redirects stands in for GitHub redirecting a former name.
    name=""
    if [ -e "$GH_STATE/redirects" ]; then
      while read -r from to; do [ "$from" = "$3" ] && name="$to"; done < "$GH_STATE/redirects"
    fi
    printf '{"nameWithOwner":"%s","isArchived":%s,"visibility":"%s"}\n' "${name:-$3}" "$(cat "$GH_STATE/archived")" "$(cat "$GH_STATE/visibility")"
    ;;
  "repo archive")
    if [ -e "$GH_STATE/archive-fails" ]; then
      printf '%s\n' "HTTP 403: Must have admin rights to Repository." >&2
      exit 1
    fi
    if [ -e "$GH_STATE/archive-fails-silently" ]; then
      exit 1
    fi
    # Stands in for a slow GitHub until the test removes the hold file.
    while [ -e "$GH_STATE/hold" ]; do /bin/sleep 0.05; done
    printf 'true' > "$GH_STATE/archived"
    ;;
  "repo unarchive") printf 'false' > "$GH_STATE/archived" ;;
  "repo edit") printf '%s' "$5" | tr 'a-z' 'A-Z' > "$GH_STATE/visibility" ;;
  "repo create")
    while [ -e "$GH_STATE/hold-create" ]; do /bin/sleep 0.05; done
    # Stands in for --source DIR --remote origin --push.
    source=""; previous=""
    for arg in "$@"; do
      [ "$previous" = "--source" ] && source="$arg"
      previous="$arg"
    done
    if [ -e "$GH_STATE/push-fails" ]; then
      : > "$GH_STATE/created"
      printf '%s\n' "failed to run git: rejected push" >&2
      exit 1
    fi
    if [ -n "$source" ]; then
      git -C "$source" remote add origin "git@github.com:$3.git" || exit 1
      git -C "$source" push --quiet origin HEAD || exit 1
    fi
    ;;
  "api graphql")
    # The catalog pages, or none.
    if [ -e "$GH_STATE/catalog" ]; then cat "$GH_STATE/catalog"; else printf '[]\n'; fi
    ;;
  "api user")
    # The login, `org` unless `user` names another; `owners-fails` holds gh's error instead.
    # Stands in for a slow GitHub until the test removes the hold-owners file.
    while [ -e "$GH_STATE/hold-owners" ]; do /bin/sleep 0.05; done
    if [ -e "$GH_STATE/owners-fails" ]; then cat "$GH_STATE/owners-fails" >&2; exit 1; fi
    if [ -e "$GH_STATE/user" ]; then cat "$GH_STATE/user"; else printf 'org\n'; fi
    ;;
  "api user/orgs")
    # One organization per line, none without `orgs`.
    if [ -e "$GH_STATE/orgs" ]; then cat "$GH_STATE/orgs"; fi
    ;;
  "api --hostname")
    printf 'HTTP/2.0 200 OK\r\n'
    [ -e "$GH_STATE/scopes" ] && printf 'X-Oauth-Scopes: %s\r\n' "$(cat "$GH_STATE/scopes")"
    printf '\r\n{"login":"org"}\n'
    ;;
  "repo delete")
    while [ -e "$GH_STATE/hold" ]; do /bin/sleep 0.05; done
    if [ -e "$GH_STATE/fail-delete" ]; then
      printf '%s\n' "HTTP 403: Must have admin rights to Repository." >&2
      exit 1
    fi
    : > "$GH_STATE/deleted"
    # Stands in for work arriving in the checkout while GitHub deletes.
    if [ -e "$GH_STATE/dirty-on-delete" ]; then : > "$(cat "$GH_STATE/dirty-on-delete")"; fi
    ;;
  "repo rename")
    if [ -e "$GH_STATE/fail-rename" ]; then
      printf '%s\n' "HTTP 403: Must have admin rights to Repository." >&2
      exit 1
    fi
    : > "$GH_STATE/renamed"
    # Stands in for something changing locally while GitHub renames.
    if [ -e "$GH_STATE/on-rename" ]; then eval "$(cat "$GH_STATE/on-rename")"; fi
    ;;
  *) printf 'unexpected gh call: %s\n' "$*" >&2; exit 1 ;;
esac
"##;

/// Puts the fake `gh` into `<dir>/bin` and its repository state into `<dir>/state`: not
/// archived, private. Returns both directories.
#[cfg(unix)]
#[allow(dead_code)]
pub fn install_fake_gh(dir: &Path) -> (PathBuf, PathBuf) {
    let bin = dir.join("bin");
    let state = dir.join("state");
    for directory in [&bin, &state] {
        std::fs::create_dir_all(directory).expect("create fake gh directory");
    }
    write_stub(&bin.join("gh"), FAKE_GH).expect("write fake gh");
    std::fs::write(state.join("archived"), "false").expect("write fake gh state");
    std::fs::write(state.join("visibility"), "PRIVATE").expect("write fake gh state");
    (bin, state)
}

/// Logs its arguments per call to `$REX_ARGS_LOG`, keeps one file per session under
/// `$REX_STATE/sessions` and the last create script in `$REX_STATE/script.lua`. Its replies,
/// errors and exit codes follow captures from a real Rex, except `bad-list`'s invented `{}` and
/// the replies of `session rename`. A
/// file in `$REX_STATE` switches a mode: `offline` (each refused call is also logged to
/// `$REX_STATE/answered`), `create-fails`, `slow-create`, `hold-create` (create waits until a
/// `release` file appears), `bad-list`, `destroy-fails`, `hold-destroy` (destroy writes
/// `destroy-held`, then waits until a `release-destroy` file appears), `rename-fails`, `vanished` (destroy answers that the
/// session is gone while the list still shows it), `no-app`. The file `owner` holds the client
/// that owns every block; without it no block is found.
#[allow(dead_code)]
pub const FAKE_REX: &str = r##"#!/bin/sh
printf '%s\n' "$*" >> "$REX_ARGS_LOG"
[ "$1" = "--autostart=false" ] && shift
[ "$1" = "--timeout" ] && shift 2
if [ -e "$REX_STATE/offline" ]; then
  printf '%s\n' "Error: no Rex server is running at $REX_STATE/server.sock, and autostart is disabled" >&2
  printf '%s\n' "$*" >> "$REX_STATE/answered"
  exit 4
fi
sessions="$REX_STATE/sessions"
mkdir -p "$sessions"
case "$1 $2 $3" in
  "do - --json")
    cat > "$REX_STATE/script.lua"
    if [ -e "$REX_STATE/create-fails" ]; then
      printf '%s\n' 'Error: stdin:4: session.create: stream response "control-3" failed: initial_windows[1]: block flavor not found: "com.example.nonexistent.flavor" (status=404 code=not_found)' >&2
      exit 1
    fi
    [ -e "$REX_STATE/slow-create" ] && /bin/sleep 1
    if [ -e "$REX_STATE/hold-create" ]; then
      while [ ! -e "$REX_STATE/release" ]; do /bin/sleep 0.05; done
    fi
    n=$(( $(cat "$REX_STATE/counter" 2>/dev/null || printf 0) + 1 ))
    printf '%s' "$n" > "$REX_STATE/counter"
    : > "$sessions/$n"
    # One window per layout, one block per pane in it, pretty-printed like `rex do --json`.
    printf '{\n  "initial_windows": ['
    rest="$5"; window=0; comma=""
    while :; do
      case "$rest" in *'"layout":'*) ;; *) break ;; esac
      rest="${rest#*\"layout\":}"
      window=$((window + 1))
      count=$(printf '%s' "${rest%%\"layout\":*}" | grep -o '"block":' | grep -c .)
      printf '%s\n    {\n      "block_ids": [' "$comma"
      block=0; separator=""
      while [ "$block" -lt "$count" ]; do
        block=$((block + 1))
        printf '%s\n        "block:%s-%s-%s"' "$separator" "$n" "$window" "$block"
        separator=","
      done
      printf '\n      ],\n      "revision": %s,\n      "window_id": "window:%s-%s"\n    }' "$window" "$n" "$window"
      comma=","
    done
    printf '\n  ],\n  "session_id": "session:%s"\n}\n' "$n"
    ;;
  "api call session.list")
    if [ -e "$REX_STATE/bad-list" ]; then printf '{}\n'; exit 0; fi
    printf '{"sessions":['
    separator=""
    for file in "$sessions"/*; do
      [ -e "$file" ] || continue
      n="${file##*/}"
      printf '%s{"session_id":"session:%s","label":"session %s"}' "$separator" "$n" "$n"
      separator=","
    done
    printf ']}\n'
    ;;
  "api call session.destroy")
    id="${4#*\"session_id\":\"}"; id="${id%%\"*}"
    if [ -e "$REX_STATE/hold-destroy" ]; then
      : > "$REX_STATE/destroy-held"
      while [ ! -e "$REX_STATE/release-destroy" ]; do /bin/sleep 0.05; done
    fi
    if [ -e "$REX_STATE/destroy-fails" ]; then
      printf '%s\n' 'Error: stream response "control-1" failed: internal error (status=500 code=internal)' >&2
      exit 1
    fi
    if [ -e "$REX_STATE/vanished" ] || [ ! -e "$sessions/${id#session:}" ]; then
      printf 'Error: stream response "control-1" failed: session %s not found (status=404 code=session_not_found)\n' "$id" >&2
      exit 3
    fi
    /bin/rm "$sessions/${id#session:}"
    printf '{}\n'
    ;;
  "api call client.list")
    if [ -e "$REX_STATE/no-app" ]; then printf '{"clients":[]}\n'; exit 0; fi
    printf '{"clients":['
    printf '{"client_id":"client:old","info":{"kind":"app"},"connected_at":"2026-11-20T08:00:00.000001+01:00","connection_state":"connected","session_ids":[]},'
    printf '{"client_id":"client:lost","info":{"kind":"app"},"connected_at":"2026-11-20T10:00:00.000001+01:00","connection_state":"lost","session_ids":[]},'
    printf '{"client_id":"client:app","info":{"kind":"app"},"connected_at":"2026-11-20T09:00:00.000001+01:00","connection_state":"connected","session_ids":[]}'
    printf ']}\n'
    ;;
  "api call client.perform") printf '{"performed_by":"client:app"}\n' ;;
  "block inspect --json")
    if [ ! -e "$REX_STATE/owner" ]; then
      printf 'Error: block target "%s" not found\n' "$5" >&2
      exit 3
    fi
    printf '{"session_id":"session:pane","block":{"block_id":"%s","owner":"%s"}}\n' "$5" "$(cat "$REX_STATE/owner")"
    ;;
  "session rename --")
    if [ -e "$REX_STATE/rename-fails" ]; then
      printf '%s\n' 'Error: stream response "control-1" failed: internal error (status=500 code=internal)' >&2
      exit 1
    fi
    if [ ! -e "$sessions/${4#session:}" ]; then
      printf 'Error: stream response "control-1" failed: session %s not found (status=404 code=session_not_found)\n' "$4" >&2
      exit 3
    fi
    printf 'Renamed %s\n' "$4"
    ;;
  *) printf 'Error: unexpected rex call: %s\n' "$*" >&2; exit 2 ;;
esac
"##;

/// Puts the fake `rex` into `<dir>/bin` and its state into `<dir>/state`. Returns both
/// directories.
#[cfg(unix)]
#[allow(dead_code)]
pub fn install_fake_rex(dir: &Path) -> (PathBuf, PathBuf) {
    let bin = dir.join("bin");
    let state = dir.join("state");
    for directory in [&bin, &state] {
        std::fs::create_dir_all(directory).expect("create fake rex directory");
    }
    write_stub(&bin.join("rex"), FAKE_REX).expect("write fake rex");
    (bin, state)
}

/// The shell program behind every stub: it sources the stub's script from `<its own name>.stub`.
#[cfg(unix)]
const STUB_RUNNER: &str = "#!/bin/sh\n. \"$0.stub\"\n";

/// Turns the script already written at `path` into an executable stub. The script moves to
/// `<path>.stub` and `path` becomes a symlink to one shared runner that sources it, so the script
/// behaves as if it ran directly. A `path` that is already a symlink is left alone.
///
/// On macOS the first run of each new executable file queues machine-wide under parallel tests,
/// so stubs share one runner that has already run. To change a stub's script, write `<path>.stub`: the
/// runner is read-only.
#[cfg(unix)]
#[allow(dead_code)]
pub fn make_stub(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_symlink() {
        return Ok(());
    }
    std::fs::rename(path, stub_script(path))?;
    std::os::unix::fs::symlink(stub_runner(), path)
}

/// Writes `script` as the executable stub `path`, also when `path` is already a stub. A regular
/// file at `path` is replaced by the stub.
#[cfg(unix)]
#[allow(dead_code)]
pub fn write_stub(path: &Path, script: &str) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|metadata| !metadata.is_symlink()) {
        std::fs::remove_file(path)?;
    }
    std::fs::write(stub_script(path), script)?;
    match std::os::unix::fs::symlink(stub_runner(), path) {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

#[cfg(unix)]
fn stub_script(path: &Path) -> PathBuf {
    let mut script = path.as_os_str().to_owned();
    script.push(".stub");
    PathBuf::from(script)
}

/// Makes `link` run the stub at `stub`, as a symlink to it would for an ordinary executable.
#[cfg(unix)]
#[allow(dead_code)]
pub fn link_stub(stub: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(stub_script(stub), stub_script(link))?;
    std::os::unix::fs::symlink(stub_runner(), link)
}

#[cfg(unix)]
fn stub_runner() -> &'static Path {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::os::unix::fs::PermissionsExt;
    static RUNNER: OnceLock<PathBuf> = OnceLock::new();
    RUNNER.get_or_init(|| {
        let mut hasher = DefaultHasher::new();
        STUB_RUNNER.hash(&mut hasher);
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let runner = directory.join(format!("stub-runner-{:016x}", hasher.finish()));
        if !runner.exists() {
            // Parallel test processes may all get here. The hard link lets exactly one file win
            // and nobody ever runs a half-written one.
            std::fs::create_dir_all(&directory).expect("create the stub runner directory");
            let staged = directory.join(format!(".stub-runner-{}", std::process::id()));
            let _ = std::fs::remove_file(&staged);
            std::fs::write(&staged, STUB_RUNNER).expect("write the stub runner");
            // Read-only: a write through a stub symlink would otherwise change the runner that
            // every stub shares.
            std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o555))
                .expect("make the stub runner executable");
            let linked = std::fs::hard_link(&staged, &runner);
            std::fs::remove_file(&staged).expect("remove the staged stub runner");
            if let Err(error) = linked {
                assert!(
                    error.kind() == std::io::ErrorKind::AlreadyExists,
                    "publish the stub runner: {error}"
                );
            }
            // Its first run happens here, once; without a `.stub` it exits at once with an error.
            let _ = std::process::Command::new(&runner)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        runner
    })
}

static OUTBOUND_TRIPWIRE: OnceLock<OutboundTripwire> = OnceLock::new();

struct OutboundTripwire {
    proxy_url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl OutboundTripwire {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind outbound tripwire");
        let proxy_url = format!(
            "http://{}",
            listener.local_addr().expect("tripwire address")
        );
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut bytes = [0_u8; 4096];
                let length = stream.read(&mut bytes).unwrap_or(0);
                recorded
                    .lock()
                    .expect("tripwire requests")
                    .push(String::from_utf8_lossy(&bytes[..length]).into_owned());
                let _ = stream.write_all(
                    b"HTTP/1.1 502 Lager outbound network tripwire\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        Self {
            proxy_url,
            requests,
        }
    }
}

pub fn lager(home: &Path, config: &Path) -> Command {
    lager_with_path(home, config, None)
}

pub fn lager_with_path(home: &Path, config: &Path, extra_path: Option<&Path>) -> Command {
    let mut command = isolated_command(env!("CARGO_BIN_EXE_lager"), home, config, extra_path);
    command.args(["--config", config.to_str().expect("UTF-8 config path")]);
    command
}

#[allow(dead_code)]
pub fn lager_with_exact_path(home: &Path, config: &Path, path: &Path) -> Command {
    let mut command = lager(home, config);
    command.env("PATH", path);
    command
}

/// Runs `command` with stdin and stderr on a terminal, so it may ask; stdout stays a pipe.
/// The terminal's text comes back as stderr, with `\r\n` read as `\n`. Nothing answers on the
/// terminal, so a command still running after 30 s fails the test.
#[cfg(unix)]
#[allow(dead_code)]
pub fn terminal_output(mut command: Command) -> std::process::Output {
    use std::process::Stdio;
    let pty = rustix_openpty::openpty(None, None).expect("open a terminal");
    let mut controller = std::fs::File::from(pty.controller);
    let terminal = std::fs::File::from(pty.user);
    command
        .env("TERM", "xterm")
        .stdin(Stdio::from(
            terminal.try_clone().expect("terminal for stdin"),
        ))
        .stdout(Stdio::piped())
        .stderr(Stdio::from(terminal));
    let mut child = command.spawn().expect("start in a terminal");
    drop(command);
    let mut stdout = child.stdout.take().expect("stdout pipe");
    let output = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let reader = thread::spawn(move || {
        let mut text = Vec::new();
        let mut buffer = [0_u8; 4096];
        // The terminal ends with EOF or EIO once the last process holding it exits.
        while let Ok(length @ 1..) = controller.read(&mut buffer) {
            text.extend_from_slice(&buffer[..length]);
        }
        text
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let status = loop {
        if let Some(status) = child.try_wait().expect("poll the command") {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the command ran past 30 s on the terminal; it may be waiting for an answer");
        }
        thread::sleep(std::time::Duration::from_millis(20));
    };
    let text = reader.join().expect("terminal reader");
    std::process::Output {
        status,
        stdout: output.join().expect("stdout reader"),
        stderr: String::from_utf8_lossy(&text)
            .replace("\r\n", "\n")
            .into_bytes(),
    }
}

#[allow(dead_code)]
pub fn external(scope: &Path, program: impl AsRef<OsStr>) -> Command {
    let home = scope.join(".lager-command-home");
    let config = scope.join(".lager-command-config.toml");
    isolated_command(program, &home, &config, None)
}

fn isolated_command(
    program: impl AsRef<OsStr>,
    home: &Path,
    config: &Path,
    extra_path: Option<&Path>,
) -> Command {
    let cache = config
        .parent()
        .expect("config parent")
        .join("lager-test-cache");
    let xdg = config.parent().expect("config parent").join("xdg");
    let path = match extra_path {
        Some(extra) => std::env::join_paths([extra, controlled_tools()]).expect("test PATH"),
        None => controlled_tools().as_os_str().to_owned(),
    };
    let tripwire = OUTBOUND_TRIPWIRE.get_or_init(OutboundTripwire::start);
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("HOME", home)
        .env("LAGER_CONFIG", config)
        .env("LAGER_CACHE_DIR", cache)
        .env("XDG_CACHE_HOME", xdg.join("cache"))
        .env("XDG_CONFIG_HOME", xdg.join("config"))
        .env("PATH", path)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", false_command())
        .env("SSH_ASKPASS", false_command())
        .env("GIT_SSH_COMMAND", false_command())
        .env("GH_PROMPT_DISABLED", "1")
        .env("HTTP_PROXY", &tripwire.proxy_url)
        .env("HTTPS_PROXY", &tripwire.proxy_url)
        .env("ALL_PROXY", &tripwire.proxy_url)
        .env("NO_PROXY", "127.0.0.1,localhost,::1")
        .env("http_proxy", &tripwire.proxy_url)
        .env("https_proxy", &tripwire.proxy_url)
        .env("all_proxy", &tripwire.proxy_url)
        .env("no_proxy", "127.0.0.1,localhost,::1");
    command
}

#[allow(dead_code)]
pub fn clear_outbound_requests() {
    OUTBOUND_TRIPWIRE
        .get_or_init(OutboundTripwire::start)
        .requests
        .lock()
        .expect("tripwire requests")
        .clear();
}

#[allow(dead_code)]
pub fn outbound_requests() -> Vec<String> {
    OUTBOUND_TRIPWIRE
        .get_or_init(OutboundTripwire::start)
        .requests
        .lock()
        .expect("tripwire requests")
        .clone()
}

#[allow(dead_code)]
pub fn real_tool(name: impl AsRef<OsStr>) -> PathBuf {
    controlled_tools().join(name.as_ref())
}

/// The directory of links to the real tools that every test's PATH ends with. It lives in the
/// target's tmp directory under a name derived from the tools it links, so all test processes
/// share one and none leaves a directory behind.
fn controlled_tools() -> &'static Path {
    use std::hash::{DefaultHasher, Hash, Hasher};
    static TOOLS: OnceLock<PathBuf> = OnceLock::new();
    TOOLS.get_or_init(|| {
        // Git's own shell helpers (not Lager) require this explicit utility set.
        let tools: Vec<(&str, PathBuf)> = [
            "git", "basename", "cat", "cut", "dirname", "expr", "grep", "mkdir", "sed", "tr",
            "uname",
        ]
        .into_iter()
        .filter_map(|tool| find_tool(tool).map(|source| (tool, source)))
        .collect();
        let mut hasher = DefaultHasher::new();
        tools.hash(&mut hasher);
        let directory = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let shared = directory.join(format!("controlled-tools-{:016x}", hasher.finish()));
        if !shared.exists() {
            // Parallel test processes may all get here. The rename lets exactly one directory win
            // and nobody ever sees a half-filled one.
            std::fs::create_dir_all(&directory).expect("create the controlled tools directory");
            let staged = directory.join(format!(".controlled-tools-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&staged);
            std::fs::create_dir(&staged).expect("stage the controlled tools");
            for (tool, source) in &tools {
                link_tool(source, &staged.join(tool));
            }
            if let Err(error) = std::fs::rename(&staged, &shared) {
                let _ = std::fs::remove_dir_all(&staged);
                assert!(shared.exists(), "publish the controlled tools: {error}");
            }
        }
        shared
    })
}

fn find_tool(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join(name))
            .find(|candidate| candidate.is_file())
    })
}

#[cfg(unix)]
fn link_tool(source: &Path, destination: &Path) {
    std::os::unix::fs::symlink(source, destination).expect("link controlled tool");
}

#[cfg(windows)]
fn link_tool(source: &Path, destination: &Path) {
    std::fs::copy(source, destination).expect("copy controlled tool");
}

#[cfg(unix)]
fn null_device() -> &'static str {
    "/dev/null"
}

#[cfg(windows)]
fn null_device() -> &'static str {
    "NUL"
}

#[cfg(unix)]
fn false_command() -> &'static str {
    "/usr/bin/false"
}

#[cfg(windows)]
fn false_command() -> &'static str {
    "cmd /c exit 1"
}
