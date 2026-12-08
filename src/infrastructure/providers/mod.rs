pub mod bitbucket_cloud;
pub mod bitbucket_data_center;
pub mod github;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::application::ports::{
    CreateOptions, Owner, ProviderAnswer, ProviderCatalog, ProviderFailure, ProviderSource,
    RemoteRepositories, RemoteState, Visibility,
};
use crate::domain::config::Config;
use crate::domain::repository::{RepositoryRef, RepositorySummary};
use bitbucket_cloud::BitbucketCloud;
use bitbucket_data_center::BitbucketDataCenter;
use github::Github;

#[derive(Debug)]
enum Adapter {
    Github(Github),
    BitbucketCloud(BitbucketCloud),
    BitbucketDataCenter(BitbucketDataCenter),
}

#[derive(Debug, Default)]
pub struct ConfiguredProviders {
    adapters: BTreeMap<String, Adapter>,
}

impl ConfiguredProviders {
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let mut adapters = BTreeMap::new();
        for (host, provider) in &config.providers {
            let preset = provider.preset.as_str();
            let adapter = match preset {
                "github" => Adapter::Github(Github::new(host.clone(), provider.clone())),
                "bitbucket-cloud" => {
                    Adapter::BitbucketCloud(BitbucketCloud::new(host.clone(), provider.clone())?)
                }
                "bitbucket-data-center" => Adapter::BitbucketDataCenter(BitbucketDataCenter::new(
                    host.clone(),
                    provider.clone(),
                )?),
                other => return Err(format!("unknown provider preset `{other}` for `{host}`")),
            };
            adapters.insert(host.to_ascii_lowercase(), adapter);
        }
        Ok(Self { adapters })
    }

    fn adapter(&self, host: &str) -> Result<&Adapter, String> {
        self.adapters
            .get(&host.to_ascii_lowercase())
            .ok_or_else(|| format!("no configured provider for `{host}`"))
    }

    /// The GitHub adapter for `host`; remote actions exist for GitHub only.
    pub fn remote(&self, host: &str) -> Result<&Github, String> {
        match self.adapter(host)? {
            Adapter::Github(github) => Ok(github),
            _ => Err(format!("remote actions are not supported for `{host}`")),
        }
    }
}

impl RemoteRepositories for ConfiguredProviders {
    fn check(&self, host: &str) -> Result<(), String> {
        self.remote(host)?.check()
    }

    fn state(&self, reference: &RepositoryRef) -> Result<Option<RemoteState>, String> {
        self.remote(&reference.host)?.state(&reference.path)
    }

    fn archive(&self, reference: &RepositoryRef, archived: bool) -> Result<(), String> {
        self.remote(&reference.host)?
            .archive(&reference.path, archived)
    }

    fn set_visibility(
        &self,
        reference: &RepositoryRef,
        visibility: Visibility,
    ) -> Result<(), String> {
        self.remote(&reference.host)?
            .set_visibility(&reference.path, visibility)
    }

    fn create(
        &self,
        reference: &RepositoryRef,
        visibility: Visibility,
        description: Option<&str>,
    ) -> Result<(), String> {
        self.remote(&reference.host)?
            .create(&reference.path, visibility, description)
    }

    fn create_with(
        &self,
        reference: &RepositoryRef,
        visibility: Visibility,
        options: &CreateOptions,
    ) -> Result<(), String> {
        self.remote(&reference.host)?
            .create_with(&reference.path, visibility, options)
    }

    fn publish(
        &self,
        reference: &RepositoryRef,
        visibility: Visibility,
        description: Option<&str>,
        source: &Path,
    ) -> Result<(), String> {
        self.remote(&reference.host)?
            .publish(&reference.path, visibility, description, source)
    }

    fn check_delete_scope(&self, host: &str) -> Result<(), String> {
        self.remote(host)?.check_delete_scope()
    }

    fn delete(&self, reference: &RepositoryRef) -> Result<(), String> {
        self.remote(&reference.host)?.delete(&reference.path)
    }

    fn rename(&self, reference: &RepositoryRef, name: &str) -> Result<(), String> {
        self.remote(&reference.host)?.rename(&reference.path, name)
    }

    fn owners(&self, host: &str) -> Result<Vec<Owner>, String> {
        self.remote(host)?.owners()
    }
}

impl ProviderCatalog for ConfiguredProviders {
    fn catalog(&self, include_archived: bool) -> Result<Vec<RepositorySummary>, String> {
        let (repositories, failures) = self.catalog_with_failures(include_archived);
        if failures.is_empty() {
            Ok(repositories)
        } else {
            Err(failures
                .into_iter()
                .map(|failure| format!("{}: {}", failure.provider, failure.error))
                .collect::<Vec<_>>()
                .join("; "))
        }
    }

    fn catalog_with_failures(
        &self,
        include_archived: bool,
    ) -> (Vec<RepositorySummary>, Vec<ProviderFailure>) {
        if self.adapters.is_empty() {
            return (
                Vec::new(),
                vec![ProviderFailure {
                    provider: "catalog".to_owned(),
                    error: "no configured providers".to_owned(),
                }],
            );
        }
        let mut repositories = Vec::new();
        let mut failures = Vec::new();
        for (host, adapter) in &self.adapters {
            match call_catalog(adapter, include_archived, None) {
                Ok(items) => {
                    repositories.extend(items.into_iter().map(|item| apply_prefix(item, adapter)))
                }
                Err(error) => failures.push(ProviderFailure {
                    provider: host.clone(),
                    error,
                }),
            }
        }
        (repositories, failures)
    }

    fn expand(
        &self,
        reference: &RepositoryRef,
        include_archived: bool,
    ) -> Result<Vec<RepositorySummary>, String> {
        let adapter = self.adapter(&reference.host)?;
        let items = call_expand(adapter, reference, include_archived, None)?;
        Ok(items
            .into_iter()
            .map(|item| apply_prefix(item, adapter))
            .collect())
    }

    fn lookup(&self, reference: &RepositoryRef) -> Result<Option<RemoteState>, String> {
        self.remote(&reference.host)?.lookup(&reference.path)
    }
}

impl ProviderSource for ConfiguredProviders {
    fn hosts(&self) -> Vec<String> {
        self.adapters.keys().cloned().collect()
    }

    fn settings(&self, host: &str) -> String {
        match self.adapter(host) {
            Ok(Adapter::Github(adapter)) => format!("{:?}", adapter.config),
            Ok(Adapter::BitbucketCloud(adapter)) => format!("{:?}", adapter.config),
            Ok(Adapter::BitbucketDataCenter(adapter)) => format!("{:?}", adapter.config),
            Err(_) => String::new(),
        }
    }

    fn fetch(
        &self,
        host: &str,
        wildcards: &[RepositoryRef],
        include_archived: bool,
        cancelled: &AtomicBool,
    ) -> ProviderAnswer {
        let adapter = match self.adapter(host) {
            Ok(adapter) => adapter,
            Err(error) => {
                return ProviderAnswer {
                    members: Vec::new(),
                    error: Some(error),
                };
            }
        };
        let mut members = Vec::new();
        let mut errors = Vec::new();
        // A cancelled request starts no further call; its answer is dropped anyway.
        let cancelled_now = || cancelled.load(std::sync::atomic::Ordering::Relaxed);
        if cancelled_now() {
            return ProviderAnswer {
                members,
                error: Some("cancelled".to_owned()),
            };
        }
        match call_catalog(adapter, include_archived, Some(cancelled)) {
            Ok(items) => members.extend(items),
            Err(error) => errors.push(error),
        }
        // A catalog lists what the account sees by itself; a wildcard can name more.
        for wildcard in wildcards {
            if cancelled_now() {
                errors.push("cancelled".to_owned());
                break;
            }
            match call_expand(adapter, wildcard, include_archived, Some(cancelled)) {
                Ok(items) => members.extend(items),
                Err(error) => errors.push(format!("{}/*: {error}", wildcard.identity())),
            }
        }
        ProviderAnswer {
            members: members
                .into_iter()
                .map(|item| apply_prefix(item, adapter))
                .collect(),
            error: (!errors.is_empty()).then(|| errors.join("; ")),
        }
    }
}

fn apply_prefix(mut summary: RepositorySummary, adapter: &Adapter) -> RepositorySummary {
    let (prefix, data_center) = match adapter {
        Adapter::Github(provider) => (&provider.config.prefix, false),
        Adapter::BitbucketCloud(provider) => (&provider.config.prefix, false),
        Adapter::BitbucketDataCenter(provider) => (&provider.config.prefix, true),
    };
    let mut remote_path: Vec<String> = summary
        .reference
        .path
        .split('/')
        .map(ToOwned::to_owned)
        .collect();
    if data_center && let Some(project) = remote_path.first_mut() {
        *project = project.strip_prefix('~').unwrap_or(project).to_owned();
    }
    let mut destination: Vec<String> = prefix
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    destination.extend(remote_path);
    summary.reference.destination_segments = destination;
    summary
}

/// Only the GitHub adapter runs a child process, the one request `cancelled` can end early.
fn call_catalog(
    adapter: &Adapter,
    include_archived: bool,
    cancelled: Option<&AtomicBool>,
) -> Result<Vec<RepositorySummary>, String> {
    match (adapter, cancelled) {
        (Adapter::Github(provider), Some(cancelled)) => {
            provider.catalog_cancellable(include_archived, cancelled)
        }
        (Adapter::Github(provider), None) => provider.catalog(include_archived),
        (Adapter::BitbucketCloud(provider), _) => provider.catalog(include_archived),
        (Adapter::BitbucketDataCenter(provider), _) => provider.catalog(include_archived),
    }
}

fn call_expand(
    adapter: &Adapter,
    reference: &RepositoryRef,
    include_archived: bool,
    cancelled: Option<&AtomicBool>,
) -> Result<Vec<RepositorySummary>, String> {
    match (adapter, cancelled) {
        (Adapter::Github(provider), Some(cancelled)) => {
            provider.expand_cancellable(reference, include_archived, cancelled)
        }
        (Adapter::Github(provider), None) => provider.expand(reference, include_archived),
        (Adapter::BitbucketCloud(provider), _) => provider.expand(reference, include_archived),
        (Adapter::BitbucketDataCenter(provider), _) => provider.expand(reference, include_archived),
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    pub struct HttpFixture {
        pub base: String,
        requests: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl HttpFixture {
        pub fn new(routes: Vec<(String, String)>) -> Self {
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind fixture");
            listener
                .set_nonblocking(true)
                .expect("configure fixture listener");
            let base = format!("http://{}", listener.local_addr().expect("fixture address"));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let recorded = Arc::clone(&requests);
            let fixture_base = base.clone();
            thread::spawn(move || {
                let routes: HashMap<_, _> = routes
                    .into_iter()
                    .map(|(path, body)| (path, body.replace("{BASE}", &fixture_base)))
                    .collect();
                loop {
                    let (mut stream, _) = match listener.accept() {
                        Ok(connection) => connection,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let _ = stream.set_nonblocking(false);
                    let mut bytes = Vec::new();
                    let mut buffer = [0; 1024];
                    loop {
                        let count = stream.read(&mut buffer).unwrap_or(0);
                        if count == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buffer[..count]);
                        if bytes.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let request = String::from_utf8_lossy(&bytes);
                    let mut lines = request.lines();
                    let path = lines
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_owned();
                    let authorization = request
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("authorization")
                                .then(|| value.trim())
                        })
                        .unwrap_or("")
                        .to_owned();
                    recorded
                        .lock()
                        .expect("fixture lock")
                        .push((path.clone(), authorization));
                    let (status, body) = routes
                        .get(&path)
                        .map(|body| ("200 OK", body.as_str()))
                        .unwrap_or(("404 Not Found", "{}"));
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
            });
            Self { base, requests }
        }

        pub fn requests(&self) -> Vec<(String, String)> {
            self.requests.lock().expect("fixture lock").clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    use super::{ConfiguredProviders, apply_prefix};
    use crate::application::remote::{ProviderCache, RemoteBounds, RemoteDiscovery};
    use crate::domain::config::{Config, ProviderConfig};
    use crate::domain::repository::{RepositoryRef, RepositorySummary};

    #[test]
    fn answers_as_the_providers_build_them_survive_a_restore() {
        let provider = |preset: &str, prefix: &str| ProviderConfig {
            preset: preset.to_owned(),
            prefix: prefix.to_owned(),
            ..Default::default()
        };
        let config = Config {
            root: "repos".to_owned(),
            providers: BTreeMap::from([
                ("github.com".to_owned(), provider("github", "work")),
                (
                    "bb.example".to_owned(),
                    provider("bitbucket-data-center", ""),
                ),
            ]),
            repositories: Vec::new(),
        };
        let providers = ConfiguredProviders::from_config(&config).unwrap();
        let built = |host: &str, url: &str| {
            let summary = RepositorySummary {
                reference: RepositoryRef::parse(url).unwrap(),
                archived: false,
                visibility: None,
            };
            apply_prefix(summary, providers.adapter(host).unwrap())
        };
        let kept = |members: Vec<RepositorySummary>| ProviderCache {
            members,
            fetched: SystemTime::UNIX_EPOCH,
        };
        let prefixed = built("github.com", "git@github.com:org/one.git");
        let project = built("bb.example", "ssh://git@bb.example:7999/PROJ/dcrepo.git");
        let personal = built("bb.example", "ssh://git@bb.example:7999/~alice/own.git");
        for (member, segments) in [
            (&prefixed, ["work", "org", "one"].as_slice()),
            (&project, ["PROJ", "dcrepo"].as_slice()),
            (&personal, ["alice", "own"].as_slice()),
        ] {
            assert_eq!(member.reference.destination_segments, segments);
        }
        let catalogs = BTreeMap::from([
            ("github.com".to_owned(), kept(vec![prefixed])),
            ("bb.example".to_owned(), kept(vec![project, personal])),
        ]);

        let mut remote = RemoteDiscovery::new(providers, Vec::new(), RemoteBounds::default());
        remote.restore(catalogs.clone());
        assert_eq!(remote.catalogs(), catalogs);
    }
}
