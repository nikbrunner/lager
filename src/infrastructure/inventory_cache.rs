//! `inventory.json` in lager's cache directory: the checkouts the last inventory run found and
//! the provider answers it accepted.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::application::inventory::OriginFact;
use crate::application::ports::{CachedInventory, InventoryCache};
use crate::application::remote::ProviderCache;
use crate::domain::repository::validate_reference_safety;
use crate::infrastructure::config::{cache_dir, seahash};

const SCHEMA: u32 = 1;
const FILE: &str = "inventory.json";

pub struct InventoryFile {
    pub dir: PathBuf,
}

impl Default for InventoryFile {
    fn default() -> Self {
        Self { dir: cache_dir() }
    }
}

#[derive(Serialize, Deserialize)]
struct Document {
    schema_version: u32,
    lager_version: String,
    root: String,
    /// A hash of the configuration file's bytes.
    config: String,
    checkouts: Vec<Checkout>,
    catalogs: BTreeMap<String, ProviderCache>,
}

#[derive(Serialize, Deserialize)]
struct Checkout {
    path: String,
    origin: OriginFact,
}

/// The resolved root and the configuration's hash; `None` when either cannot be named.
fn header(root: &Path, config_path: &Path) -> Option<(String, String)> {
    let root = root.to_str()?.to_owned();
    let config = format!("{:x}", seahash(&std::fs::read(config_path).ok()?));
    Some((root, config))
}

impl InventoryCache for InventoryFile {
    fn load(&self, root: &Path, config_path: &Path) -> Option<CachedInventory> {
        let (root, config) = header(root, config_path)?;
        let bytes = std::fs::read(self.dir.join(FILE)).ok()?;
        let document: Document = serde_json::from_slice(&bytes).ok()?;
        let current = document.schema_version == SCHEMA
            && document.lager_version == env!("LAGER_VERSION")
            && document.root == root
            && document.config == config;
        let mut seen = HashSet::new();
        current.then(|| CachedInventory {
            checkouts: document
                .checkouts
                .into_iter()
                .filter(|checkout| seen.insert(checkout.path.clone()))
                .map(|checkout| (PathBuf::from(checkout.path), checkout.origin))
                .collect(),
            catalogs: document.catalogs,
        })
    }

    fn save(
        &self,
        root: &Path,
        config_path: &Path,
        inventory: &CachedInventory,
    ) -> Result<(), String> {
        let path = self.dir.join(FILE);
        let failed = |error: &dyn std::fmt::Display| {
            format!("could not write inventory {}: {error}", path.display())
        };
        let (root, config) =
            header(root, config_path).ok_or_else(|| failed(&"root or configuration unreadable"))?;
        let document = Document {
            schema_version: SCHEMA,
            lager_version: env!("LAGER_VERSION").to_owned(),
            root,
            config,
            checkouts: inventory
                .checkouts
                .iter()
                .filter(|(_, origin)| match origin {
                    OriginFact::Error(_) => false,
                    // An origin carrying credentials, a query or a fragment never reaches disk.
                    OriginFact::Unsupported(original) => {
                        validate_reference_safety(original).is_ok()
                    }
                    OriginFact::Absent | OriginFact::Supported { .. } => true,
                })
                .filter_map(|(path, origin)| {
                    Some(Checkout {
                        path: path.to_str()?.to_owned(),
                        origin: origin.clone(),
                    })
                })
                .collect(),
            catalogs: inventory.catalogs.clone(),
        };
        let bytes = serde_json::to_vec(&document).map_err(|error| failed(&error))?;
        std::fs::create_dir_all(&self.dir).map_err(|error| failed(&error))?;
        // No fsync, unlike `replace_file`: this runs on the UI loop, and a lost cache only costs
        // one cold launch.
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = self
            .dir
            .join(format!(".{FILE}.{}-{stamp}", std::process::id()));
        let written =
            std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, &path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        written.map_err(|error| failed(&error))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use super::{FILE, InventoryFile};
    use crate::application::inventory::OriginFact;
    use crate::application::ports::{CachedInventory, InventoryCache};
    use crate::application::remote::ProviderCache;
    use crate::domain::repository::{RepositoryRef, RepositorySummary, Visibility};

    fn fixture() -> (tempfile::TempDir, InventoryFile, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path().join("config.toml");
        std::fs::write(&config, "root = \"repos\"\n").unwrap();
        let store = InventoryFile {
            dir: temp.path().join("cache"),
        };
        let root = temp.path().join("repos");
        (temp, store, root, config)
    }

    fn inventory(root: &Path) -> CachedInventory {
        CachedInventory {
            checkouts: vec![
                (
                    root.join("org/alpha"),
                    OriginFact::Supported {
                        original: "git@github.com:org/alpha.git".to_owned(),
                        identity: "github.com/org/alpha".to_owned(),
                    },
                ),
                (root.join("scratch"), OriginFact::Absent),
                (
                    root.join("odd"),
                    OriginFact::Unsupported("../relative".to_owned()),
                ),
            ],
            catalogs: [(
                "github.com".to_owned(),
                ProviderCache {
                    members: vec![RepositorySummary {
                        reference: RepositoryRef::parse("github.com/org/attic").unwrap(),
                        archived: true,
                        visibility: Some(Visibility::Private),
                    }],
                    fetched: SystemTime::UNIX_EPOCH
                        + Duration::from_nanos(1_764_000_000_123_456_789),
                },
            )]
            .into_iter()
            .collect(),
        }
    }

    fn edit(store: &InventoryFile, key: &str, value: serde_json::Value) {
        let path = store.dir.join(FILE);
        let mut document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        document[key] = value;
        std::fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    }

    #[test]
    fn a_saved_inventory_loads_back_for_the_same_root_and_configuration() {
        let (_temp, store, root, config) = fixture();
        store.save(&root, &config, &inventory(&root)).unwrap();
        assert_eq!(store.load(&root, &config), Some(inventory(&root)));
    }

    #[test]
    fn nothing_saved_loads_nothing() {
        let (_temp, store, root, config) = fixture();
        assert_eq!(store.load(&root, &config), None);
    }

    #[test]
    fn another_root_or_configuration_loads_nothing() {
        let (temp, store, root, config) = fixture();
        store.save(&root, &config, &inventory(&root)).unwrap();
        assert_eq!(store.load(&temp.path().join("elsewhere"), &config), None);
        std::fs::write(&config, "root = \"repos\" \n").unwrap();
        assert_eq!(store.load(&root, &config), None);
    }

    #[test]
    fn another_schema_or_lager_version_loads_nothing() {
        let (_temp, store, root, config) = fixture();
        store.save(&root, &config, &inventory(&root)).unwrap();
        edit(&store, "schema_version", 2.into());
        assert_eq!(store.load(&root, &config), None);
        store.save(&root, &config, &inventory(&root)).unwrap();
        edit(&store, "lager_version", "0.0.0".into());
        assert_eq!(store.load(&root, &config), None);
    }

    #[test]
    fn a_corrupt_file_loads_nothing() {
        let (_temp, store, root, config) = fixture();
        store.save(&root, &config, &inventory(&root)).unwrap();
        std::fs::write(store.dir.join(FILE), b"{\"schema_version\": 1, \"che").unwrap();
        assert_eq!(store.load(&root, &config), None);
    }

    #[test]
    fn a_save_leaves_only_the_inventory_file() {
        let (_temp, store, root, config) = fixture();
        store.save(&root, &config, &inventory(&root)).unwrap();
        store.save(&root, &config, &inventory(&root)).unwrap();
        let names = std::fs::read_dir(&store.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(names, [FILE]);
    }

    #[test]
    fn a_save_leaves_out_failed_origins_and_paths_that_are_not_utf8() {
        let (_temp, store, root, config) = fixture();
        let mut saved = inventory(&root);
        saved.checkouts.push((
            root.join("broken"),
            OriginFact::Error("git failed".to_owned()),
        ));
        saved.checkouts.push((
            root.join("tok"),
            OriginFact::Unsupported(
                "https://x-access-token:TOKEN@github.com/org/tok.git".to_owned(),
            ),
        ));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            saved.checkouts.push((
                root.join(std::ffi::OsStr::from_bytes(b"bad\xff")),
                OriginFact::Absent,
            ));
        }
        store.save(&root, &config, &saved).unwrap();
        assert_eq!(store.load(&root, &config), Some(inventory(&root)));
        let written = std::fs::read_to_string(store.dir.join(FILE)).unwrap();
        assert!(!written.contains("TOKEN"));
    }

    #[test]
    fn a_path_saved_twice_loads_once() {
        let (_temp, store, root, config) = fixture();
        let mut saved = inventory(&root);
        saved.checkouts.push((
            root.join("scratch"),
            OriginFact::Unsupported("other".to_owned()),
        ));
        store.save(&root, &config, &saved).unwrap();
        assert_eq!(store.load(&root, &config), Some(inventory(&root)));
    }
}
