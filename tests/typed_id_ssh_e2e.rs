mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Output;

use tempfile::TempDir;

const DATA_CENTER: &str = "[providers.\"dc.example\"]\npreset = \"bitbucket-data-center\"\nprefix = \"team\"\napi_url = \"http://127.0.0.1:1\"\n";

struct Fixture {
    _temp: TempDir,
    home: PathBuf,
    config: PathBuf,
    tools: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new(config: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let tools = temp.path().join("tools");
        let log = temp.path().join("clone-urls");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&tools).unwrap();
        let config_path = temp.path().join("config.toml");
        fs::write(&config_path, format!("root = \"repos\"\n\n{config}")).unwrap();
        let git = tools.join("git");
        fs::write(
            &git,
            format!(
                "#!/bin/sh\nif [ \"$1\" = clone ]; then printf '%s\\n' \"$2\" >> '{}'; exit 1; fi\nexec '{}' \"$@\"\n",
                log.display(),
                support::real_tool("git").display(),
            ),
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            _temp: temp,
            home,
            config: config_path,
            tools,
            log,
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        support::lager_with_path(&self.home, &self.config, Some(&self.tools))
            .args(args)
            .output()
            .expect("lager process")
    }

    fn clone_urls(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn add_clones_a_typed_id_with_the_provider_ssh_settings() {
    let fixture = Fixture::new(&format!(
        "{DATA_CENTER}ssh_user = \"forge\"\nssh_port = 7000\n"
    ));

    fixture.run(&["add", "dc.example/cp/aws-docs", "--no-register"]);

    assert_eq!(
        fixture.clone_urls(),
        ["ssh://forge@dc.example:7000/cp/aws-docs.git"]
    );
}

#[test]
fn add_clones_a_data_center_typed_id_over_port_7999_by_default() {
    let fixture = Fixture::new(DATA_CENTER);

    fixture.run(&["add", "dc.example/cp/aws-docs", "--no-register"]);

    assert_eq!(
        fixture.clone_urls(),
        ["ssh://git@dc.example:7999/cp/aws-docs.git"]
    );
}

#[test]
fn ensure_clones_a_declared_typed_id_with_the_provider_ssh_settings() {
    let fixture = Fixture::new(&format!(
        "{DATA_CENTER}ssh_port = 7000\n\n[[repositories]]\nurl = \"dc.example/cp/aws-docs\"\n"
    ));

    fixture.run(&["ensure"]);

    assert_eq!(
        fixture.clone_urls(),
        ["ssh://git@dc.example:7000/cp/aws-docs.git"]
    );
    assert!(
        fs::read_to_string(&fixture.config)
            .unwrap()
            .contains("url = \"dc.example/cp/aws-docs\"")
    );
}

#[test]
fn status_shows_a_declared_typed_id_with_the_provider_ssh_url() {
    let fixture = Fixture::new(&format!(
        "{DATA_CENTER}\n[[repositories]]\nurl = \"dc.example/cp/aws-docs\"\n"
    ));

    let output = fixture.run(&["status", "--json"]);

    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        document["rows"][0]["origin"],
        serde_json::json!({
            "state": "declared",
            "value": "ssh://git@dc.example:7999/cp/aws-docs.git"
        })
    );
}

#[test]
fn github_typed_ids_keep_the_default_ssh_url() {
    let fixture = Fixture::new("[providers.\"github.com\"]\npreset = \"github\"\n");

    fixture.run(&["add", "github.com/org/repo", "--no-register"]);
    fixture.run(&["add", "org/other", "--no-register"]);

    assert_eq!(
        fixture.clone_urls(),
        [
            "git@github.com:org/repo.git",
            "git@github.com:org/other.git"
        ]
    );
}

#[test]
fn add_keeps_an_explicit_url_on_a_provider_host() {
    let fixture = Fixture::new(DATA_CENTER);

    fixture.run(&["add", "git@dc.example:cp/aws-docs.git", "--no-register"]);

    assert_eq!(fixture.clone_urls(), ["git@dc.example:cp/aws-docs.git"]);
}
