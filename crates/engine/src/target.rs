//! Where to connect: `DOCKER_HOST`, the current Docker context, the rootless
//! socket, then `/var/run/docker.sock`. fast-docker is listed, never picked by default.
//! Docker's own config is only read.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::EngineError;
use crate::daemon::Os;

pub(crate) const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(5);

#[cfg(test)]
std::thread_local! {
    static META_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn read_meta_file(path: &Path) -> Option<String> {
    #[cfg(test)]
    META_READS.with(|c| c.set(c.get() + 1));
    std::fs::read_to_string(path).ok()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsFiles {
    pub ca: PathBuf,
    pub cert: PathBuf,
    pub key: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectTarget {
    /// A Docker host URL such as `unix:///var/run/docker.sock` or `tcp://host:2375`.
    pub host: String,
    /// Where this target came from, for display ("DOCKER_HOST", "context: foo", ...).
    pub source: String,
    /// The context it is, as listed by [`list_contexts`]: a Docker context, `default`
    /// or [`ROOTLESS_CONTEXT`]. `None` for `DOCKER_HOST`.
    pub context: Option<String>,
    /// Client/CA certificates when TLS verification is enabled for this target.
    pub tls: Option<TlsFiles>,
}

impl ConnectTarget {
    /// Whether the app can reach a host of this scheme (it cannot use ssh).
    pub(crate) fn is_supported_scheme(host: &str) -> bool {
        !host.starts_with("ssh://")
    }

    pub fn socket_path(&self) -> Option<PathBuf> {
        self.host.strip_prefix("unix://").map(PathBuf::from)
    }

    /// Distinguishes a missing socket from a socket this user may not open,
    /// before handing the host to bollard (whose errors blur the two).
    pub(crate) async fn preflight(&self) -> Result<(), EngineError> {
        self.preflight_with_timeout(PREFLIGHT_TIMEOUT).await
    }

    pub(crate) async fn preflight_with_timeout(
        &self,
        timeout: Duration,
    ) -> Result<(), EngineError> {
        if !Self::is_supported_scheme(&self.host) {
            return Err(EngineError::Local(format!(
                "SSH Docker endpoint {} is not supported; use a unix:// or tcp:// context.",
                self.host
            )));
        }
        let Some(path) = self.socket_path() else {
            return Ok(());
        };
        match tokio::time::timeout(timeout, tokio::net::UnixStream::connect(&path)).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                Err(EngineError::PermissionDenied(path))
            }
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(EngineError::SocketMissing(path))
            }
            Ok(Err(e)) => Err(EngineError::Transport(format!("{}: {e}", path.display()))),
            Err(_) => Err(EngineError::Transport(format!(
                "{}: connection timed out",
                path.display()
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextEntry {
    pub name: String,
    pub host: String,
    /// The context the docker CLI would use now (never while `DOCKER_HOST` is set).
    pub current: bool,
    /// Whether the app can reach its host (not over ssh).
    pub supported: bool,
    pub tls: Option<TlsFiles>,
}

pub(crate) struct TargetEnv<'a> {
    pub docker_host: Option<&'a str>,
    pub docker_context: Option<&'a str>,
    pub docker_tls_verify: bool,
    pub docker_cert_path: Option<&'a Path>,
    pub config_dir: Option<&'a Path>,
    pub xdg_runtime_dir: Option<&'a Path>,
    pub system_socket: &'a Path,
    pub fast_docker_socket: Option<&'a Path>,
}

fn env_docker_config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DOCKER_CONFIG") {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".docker"))
}

fn tls_files_in(dir: &Path) -> Option<TlsFiles> {
    let ca = dir.join("ca.pem");
    ca.is_file().then(|| TlsFiles {
        ca,
        cert: dir.join("cert.pem"),
        key: dir.join("key.pem"),
    })
}

fn current_context_name(config_dir: &Path, env_context: Option<&str>) -> Option<String> {
    if let Some(name) = env_context.filter(|s| !s.is_empty()) {
        return Some(name.to_owned());
    }
    let raw = std::fs::read_to_string(config_dir.join("config.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get("currentContext")?.as_str().map(str::to_owned)
}

/// A stored context: `contexts/meta/<hex>/meta.json`, its TLS files under
/// `contexts/tls/<hex>/docker` (`<hex>` is the SHA-256 of its name).
struct StoredContext {
    /// The name in the file, if it has one.
    name: Option<String>,
    host: String,
    tls: Option<TlsFiles>,
}

fn read_stored_context(config_dir: &Path, hex: &str) -> Option<StoredContext> {
    let meta = config_dir.join("contexts/meta").join(hex).join("meta.json");
    let raw = read_meta_file(&meta)?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let name = v.get("Name").and_then(|n| n.as_str()).map(str::to_owned);
    let host = v.pointer("/Endpoints/docker/Host")?.as_str()?.to_owned();
    let skip_tls = v
        .pointer("/Endpoints/docker/SkipTLSVerify")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let tls = (!skip_tls)
        .then(|| config_dir.join("contexts/tls").join(hex).join("docker"))
        .and_then(|d| tls_files_in(&d));
    Some(StoredContext { name, host, tls })
}

/// The host and TLS files of context `name`, read from its one file.
fn context_meta(config_dir: &Path, name: &str) -> Option<(String, Option<TlsFiles>)> {
    let digest = Sha256::digest(name.as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    let stored = read_stored_context(config_dir, &hex)?;
    if stored.name.as_deref().is_some_and(|n| n != name) {
        return None;
    }
    Some((stored.host, stored.tls))
}

/// Whether `DOCKER_HOST` overrides every context.
fn host_override(env: &TargetEnv<'_>) -> bool {
    env.docker_host.is_some_and(|h| !h.is_empty())
}

/// The name of the context the docker CLI would use (`default` when none is set).
fn current_context(env: &TargetEnv<'_>) -> String {
    env.config_dir
        .and_then(|d| current_context_name(d, env.docker_context))
        .unwrap_or_else(|| "default".into())
}

fn default_entry(env: &TargetEnv<'_>, current: &str) -> ContextEntry {
    ContextEntry {
        name: "default".into(),
        host: format!("unix://{}", env.system_socket.display()),
        current: !host_override(env) && current == "default",
        supported: true,
        tls: None,
    }
}

/// The rootless entry, when its socket exists. Never current: the CLI does not know it.
fn rootless_entry(env: &TargetEnv<'_>) -> Option<ContextEntry> {
    Some(ContextEntry {
        name: ROOTLESS_CONTEXT.into(),
        host: rootless_socket_in(env.xdg_runtime_dir)?,
        current: false,
        supported: true,
        tls: None,
    })
}

/// Where rootless Docker puts its socket.
pub(crate) fn rootless_socket_path(xdg_runtime_dir: &Path) -> PathBuf {
    xdg_runtime_dir.join("docker.sock")
}

fn rootless_socket_in(xdg_runtime_dir: Option<&Path>) -> Option<String> {
    let p = rootless_socket_path(xdg_runtime_dir?);
    p.exists().then(|| format!("unix://{}", p.display()))
}

/// The fast-docker entry, on the systems fast-docker runs on. Never current: the CLI does not know it.
fn fast_docker_entry(env: &TargetEnv<'_>) -> Option<ContextEntry> {
    Some(ContextEntry {
        name: FAST_DOCKER_CONTEXT.into(),
        host: format!("unix://{}", env.fast_docker_socket?.display()),
        current: false,
        supported: true,
        tls: None,
    })
}

/// The context this crate adds for fast-docker's Engine API socket.
/// The docker CLI does not know it: it is listed and found only here.
pub const FAST_DOCKER_CONTEXT: &str = "fast-docker (local)";

/// The default `--socket` of `fast-docker system service` on Linux.
pub(crate) const FAST_DOCKER_SYSTEM_SOCKET_PATH: &str = "/var/run/fast-docker.sock";

/// The socket `fast-docker machine start` serves on macOS.
pub(crate) fn fast_docker_machine_socket_path(home: &Path) -> PathBuf {
    home.join(".fast-docker/docker.sock")
}

/// Where fast-docker serves the Engine API on `os`: the machine's socket on macOS, the
/// default `system service` socket on Linux. Listed whether or not fast-docker is running,
/// so it can be picked in Settings before fast-docker is set up.
pub(crate) fn fast_docker_socket_for(os: Os, home: Option<&Path>) -> Option<PathBuf> {
    match os {
        Os::MacOs => home.map(fast_docker_machine_socket_path),
        Os::Linux => Some(PathBuf::from(FAST_DOCKER_SYSTEM_SOCKET_PATH)),
    }
}

/// The system daemon's socket, the `default` context.
pub(crate) const SYSTEM_SOCKET_PATH: &str = "/var/run/docker.sock";

/// The context this crate adds for the rootless Docker socket (`$XDG_RUNTIME_DIR/docker.sock`).
/// The docker CLI does not know it: it is listed and found only here.
pub const ROOTLESS_CONTEXT: &str = "rootless (local)";

pub(crate) fn resolve_default_target_with(env: &TargetEnv<'_>) -> ConnectTarget {
    if let Some(host) = env.docker_host.filter(|h| !h.is_empty()) {
        let tls = if env.docker_tls_verify {
            env.docker_cert_path
                .or(env.config_dir)
                .and_then(tls_files_in)
        } else {
            None
        };
        return ConnectTarget {
            host: host.to_owned(),
            source: "DOCKER_HOST".into(),
            context: None,
            tls,
        };
    }
    if let Some(dir) = env.config_dir
        && let Some(name) = current_context_name(dir, env.docker_context).filter(|n| n != "default")
        && let Some((host, tls)) = context_meta(dir, &name)
    {
        return ConnectTarget {
            host,
            source: format!("context: {name}"),
            context: Some(name),
            tls,
        };
    }
    if !env.system_socket.exists()
        && let Some(host) = rootless_socket_in(env.xdg_runtime_dir)
    {
        return ConnectTarget {
            host,
            source: "rootless".into(),
            context: Some(ROOTLESS_CONTEXT.into()),
            tls: None,
        };
    }
    ConnectTarget {
        host: format!("unix://{}", env.system_socket.display()),
        source: "default".into(),
        context: Some("default".into()),
        tls: None,
    }
}

pub(crate) fn list_contexts_with(env: &TargetEnv<'_>) -> Vec<ContextEntry> {
    let current = current_context(env);
    let mut out = vec![default_entry(env, &current)];
    out.extend(rootless_entry(env));
    out.extend(fast_docker_entry(env));
    let Some(dir) = env.config_dir else {
        return out;
    };
    let Ok(entries) = std::fs::read_dir(dir.join("contexts/meta")) else {
        return out;
    };
    let mut named: Vec<ContextEntry> = entries
        .flatten()
        .filter_map(|e| {
            let stored = read_stored_context(dir, e.file_name().to_str()?)?;
            let name = stored.name?;
            Some(ContextEntry {
                current: !host_override(env) && name == current,
                supported: ConnectTarget::is_supported_scheme(&stored.host),
                name,
                host: stored.host,
                tls: stored.tls,
            })
        })
        .collect();
    named.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(named);
    out
}

pub(crate) fn find_context_with(env: &TargetEnv<'_>, name: &str) -> Option<ContextEntry> {
    let current = current_context(env);
    if name == "default" {
        return Some(default_entry(env, &current));
    }
    if name == ROOTLESS_CONTEXT {
        return rootless_entry(env);
    }
    if name == FAST_DOCKER_CONTEXT {
        return fast_docker_entry(env);
    }
    let dir = env.config_dir?;
    let (host, tls) = context_meta(dir, name)?;
    Some(ContextEntry {
        name: name.to_owned(),
        current: !host_override(env) && name == current,
        supported: ConnectTarget::is_supported_scheme(&host),
        host,
        tls,
    })
}

fn with_process_env<R>(f: impl FnOnce(&TargetEnv<'_>) -> R) -> R {
    let docker_host = std::env::var("DOCKER_HOST").ok();
    let docker_context = std::env::var("DOCKER_CONTEXT").ok();
    let docker_tls_verify = std::env::var("DOCKER_TLS_VERIFY")
        .ok()
        .is_some_and(|v| !v.is_empty() && v != "0");
    let docker_cert_path = std::env::var_os("DOCKER_CERT_PATH").map(PathBuf::from);
    let config_dir = env_docker_config_dir();
    let xdg_runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let fast_docker_socket =
        crate::daemon::current_os().and_then(|os| fast_docker_socket_for(os, home.as_deref()));
    let env = TargetEnv {
        docker_host: docker_host.as_deref(),
        docker_context: docker_context.as_deref(),
        docker_tls_verify,
        docker_cert_path: docker_cert_path.as_deref(),
        config_dir: config_dir.as_deref(),
        xdg_runtime_dir: xdg_runtime_dir.as_deref(),
        system_socket: Path::new(SYSTEM_SOCKET_PATH),
        fast_docker_socket: fast_docker_socket.as_deref(),
    };
    f(&env)
}

/// The target the `docker` CLI would use with no flags.
pub fn resolve_default_target() -> ConnectTarget {
    with_process_env(resolve_default_target_with)
}

/// The `default` context plus every context stored under `~/.docker/contexts`.
pub fn list_contexts() -> Vec<ContextEntry> {
    with_process_env(list_contexts_with)
}

/// Resolves a single named context in O(1) via Docker's SHA-256 metadata layout.
pub fn find_context(name: &str) -> Option<ContextEntry> {
    with_process_env(|env| find_context_with(env, name))
}

impl From<&ContextEntry> for ConnectTarget {
    fn from(c: &ContextEntry) -> Self {
        ConnectTarget {
            host: c.host.clone(),
            source: format!("context: {}", c.name),
            context: Some(c.name.clone()),
            tls: c.tls.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_context(root: &Path, name: &str, host: &str, skip_tls: bool, with_ca: bool) {
        let digest: String = Sha256::digest(name.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let meta_dir = root.join("contexts/meta").join(&digest);
        std::fs::create_dir_all(&meta_dir).unwrap();
        std::fs::write(
            meta_dir.join("meta.json"),
            format!(
                r#"{{"Name":"{name}","Endpoints":{{"docker":{{"Host":"{host}","SkipTLSVerify":{skip_tls}}}}}}}"#
            ),
        )
        .unwrap();
        if with_ca {
            let tls_dir = root.join("contexts/tls").join(&digest).join("docker");
            std::fs::create_dir_all(&tls_dir).unwrap();
            std::fs::write(tls_dir.join("ca.pem"), b"cert").unwrap();
        }
    }

    #[test]
    fn context_host_reads_meta_by_sha256_of_name() {
        let tmp = std::env::temp_dir().join(format!("ds-ctx-{}", std::process::id()));
        write_context(&tmp, "remote", "tcp://10.0.0.1:2375", false, false);
        assert_eq!(
            context_meta(&tmp, "remote").map(|(h, _)| h).as_deref(),
            Some("tcp://10.0.0.1:2375")
        );
        assert_eq!(context_meta(&tmp, "missing"), None);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn context_tls_and_ssh_support_are_classified() {
        let tmp = std::env::temp_dir().join(format!("ds-ctx-tls-{}", std::process::id()));
        write_context(&tmp, "secure", "tcp://10.0.0.2:2376", false, true);
        write_context(&tmp, "sshbox", "ssh://ops@10.0.0.3", false, false);
        let env = TargetEnv {
            docker_host: None,
            docker_context: Some("secure"),
            docker_tls_verify: false,
            docker_cert_path: None,
            config_dir: Some(&tmp),
            xdg_runtime_dir: None,
            system_socket: Path::new("/nonexistent/docker.sock"),
            fast_docker_socket: None,
        };
        let resolved = resolve_default_target_with(&env);
        assert_eq!(resolved.context.as_deref(), Some("secure"));
        assert!(
            resolved
                .tls
                .as_ref()
                .is_some_and(|t| t.ca.ends_with("ca.pem"))
        );

        let entries = list_contexts_with(&env);
        let secure = entries.iter().find(|c| c.name == "secure").unwrap();
        assert!(secure.current);
        assert!(secure.supported);
        assert!(secure.tls.is_some());

        let ssh = entries.iter().find(|c| c.name == "sshbox").unwrap();
        assert!(!ssh.supported);
        let ssh_target = ConnectTarget::from(ssh);
        assert!(matches!(
            futures::executor::block_on(crate::runtime::spawn(async move {
                ssh_target.preflight().await
            })),
            Err(EngineError::Local(_))
        ));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn precedence_orders_docker_host_context_rootless_and_default() {
        let tmp = std::env::temp_dir().join(format!("ds-prec-{}", std::process::id()));
        let xdg = tmp.join("run");
        std::fs::create_dir_all(&xdg).unwrap();
        std::fs::write(xdg.join("docker.sock"), b"").unwrap();
        write_context(&tmp, "ctx1", "tcp://127.0.0.1:2375", false, false);
        let missing_sys = tmp.join("no-system.sock");

        let by_host = TargetEnv {
            docker_host: Some("unix:///var/run/docker.sock"),
            docker_context: Some("ctx1"),
            docker_tls_verify: false,
            docker_cert_path: None,
            config_dir: Some(&tmp),
            xdg_runtime_dir: Some(&xdg),
            system_socket: &missing_sys,
            fast_docker_socket: None,
        };
        let t = resolve_default_target_with(&by_host);
        assert_eq!(t.source, "DOCKER_HOST");
        assert_eq!(t.context, None);
        assert!(list_contexts_with(&by_host).iter().all(|c| !c.current));

        let by_ctx = TargetEnv {
            docker_host: None,
            ..by_host
        };
        assert_eq!(
            resolve_default_target_with(&by_ctx).context.as_deref(),
            Some("ctx1")
        );

        let by_rootless = TargetEnv {
            docker_host: None,
            docker_context: None,
            ..by_host
        };
        let rootless = resolve_default_target_with(&by_rootless);
        assert_eq!(rootless.source, "rootless");
        // The same context as when it is picked from the list.
        assert_eq!(rootless.context.as_deref(), Some(ROOTLESS_CONTEXT));

        std::fs::remove_file(xdg.join("docker.sock")).unwrap();
        assert_eq!(
            resolve_default_target_with(&by_rootless).context.as_deref(),
            Some("default")
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn fast_docker_is_listed_and_found_but_never_the_default() {
        let fast_docker = Path::new("/home/u/.fast-docker/docker.sock");
        let env = TargetEnv {
            docker_host: None,
            docker_context: None,
            docker_tls_verify: false,
            docker_cert_path: None,
            config_dir: None,
            xdg_runtime_dir: None,
            system_socket: Path::new("/nonexistent/docker.sock"),
            fast_docker_socket: Some(fast_docker),
        };
        let entry = list_contexts_with(&env)
            .into_iter()
            .find(|c| c.name == FAST_DOCKER_CONTEXT)
            .unwrap();
        assert_eq!(entry.host, "unix:///home/u/.fast-docker/docker.sock");
        assert!(!entry.current && entry.supported);
        assert_eq!(find_context_with(&env, FAST_DOCKER_CONTEXT), Some(entry));
        assert_eq!(
            resolve_default_target_with(&env).context.as_deref(),
            Some("default")
        );

        let without = TargetEnv {
            fast_docker_socket: None,
            ..env
        };
        assert!(
            list_contexts_with(&without)
                .iter()
                .all(|c| c.name != FAST_DOCKER_CONTEXT)
        );
        assert_eq!(find_context_with(&without, FAST_DOCKER_CONTEXT), None);
    }

    #[test]
    fn fast_docker_is_offered_before_it_is_set_up() {
        assert_eq!(
            fast_docker_socket_for(Os::MacOs, Some(Path::new("/nonexistent/home"))),
            Some(PathBuf::from("/nonexistent/home/.fast-docker/docker.sock"))
        );
        assert_eq!(fast_docker_socket_for(Os::MacOs, None), None);
        assert_eq!(
            fast_docker_socket_for(Os::Linux, None),
            Some(PathBuf::from("/var/run/fast-docker.sock"))
        );
    }

    #[test]
    fn socket_path_only_for_unix_hosts() {
        let t = ConnectTarget {
            host: "unix:///run/x.sock".into(),
            source: String::new(),
            context: None,
            tls: None,
        };
        assert_eq!(t.socket_path(), Some(PathBuf::from("/run/x.sock")));
        let t = ConnectTarget {
            host: "tcp://h:1".into(),
            source: String::new(),
            context: None,
            tls: None,
        };
        assert_eq!(t.socket_path(), None);
    }

    #[test]
    fn preflight_reports_missing_socket() {
        let t = ConnectTarget {
            host: "unix:///nonexistent/docker.sock".into(),
            source: String::new(),
            context: None,
            tls: None,
        };
        assert_eq!(
            futures::executor::block_on(crate::runtime::spawn(async move { t.preflight().await })),
            Err(EngineError::SocketMissing(
                "/nonexistent/docker.sock".into()
            ))
        );
    }

    #[test]
    fn find_context_resolves_by_sha256_in_constant_reads() {
        // direct context lookup reads one meta.json instead of scanning all K contexts.
        let tmp = std::env::temp_dir().join(format!("ds-find-ctx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for i in 0..30 {
            write_context(
                &tmp,
                &format!("ctx-{i:02}"),
                &format!("tcp://10.0.0.{i}:2375"),
                false,
                i == 17,
            );
        }
        let env = TargetEnv {
            docker_host: None,
            docker_context: Some("ctx-17"),
            docker_tls_verify: false,
            docker_cert_path: None,
            config_dir: Some(&tmp),
            xdg_runtime_dir: None,
            system_socket: Path::new("/nonexistent/docker.sock"),
            fast_docker_socket: None,
        };

        // Positive control: full enumeration reads all 30 meta.json files.
        META_READS.with(|c| c.set(0));
        let all = list_contexts_with(&env);
        let full_reads = META_READS.with(|c| c.get());
        assert_eq!(full_reads, 30);
        let expected = all.into_iter().find(|c| c.name == "ctx-17").unwrap();

        // Fixed path: direct lookup reads only 1 meta.json file and returns the same entry.
        META_READS.with(|c| c.set(0));
        let found = find_context_with(&env, "ctx-17").unwrap();
        let direct_reads = META_READS.with(|c| c.get());
        assert_eq!(direct_reads, 1);
        assert_eq!(found, expected);
        assert_eq!(find_context_with(&env, "default").unwrap().name, "default");
        assert_eq!(find_context_with(&env, "missing"), None);

        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn preflight_connects_async_and_times_out_or_errors_without_blocking() {
        // preflight uses non-blocking tokio UnixStream::connect with a bounded timeout.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let sock = std::env::temp_dir().join(format!("ds-preflight-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);

        rt.block_on(async {
            let listener = tokio::net::UnixListener::bind(&sock).unwrap();
            let ok_target = ConnectTarget {
                host: format!("unix://{}", sock.display()),
                source: String::new(),
                context: None,
                tls: None,
            };
            // Positive control: active UnixListener succeeds asynchronously.
            assert_eq!(
                ok_target
                    .preflight_with_timeout(Duration::from_millis(200))
                    .await,
                Ok(())
            );
            drop(listener);
            std::fs::remove_file(&sock).unwrap();
            std::fs::write(&sock, b"not-a-socket").unwrap();
            let res = ok_target
                .preflight_with_timeout(Duration::from_millis(50))
                .await;
            assert!(matches!(res, Err(EngineError::Transport(_))), "{res:?}");
        });
        let _ = std::fs::remove_file(&sock);
    }
}
