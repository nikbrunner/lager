use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::domain::repository::{RepositoryRef, RepositoryRefError};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    pub root: String,
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderConfig>,
    #[serde(default)]
    pub repositories: Vec<RepositoryDeclaration>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ProviderConfig {
    pub preset: String,
    #[serde(default)]
    pub prefix: String,
    pub api_url: Option<String>,
    pub auth: Option<String>,
    pub token_env: Option<String>,
    pub username_env: Option<String>,
    pub password_env: Option<String>,
    pub ssh_user: Option<String>,
    pub ssh_port: Option<u16>,
    /// What lager may change on the provider; empty means read-only.
    #[serde(default)]
    pub remote_actions: Vec<RemoteAction>,
}

impl ProviderConfig {
    /// The SSH clone URL of `path` on `host`. A Bitbucket Data Center provider without an
    /// `ssh_port` uses 7999, the product's default SSH port.
    pub fn ssh_url(&self, host: &str, path: &str) -> String {
        let user = self.ssh_user.as_deref().unwrap_or("git");
        let port = self
            .ssh_port
            .or((self.preset == "bitbucket-data-center").then_some(7999));
        match port {
            Some(port) => format!("ssh://{user}@{host}:{port}/{path}.git"),
            None => format!("{user}@{host}:{path}.git"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteAction {
    Create,
    Rename,
    Archive,
    Visibility,
    Delete,
}

impl RemoteAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Rename => "rename",
            Self::Archive => "archive",
            Self::Visibility => "visibility",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RepositoryDeclaration {
    pub url: String,
    pub post_clone: Option<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config root must be a portable path: {0}")]
    InvalidRoot(String),
    #[error("config root cannot be empty")]
    EmptyRoot,
    #[error("invalid config: {0}")]
    Semantic(String),
}

impl Config {
    pub fn resolve_root(&self, home: &Path) -> Result<PathBuf, ConfigError> {
        resolve_portable_path(&self.root, home)
    }

    /// Parses `input`. A typed ID on a host with a provider entry clones through that
    /// provider's SSH settings; every other reference keeps the URL it spells.
    pub fn reference(&self, input: &str) -> Result<RepositoryRef, RepositoryRefError> {
        let mut reference = RepositoryRef::parse(input)?;
        let input = input.trim();
        let typed_id = !input.contains("://") && !input.contains('@') && !input.starts_with('/');
        if typed_id
            && !reference.is_wildcard()
            && let Some(provider) = self.providers.get(&reference.host)
        {
            reference.clone_url = provider.ssh_url(&reference.host, &reference.path);
        }
        Ok(reference)
    }

    /// Whether `host` is built in or has a provider entry.
    pub(crate) fn knows_host(&self, host: &str) -> bool {
        is_builtin_host(host) || self.providers.contains_key(host)
    }

    /// Validates all recognized semantic values before an application operation may run.
    pub fn validate(&self) -> Result<(), ConfigError> {
        // Validate the whole reference set before any diagnostic can quote a declaration.
        for declaration in &self.repositories {
            RepositoryRef::parse(&declaration.url)
                .map_err(|error| ConfigError::Semantic(error.to_string()))?;
        }
        resolve_portable_path(&self.root, Path::new("/"))?;
        for (host, provider) in &self.providers {
            validate_provider(host, provider)?;
        }

        let mut declarations: HashMap<String, (Option<&str>, Vec<&str>, bool)> = HashMap::new();
        for declaration in &self.repositories {
            if declaration.url.matches('*').count() > usize::from(declaration.url.ends_with("/*")) {
                return semantic(format!(
                    "repository `{}` uses a wildcard anywhere other than trailing /*",
                    declaration.url
                ));
            }
            let reference = RepositoryRef::parse(&declaration.url)
                .map_err(|error| ConfigError::Semantic(error.to_string()))?;
            if reference.is_wildcard() {
                if declaration.post_clone.is_some() {
                    return semantic(format!(
                        "wildcard declaration `{}` cannot have post_clone",
                        declaration.url
                    ));
                }
                if !self.providers.contains_key(&reference.host) {
                    return semantic(format!(
                        "wildcard declaration `{}` requires a configured provider",
                        declaration.url
                    ));
                }
            } else if !declaration.exclude.is_empty() {
                return semantic(format!(
                    "explicit declaration `{}` cannot have exclusions",
                    declaration.url
                ));
            }
            if is_canonical_id(&declaration.url) && !self.knows_host(&reference.host) {
                return semantic(format!(
                    "canonical repository ID `{}` requires a configured provider",
                    declaration.url
                ));
            }
            for exclusion in &declaration.exclude {
                validate_portable_component_path(exclusion, false, "repository exclusion")?;
                if exclusion.contains('*') {
                    return semantic(format!(
                        "repository exclusion must not contain a wildcard: {exclusion}"
                    ));
                }
            }
            let identity = format!(
                "{}{}",
                reference.identity(),
                if reference.is_wildcard() { "/*" } else { "" }
            );
            let semantics = (
                declaration.post_clone.as_deref(),
                declaration.exclude.iter().map(String::as_str).collect(),
                reference.is_wildcard(),
            );
            if declarations
                .insert(identity.clone(), semantics.clone())
                .is_some_and(|existing| existing != semantics)
            {
                return semantic(format!("conflicting declarations for `{identity}`"));
            }
        }
        Ok(())
    }
}

fn validate_provider(host: &str, provider: &ProviderConfig) -> Result<(), ConfigError> {
    if host.is_empty()
        || host != host.to_ascii_lowercase()
        || host.contains(['/', '@'])
        || host.contains("://")
        || host.chars().any(char::is_whitespace)
    {
        return semantic("provider host is invalid".to_owned());
    }
    validate_portable_component_path(&provider.prefix, true, "provider prefix")?;
    match provider.preset.as_str() {
        "github" => {
            if provider.api_url.is_some()
                || provider.auth.is_some()
                || provider.token_env.is_some()
                || provider.username_env.is_some()
                || provider.password_env.is_some()
            {
                return semantic(format!(
                    "GitHub provider `{host}` uses gh authentication and cannot configure REST credentials"
                ));
            }
        }
        "bitbucket-cloud" => validate_bitbucket(host, provider, false)?,
        "bitbucket-data-center" => validate_bitbucket(host, provider, true)?,
        other => return semantic(format!("unknown provider preset `{other}` for `{host}`")),
    }
    if !provider.remote_actions.is_empty() && provider.preset != "github" {
        return semantic(format!(
            "provider `{host}`: remote_actions is only supported for the github preset"
        ));
    }
    for (index, action) in provider.remote_actions.iter().enumerate() {
        if provider.remote_actions[..index].contains(action) {
            return semantic(format!(
                "provider `{host}` lists remote action `{}` twice",
                action.as_str()
            ));
        }
    }
    if provider.ssh_port == Some(0) {
        return semantic(format!("provider `{host}` has invalid ssh_port 0"));
    }
    if provider
        .ssh_user
        .as_deref()
        .is_some_and(|value| value.is_empty() || value.contains(['@', '/', ':']))
    {
        return semantic(format!("provider `{host}` has invalid ssh_user"));
    }
    Ok(())
}

fn validate_bitbucket(
    host: &str,
    provider: &ProviderConfig,
    api_required: bool,
) -> Result<(), ConfigError> {
    if api_required && provider.api_url.is_none() {
        return semantic(format!(
            "Bitbucket Data Center provider `{host}` requires api_url"
        ));
    }
    if let Some(api_url) = &provider.api_url {
        let url = Url::parse(api_url)
            .map_err(|error| ConfigError::Semantic(format!("invalid API URL: {error}")))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return semantic(format!(
                "provider `{host}` api_url must be HTTP(S), have a host, and contain no userinfo"
            ));
        }
    }
    let auth = provider.auth.as_deref().unwrap_or("anonymous");
    match auth {
        "anonymous" => {
            if provider.token_env.is_some()
                || provider.username_env.is_some()
                || provider.password_env.is_some()
            {
                return semantic(format!(
                    "anonymous provider `{host}` cannot configure credential environment variables"
                ));
            }
        }
        "bearer" => {
            require_env_name(host, "token_env", provider.token_env.as_deref())?;
            if provider.username_env.is_some() || provider.password_env.is_some() {
                return semantic(format!(
                    "bearer provider `{host}` cannot configure basic credentials"
                ));
            }
        }
        "basic" => {
            require_env_name(host, "username_env", provider.username_env.as_deref())?;
            require_env_name(host, "password_env", provider.password_env.as_deref())?;
            if provider.token_env.is_some() {
                return semantic(format!(
                    "basic provider `{host}` cannot configure token_env"
                ));
            }
        }
        other => return semantic(format!("unsupported authentication mode `{other}`")),
    }
    Ok(())
}

fn require_env_name(host: &str, field: &str, value: Option<&str>) -> Result<(), ConfigError> {
    if !value.is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|character| character == '_' || character.is_ascii_alphanumeric())
    }) {
        return semantic(format!("provider `{host}` requires a valid {field}"));
    }
    Ok(())
}

fn is_builtin_host(host: &str) -> bool {
    matches!(host, "github.com" | "bitbucket.org")
}

fn is_canonical_id(value: &str) -> bool {
    !value.starts_with("git@")
        && !value.starts_with('/')
        && !value.contains("://")
        && value.split('/').count() >= 3
}

fn semantic<T>(message: String) -> Result<T, ConfigError> {
    Err(ConfigError::Semantic(message))
}

fn validate_portable_component_path(
    value: &str,
    empty_allowed: bool,
    field: &str,
) -> Result<(), ConfigError> {
    if value.is_empty() {
        return if empty_allowed {
            Ok(())
        } else {
            semantic(format!("{field} cannot be empty"))
        };
    }
    let path = Path::new(value);
    if path.is_absolute()
        || value == "~"
        || value.starts_with("~/")
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir
                    | Component::RootDir
                    | Component::Prefix(_)
                    | Component::CurDir
            )
        })
    {
        return semantic(format!("{field} must remain below its owner: {value}"));
    }
    let normalized = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(segment) => segment.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    if normalized != value {
        return semantic(format!("{field} must be normalized: {value}"));
    }
    Ok(())
}

pub fn resolve_portable_path(value: &str, home: &Path) -> Result<PathBuf, ConfigError> {
    if value.is_empty() {
        return Err(ConfigError::EmptyRoot);
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return Err(ConfigError::InvalidRoot(value.to_owned()));
    }
    if path
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err(ConfigError::InvalidRoot(value.to_owned()));
    }
    if value == "~" {
        return Ok(home.to_path_buf());
    }
    if let Some(relative) = value.strip_prefix("~/") {
        return Ok(home.join(relative));
    }
    Ok(home.join(path))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TemplatePart {
    Text(String),
    Primary,
    Parent,
    Repo,
    Relative,
    Name,
}

/// The top-level `worktree_path`: a portable template for where a new worktree goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeTemplate(Vec<TemplatePart>);

impl WorktreeTemplate {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        let invalid = |message: &str| semantic(format!("worktree_path {message}"));
        let mut parts = Vec::new();
        let mut rest = value;
        while let Some(index) = rest.find(['{', '}']) {
            let (text, tail) = rest.split_at(index);
            let Some(tail) = tail.strip_prefix('{') else {
                return invalid("has an unmatched `}`");
            };
            let Some((placeholder, after)) = tail.split_once('}') else {
                return invalid("has an unmatched `{`");
            };
            let part = match placeholder {
                "primary" => TemplatePart::Primary,
                "parent" => TemplatePart::Parent,
                "repo" => TemplatePart::Repo,
                "relative" => TemplatePart::Relative,
                "name" => TemplatePart::Name,
                _ if placeholder.contains('{') => return invalid("has an unmatched `{`"),
                _ => {
                    return invalid(&format!("has an unknown placeholder {{{placeholder}}}"));
                }
            };
            if !text.is_empty() {
                parts.push(TemplatePart::Text(text.to_owned()));
            }
            parts.push(part);
            rest = after;
        }
        if !rest.is_empty() {
            parts.push(TemplatePart::Text(rest.to_owned()));
        }
        if value.split('/').any(|segment| segment == "..") {
            return invalid("must not contain `..`");
        }
        if Path::new(value).is_absolute() {
            return invalid("must not be an absolute path");
        }
        let anchored = ["~/", "{primary}", "{parent}"]
            .iter()
            .any(|start| value.starts_with(start));
        if !anchored {
            return invalid("must start with {primary}, {parent} or ~/");
        }
        if !parts.contains(&TemplatePart::Name) {
            return invalid("must contain {name}");
        }
        if parts[1..]
            .iter()
            .any(|part| matches!(part, TemplatePart::Primary | TemplatePart::Parent))
        {
            return invalid("allows {primary} and {parent} only at the start");
        }
        Ok(Self(parts))
    }

    /// Whether the template needs the primary checkout's path below the configured `root`.
    pub fn uses_relative(&self) -> bool {
        self.0.contains(&TemplatePart::Relative)
    }

    /// The destination for `name`, or `None` when the primary checkout has no parent or folder
    /// name, or `relative` is absent while the template uses it.
    pub fn expand(
        &self,
        home: &Path,
        primary: &Path,
        relative: Option<&Path>,
        name: &str,
    ) -> Option<PathBuf> {
        let mut path = std::ffi::OsString::new();
        for (index, part) in self.0.iter().enumerate() {
            match part {
                TemplatePart::Text(text) => match text.strip_prefix('~').filter(|_| index == 0) {
                    Some(rest) => {
                        path.push(home);
                        path.push(rest);
                    }
                    None => path.push(text),
                },
                TemplatePart::Primary => path.push(primary),
                TemplatePart::Parent => path.push(primary.parent()?),
                TemplatePart::Repo => path.push(primary.file_name()?),
                TemplatePart::Relative => path.push(relative?),
                TemplatePart::Name => path.push(name),
            }
        }
        Some(PathBuf::from(path).components().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(preset: &str, remote_actions: Vec<RemoteAction>) -> Result<(), ConfigError> {
        let provider = ProviderConfig {
            preset: preset.to_owned(),
            api_url: (preset != "github").then(|| "https://git.example.com".to_owned()),
            remote_actions,
            ..ProviderConfig::default()
        };
        Config {
            root: "repos".to_owned(),
            providers: [("git.example.com".to_owned(), provider)].into(),
            repositories: Vec::new(),
        }
        .validate()
    }

    fn providers_config() -> Config {
        let provider =
            |preset: &str, ssh_user: Option<&str>, ssh_port: Option<u16>| ProviderConfig {
                preset: preset.to_owned(),
                ssh_user: ssh_user.map(str::to_owned),
                ssh_port,
                ..ProviderConfig::default()
            };
        Config {
            root: "repos".to_owned(),
            providers: [
                (
                    "dc.example".to_owned(),
                    provider("bitbucket-data-center", Some("forge"), Some(7000)),
                ),
                (
                    "dc-default.example".to_owned(),
                    provider("bitbucket-data-center", None, None),
                ),
                (
                    "cloud.example".to_owned(),
                    provider("bitbucket-cloud", Some("hg"), None),
                ),
                ("github.com".to_owned(), provider("github", None, None)),
            ]
            .into(),
            repositories: Vec::new(),
        }
    }

    #[test]
    fn typed_ids_clone_through_the_provider_ssh_settings() {
        let config = providers_config();
        let url = |input: &str| config.reference(input).unwrap().clone_url;
        assert_eq!(
            url("dc.example/cp/docs"),
            "ssh://forge@dc.example:7000/cp/docs.git"
        );
        assert_eq!(
            url("dc-default.example/cp/docs.git"),
            "ssh://git@dc-default.example:7999/cp/docs.git"
        );
        assert_eq!(
            url("cloud.example/team/docs"),
            "hg@cloud.example:team/docs.git"
        );
        assert_eq!(url("github.com/org/repo"), "git@github.com:org/repo.git");
        assert_eq!(url("org/repo"), "git@github.com:org/repo.git");
        assert_eq!(
            url("other.example/cp/docs"),
            "git@other.example:cp/docs.git"
        );
    }

    #[test]
    fn explicit_urls_keep_their_text_on_a_provider_host() {
        let config = providers_config();
        for input in [
            "git@dc.example:cp/docs.git",
            "ssh://git@dc.example:22/cp/docs.git",
            "https://dc.example/scm/cp/docs.git",
            "file:///tmp/docs.git",
        ] {
            assert_eq!(config.reference(input).unwrap().clone_url, input);
        }
        assert_eq!(
            config
                .reference("https://dc.example/projects/cp/repos/docs/browse")
                .unwrap()
                .clone_url,
            "ssh://git@dc.example:7999/cp/docs.git"
        );
    }

    #[test]
    fn a_worktree_template_places_by_its_placeholders() {
        let home = Path::new("/home/nik");
        let primary = home.join("repos/acme/core");
        for (template, destination) in [
            (
                "~/trees/{relative}.worktrees/{name}",
                "trees/acme/core.worktrees/hotfix",
            ),
            (
                "~/trees/deep/{relative}.worktrees/{name}",
                "trees/deep/acme/core.worktrees/hotfix",
            ),
            (
                "~/{relative}.worktrees/{name}",
                "acme/core.worktrees/hotfix",
            ),
            ("{parent}/{repo}-{name}", "repos/acme/core-hotfix"),
            (
                "{primary}.worktrees/{name}",
                "repos/acme/core.worktrees/hotfix",
            ),
            ("~/wt/{repo}/{name}", "wt/core/hotfix"),
            ("~/wt/{name}/{name}", "wt/hotfix/hotfix"),
        ] {
            assert_eq!(
                WorktreeTemplate::parse(template).unwrap().expand(
                    home,
                    &primary,
                    Some(Path::new("acme/core")),
                    "hotfix"
                ),
                Some(home.join(destination)),
                "{template}"
            );
        }
    }

    #[test]
    fn an_invalid_worktree_template_names_its_fault_without_quoting_it() {
        for (value, message) in [
            ("~/trees/{relative}.worktrees", "must contain {name}"),
            (
                "~/trees/{branch}/{name}",
                "has an unknown placeholder {branch}",
            ),
            ("~/trees/{name", "has an unmatched `{`"),
            ("~/trees/}{name}", "has an unmatched `}`"),
            ("~/trees/{{name}}", "has an unmatched `{`"),
            ("/abs/trees/{name}", "must not be an absolute path"),
            ("~/../trees/{name}", "must not contain `..`"),
            ("{primary}/../{name}", "must not contain `..`"),
            ("trees/{name}", "must start with {primary}, {parent} or ~/"),
            ("{repo}/{name}", "must start with {primary}, {parent} or ~/"),
            ("~trees/{name}", "must start with {primary}, {parent} or ~/"),
            ("", "must start with {primary}, {parent} or ~/"),
            (
                "~/{primary}/{name}",
                "allows {primary} and {parent} only at the start",
            ),
        ] {
            let error = WorktreeTemplate::parse(value).unwrap_err().to_string();
            assert_eq!(error, format!("invalid config: worktree_path {message}"));
            assert!(!error.contains("trees"), "{value}: {error}");
        }
    }

    #[test]
    fn every_invalid_semantic_value_fails_validation() {
        for (name, contents) in [
            (
                "wildcard-hook",
                "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/*\"\npost_clone = \"false\"\n",
            ),
            (
                "internal-wildcard",
                "root = \"repos\"\n[[repositories]]\nurl = \"github.com/*/repo\"\n",
            ),
            (
                "duplicate-conflict",
                "root = \"repos\"\n[[repositories]]\nurl = \"git@github.com:org/repo.git\"\npost_clone = \"one\"\n[[repositories]]\nurl = \"https://github.com/org/repo.git\"\npost_clone = \"two\"\n",
            ),
            (
                "prefix-escape",
                "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\nprefix = \"../outside\"\n",
            ),
            (
                "exclude-escape",
                "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"../outside\"]\n",
            ),
            (
                "unnormalized-prefix",
                "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\nprefix = \"team/./nested\"\n",
            ),
            (
                "unnormalized-exclusion",
                "root = \"repos\"\n[providers.\"github.com\"]\npreset = \"github\"\n[[repositories]]\nurl = \"github.com/org/*\"\nexclude = [\"team//repo\"]\n",
            ),
            (
                "wildcard-provider-required",
                "root = \"repos\"\n[[repositories]]\nurl = \"github.com/org/*\"\n",
            ),
            (
                "unknown-preset",
                "root = \"repos\"\n[providers.\"git.example.com\"]\npreset = \"unknown\"\n",
            ),
            (
                "unsafe-api-url",
                "root = \"repos\"\n[providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\napi_url = \"ftp://user:secret@example.com\"\n",
            ),
            (
                "anonymous-credentials",
                "root = \"repos\"\n[providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\ntoken_env = \"TOKEN\"\n",
            ),
            (
                "bad-bearer-auth",
                "root = \"repos\"\n[providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\nauth = \"bearer\"\nusername_env = \"USER\"\n",
            ),
            (
                "bad-basic-auth",
                "root = \"repos\"\n[providers.\"bitbucket.org\"]\npreset = \"bitbucket-cloud\"\nauth = \"basic\"\nusername_env = \"USER\"\n",
            ),
            (
                "dc-api-required",
                "root = \"repos\"\n[providers.\"dc.example\"]\npreset = \"bitbucket-data-center\"\n",
            ),
            (
                "unknown-canonical-host",
                "root = \"repos\"\n[[repositories]]\nurl = \"git.example.com/team/repo\"\n",
            ),
        ] {
            let config: Config = toml_edit::de::from_str(contents).unwrap();
            assert!(
                matches!(config.validate(), Err(ConfigError::Semantic(_))),
                "{name}: {:?}",
                config.validate()
            );
        }
        let valid: Config = toml_edit::de::from_str("root = \"repos\"\n").unwrap();
        assert!(valid.validate().is_ok());
    }

    #[test]
    fn remote_actions_need_the_github_preset_and_no_duplicates() {
        use RemoteAction::*;
        assert!(validate("github", vec![Archive, Visibility]).is_ok());
        assert!(validate("bitbucket-data-center", Vec::new()).is_ok());
        let duplicate = validate("github", vec![Archive, Archive]).unwrap_err();
        assert!(
            duplicate.to_string().contains("`archive` twice"),
            "{duplicate}"
        );
        let bitbucket = validate("bitbucket-data-center", vec![Create]).unwrap_err();
        assert!(
            bitbucket
                .to_string()
                .contains("remote_actions is only supported for the github preset"),
            "{bitbucket}"
        );
    }
}
