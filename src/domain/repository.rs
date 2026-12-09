use std::path::{Path, PathBuf};

use thiserror::Error;
use url::Url;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RepositoryRefError {
    #[error("repository reference is empty")]
    Empty,
    #[error("repository reference is malformed: {0}")]
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RepositoryRef {
    pub clone_url: String,
    pub host: String,
    pub path: String,
    pub destination_segments: Vec<String>,
    pub wildcard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RepositorySummary {
    pub reference: RepositoryRef,
    pub archived: bool,
    /// `None` when the provider does not report it.
    pub visibility: Option<Visibility>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Private,
    /// Visible to an enterprise's members; lager never sets it.
    Internal,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
            Self::Internal => "internal",
        }
    }
}

impl RepositoryRef {
    pub fn parse(input: &str) -> Result<Self, RepositoryRefError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(RepositoryRefError::Empty);
        }

        validate_reference_safety(input)?;
        if input.contains("://") {
            let url = Url::parse(input).map_err(|_| malformed())?;
            if !matches!(url.scheme(), "http" | "https" | "ssh" | "file") {
                return Err(malformed());
            }
        }

        if let Some(path) = input.strip_prefix("file://") {
            let path = Path::new(path);
            let name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .filter(|name| !name.is_empty())
                .ok_or_else(malformed)?;
            return Ok(Self {
                clone_url: input.to_owned(),
                host: "local".to_owned(),
                path: path.to_string_lossy().into_owned(),
                destination_segments: vec![name.to_owned()],
                wildcard: false,
            });
        }

        if !input.contains("://") && input.contains('@') {
            return Self::parse_scp(input);
        }

        if !input.contains("://") && !input.starts_with('/') {
            if let Some((owner, repo)) = input.split_once('/')
                && !owner.is_empty()
                && !repo.is_empty()
                && !repo.contains('/')
            {
                if owner.contains('.') || owner.contains('@') {
                    return Self::parse_host_path(input);
                }
                return Self::from_host_path(
                    "github.com",
                    &format!("{owner}/{repo}"),
                    format!("git@github.com:{owner}/{repo}.git"),
                );
            }
            if input.matches('/').count() >= 2 {
                return Self::parse_host_path(input);
            }
        }

        let url = Url::parse(input).map_err(|_| malformed())?;
        let host = url.host_str().ok_or_else(malformed)?;
        let path = clean_path(url.path());
        if path.is_empty() {
            return Err(malformed());
        }

        if let Some(reference) = Self::parse_browser_url(&url, host, input)? {
            return Ok(reference);
        }

        Self::from_host_path(host, &path, input.to_owned())
    }

    pub fn destination(&self, root: &Path) -> PathBuf {
        self.destination_segments
            .iter()
            .fold(root.to_path_buf(), |path, segment| path.join(segment))
    }

    pub fn identity(&self) -> String {
        if self.host == "local" {
            return format!("file://{}", self.path);
        }
        format!("{}/{}", self.host.to_ascii_lowercase(), self.path)
    }

    pub fn is_wildcard(&self) -> bool {
        self.wildcard
    }

    fn parse_scp(input: &str) -> Result<Self, RepositoryRefError> {
        let at = input.rfind('@').ok_or_else(malformed)?;
        let username = &input[..at];
        if !ordinary_username(username) {
            return Err(malformed());
        }
        let colon = input[at + 1..]
            .find(':')
            .map(|offset| at + 1 + offset)
            .ok_or_else(malformed)?;
        let host = &input[at + 1..colon];
        let path = clean_path(&input[colon + 1..]);
        if host.is_empty()
            || host
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '@'))
            || path.is_empty()
        {
            return Err(malformed());
        }
        Self::from_host_path(host, &path, input.to_owned())
    }

    fn parse_host_path(input: &str) -> Result<Self, RepositoryRefError> {
        let (host, path) = input.split_once('/').ok_or_else(malformed)?;
        if host.is_empty() || path.is_empty() {
            return Err(malformed());
        }
        let clone_url = default_ssh_url(host, path);
        Self::from_host_path(host, path, clone_url)
    }

    fn parse_browser_url(
        url: &Url,
        host: &str,
        input: &str,
    ) -> Result<Option<Self>, RepositoryRefError> {
        // Match the literal route, not URL normalization of a neighboring path.
        let path = input
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|index| &rest[index..]))
            .unwrap_or("");
        let path = path.strip_suffix('/').unwrap_or(path);
        let pieces: Vec<&str> = path.strip_prefix('/').unwrap_or(path).split('/').collect();
        if matches!(url.scheme(), "http" | "https")
            && pieces.len() == 5
            && pieces[0] == "projects"
            && !pieces[1].is_empty()
            && pieces[2] == "repos"
            && !pieces[3].is_empty()
            && pieces[4] == "browse"
        {
            let dc_path = format!("{}/{}", pieces[1], pieces[3]);
            let ssh = format!("ssh://git@{}:7999/{}.git", host, dc_path);
            return Ok(Some(Self::from_host_path(host, &dc_path, ssh)?));
        }
        Ok(None)
    }

    fn from_host_path(
        host: &str,
        path: &str,
        clone_url: String,
    ) -> Result<Self, RepositoryRefError> {
        let path = clean_path(path);
        if path.is_empty() {
            return Err(malformed());
        }
        let wildcard = path.ends_with("/*");
        let path = path.trim_end_matches("/*").trim_end_matches('/');
        let segments: Vec<String> = path
            .split('/')
            .filter(|segment| !segment.is_empty() && *segment != "." && *segment != "..")
            .map(ToOwned::to_owned)
            .collect();
        if segments.is_empty() || segments.iter().any(|segment| segment.contains('\0')) {
            return Err(malformed());
        }
        let destination_segments = if host == "github.com" || host == "bitbucket.org" {
            segments.clone()
        } else if host == "local" {
            vec![segments.last().cloned().unwrap_or_default()]
        } else {
            let mut destination = vec![host.to_owned()];
            destination.extend(segments.clone());
            destination
        };
        Ok(Self {
            clone_url,
            host: host.to_ascii_lowercase(),
            path: segments.join("/"),
            destination_segments,
            wildcard,
        })
    }
}

/// Only sensitive failures abort independent-target batches before any effects.
/// Ordinary syntax errors remain the responsibility of each target operation.
pub(crate) fn validate_reference_safety(input: &str) -> Result<(), RepositoryRefError> {
    let input = input.trim();
    let sensitive = input.contains(['?', '#'])
        || if let Some((scheme, rest)) = input.split_once("://") {
            let parsed_credentials = Url::parse(input).is_ok_and(|url| {
                url.password().is_some()
                    || (!url.username().is_empty()
                        && (url.scheme() != "ssh" || !ordinary_username(url.username())))
            });
            // Also reject empty userinfo and password syntax that URL parsing normalizes away.
            let authority = rest.split('/').next().unwrap_or("");
            parsed_credentials
                || authority.rsplit_once('@').is_some_and(|(user, _)| {
                    !scheme.eq_ignore_ascii_case("ssh") || !ordinary_username(user)
                })
        } else {
            input
                .rsplit_once('@')
                .is_some_and(|(user, _)| !ordinary_username(user))
        };
    if sensitive {
        return Err(malformed());
    }
    Ok(())
}

fn malformed() -> RepositoryRefError {
    RepositoryRefError::Malformed(
        "invalid syntax or forbidden credentials, query, or fragment".to_owned(),
    )
}

fn ordinary_username(username: &str) -> bool {
    !username.is_empty()
        && !username
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ':' | '@' | '/' | '\\' | '%'))
}

fn clean_path(path: &str) -> String {
    path.trim_matches('/').trim_end_matches(".git").to_owned()
}

fn default_ssh_url(host: &str, path: &str) -> String {
    format!(
        "git@{host}:{}.git",
        path.trim_matches('/').trim_end_matches(".git")
    )
}

/// `url` with its last path segment `old`, compared case-insensitively, replaced by `new`. The
/// rest stays as written: scheme, user, host alias, `.git` suffix and trailing slash.
pub fn renamed_url(url: &str, old: &str, new: &str) -> Option<String> {
    let trimmed = url.trim_end_matches('/');
    let (stem, suffix) = match trimmed.strip_suffix(".git") {
        Some(stem) => (stem, ".git"),
        None => (trimmed, ""),
    };
    let start = stem.len().checked_sub(old.len())?;
    let (base, name) = (stem.get(..start)?, stem.get(start..)?);
    if !name.eq_ignore_ascii_case(old) || !base.ends_with(['/', ':']) {
        return None;
    }
    Some(format!("{base}{new}{suffix}{}", &url[trimmed.len()..]))
}

pub fn normalize_remote(input: &str) -> Result<String, RepositoryRefError> {
    if input.starts_with('/') {
        return Ok(RepositoryRef::parse(&format!("file://{input}"))?.identity());
    }
    Ok(RepositoryRef::parse(input)?.identity())
}

#[cfg(test)]
mod tests {
    use super::RepositoryRef;

    #[test]
    fn parses_common_reference_forms() {
        let scp = RepositoryRef::parse("git@github.com:nikbrunner/lager.git").unwrap();
        assert_eq!(scp.identity(), "github.com/nikbrunner/lager");
        assert_eq!(scp.destination_segments, ["nikbrunner", "lager"]);

        let https = RepositoryRef::parse("https://github.com/nikbrunner/lager.git").unwrap();
        assert_eq!(https.clone_url, "https://github.com/nikbrunner/lager.git");

        let shorthand = RepositoryRef::parse("nikbrunner/lager").unwrap();
        assert_eq!(shorthand.clone_url, "git@github.com:nikbrunner/lager.git");

        let browser = RepositoryRef::parse("https://github.com/nikbrunner/lager").unwrap();
        assert_eq!(browser.clone_url, "https://github.com/nikbrunner/lager");
    }

    #[test]
    fn a_reference_clones_by_its_written_transport_and_shares_its_identity_with_equivalents() {
        for (input, clone_url, equivalent) in [
            (
                "https://github.com/org/repo",
                "https://github.com/org/repo",
                "org/repo",
            ),
            (
                "https://github.com/org/repo.git",
                "https://github.com/org/repo.git",
                "org/repo",
            ),
            (
                "http://bitbucket.org/org/repo",
                "http://bitbucket.org/org/repo",
                "git@bitbucket.org:org/repo.git",
            ),
            (
                "http://bitbucket.org/org/repo.git",
                "http://bitbucket.org/org/repo.git",
                "git@bitbucket.org:org/repo",
            ),
            (
                "ssh://alice@git.example:2222/org/repo",
                "ssh://alice@git.example:2222/org/repo",
                "git@git.example:org/repo.git",
            ),
            (
                "alice@git.example:org/repo.git",
                "alice@git.example:org/repo.git",
                "ssh://git@git.example/org/repo",
            ),
            (
                "file:///tmp/source",
                "file:///tmp/source",
                "file:///tmp/source",
            ),
            (
                "org/repo",
                "git@github.com:org/repo.git",
                "https://github.com/org/repo",
            ),
            (
                "github.com/org/repo",
                "git@github.com:org/repo.git",
                "https://github.com/org/repo.git",
            ),
            (
                "https://git.example/projects/P/repos/R/browse",
                "ssh://git@git.example:7999/P/R.git",
                "git@git.example:P/R.git",
            ),
            (
                "http://git.example/projects/P/repos/R/browse/",
                "ssh://git@git.example:7999/P/R.git",
                "git@git.example:P/R",
            ),
            (
                "https://git.example/projects/P/repos/R/archive",
                "https://git.example/projects/P/repos/R/archive",
                "git@git.example:projects/P/repos/R/archive.git",
            ),
            (
                "https://git.example/projects/P/repos/R/browse/src",
                "https://git.example/projects/P/repos/R/browse/src",
                "git@git.example:projects/P/repos/R/browse/src.git",
            ),
        ] {
            let reference = RepositoryRef::parse(input).unwrap();
            assert_eq!(reference.clone_url, clone_url, "{input}");
            assert_eq!(
                reference.identity(),
                RepositoryRef::parse(equivalent).unwrap().identity(),
                "{input} and {equivalent}"
            );
        }
    }

    #[test]
    fn an_explicit_transport_keeps_its_written_text() {
        for reference in [
            "https://github.com/org/repo",
            "http://bitbucket.org/org/repo",
            "https://github.com/org/repo.git",
            "ssh://alice@git.example:2222/org/repo",
            "alice@git.example:org/repo.git",
            "alice+ci@git.example:org/repo.git",
            "ssh://alice+ci@git.example/org/repo.git",
            "file:///tmp/repo.git",
            "https://git.example/projects/P/repos/R/archive",
            "https://git.example/projects/P/repos/R/browse/src",
            "https://git.example/projects/P/repos/R/browse//",
            "https://git.example/projects/P/repos/R/archive/../browse",
            "https://git.example/projects//repos/R/browse",
            "ssh://git@git.example/projects/P/repos/R/browse",
        ] {
            assert_eq!(
                RepositoryRef::parse(reference).unwrap().clone_url,
                reference
            );
        }
    }

    #[test]
    fn malformed_scp_hosts_and_unsupported_schemes_do_not_parse() {
        for reference in [
            "alice@git example:org/repo",
            "alice@git/example:org/repo",
            "alice@git\\example:org/repo",
            "alice@:org/repo",
            "alice@git.example:",
            "ftp://example.invalid/org/repo",
        ] {
            assert!(RepositoryRef::parse(reference).is_err(), "{reference}");
        }
    }

    #[test]
    fn renamed_url_keeps_the_written_form() {
        use super::renamed_url;
        for (url, renamed) in [
            (
                "git@github.com:org/demo.git",
                "git@github.com:org/demo-cli.git",
            ),
            (
                "https://github.com/org/Demo/",
                "https://github.com/org/demo-cli/",
            ),
            ("org/demo", "org/demo-cli"),
            (
                "ssh://git@alias:22/org/demo",
                "ssh://git@alias:22/org/demo-cli",
            ),
        ] {
            assert_eq!(
                renamed_url(url, "demo", "demo-cli").as_deref(),
                Some(renamed)
            );
        }
        assert_eq!(renamed_url("org/xdemo", "demo", "demo-cli"), None);
    }

    #[test]
    fn normalizes_local_path_remotes() {
        assert_eq!(
            super::normalize_remote("/tmp/repo.git").unwrap(),
            "file:///tmp/repo.git"
        );
    }

    #[test]
    fn maps_unknown_hosts_without_collisions() {
        let reference = RepositoryRef::parse("git@git.example.com:team/subgroup/repo.git").unwrap();
        assert_eq!(
            reference.destination_segments,
            ["git.example.com", "team", "subgroup", "repo"]
        );
    }

    #[test]
    fn strips_only_trailing_wildcard() {
        let reference = RepositoryRef::parse("git@github.com:org/*").unwrap();
        assert!(reference.is_wildcard());
        assert_eq!(reference.path, "org");
        assert_eq!(reference.destination_segments, ["org"]);
    }
}
