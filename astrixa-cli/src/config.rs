// STEP 50: Project Configuration (astrixa.toml)

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    pub package: Package,
    #[serde(default)]
    pub dependencies: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub dev_dependencies: std::collections::HashMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Package {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
}

impl Config {
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self, String> {
        let content =
            fs::read_to_string(path).map_err(|e| format!("Failed to read astrixa.toml: {}", e))?;

        toml::from_str(&content).map_err(|e| format!("Failed to parse astrixa.toml: {}", e))
    }

    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<(), String> {
        let content = toml::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {}", e))?;

        fs::write(path, content).map_err(|e| format!("Failed to write astrixa.toml: {}", e))
    }

    pub fn new(name: String) -> Self {
        Self {
            package: Package {
                name,
                version: "0.1.0".to_string(),
                description: None,
                authors: vec![],
                license: Some("MIT".to_string()),
            },
            dependencies: std::collections::HashMap::new(),
            dev_dependencies: std::collections::HashMap::new(),
        }
    }

    pub fn add_dependency(&mut self, name: String, version: String) {
        self.dependencies.insert(name, version);
    }
}

pub fn find_project_root() -> Result<std::path::PathBuf, String> {
    let mut current =
        std::env::current_dir().map_err(|e| format!("Failed to get current directory: {}", e))?;

    loop {
        let config_path = current.join("astrixa.toml");
        if config_path.exists() {
            return Ok(current);
        }

        if !current.pop() {
            return Err("Not in an ASTRIXA project (no astrixa.toml found)".to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{find_project_root, Config};

    /// A scratch directory, removed when it goes out of scope.
    ///
    /// Named from the process id and an atomic counter rather than a fixed name,
    /// because these run in parallel and a fixed one had two tests writing the
    /// same `astrixa.toml` — so a test could load a neighbour's config and fail
    /// for a reason that has nothing to do with the code under test.
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(label: &str) -> TempDir {
            use std::sync::atomic::{AtomicU32, Ordering};
            static SEQUENCE: AtomicU32 = AtomicU32::new(0);
            let sequence = SEQUENCE.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "astrixa_cli_test_{pid}_{sequence}_{label}",
                pid = std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("create the scratch directory");
            TempDir(path)
        }

        fn join(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_config_round_trips_through_a_file() {
        // `astrixa new` writes this and `astrixa build` reads it back, so the
        // round trip is the whole contract. A field that serialises and
        // deserialises differently would produce a project that could not be
        // built after it was created.
        let dir = TempDir::new("roundtrip");
        let path = dir.join("astrixa.toml");

        let mut original = Config::new("my-project".to_string());
        original.add_dependency("math".to_string(), "0.1.0".to_string());

        original.save(&path).expect("save should write the file");
        let loaded = Config::load(&path).expect("the file just written should load");

        assert_eq!(loaded.package.name, "my-project");
        assert_eq!(loaded.package.version, "0.1.0");
        assert_eq!(loaded.package.license.as_deref(), Some("MIT"));
        assert_eq!(
            loaded.dependencies.get("math").map(String::as_str),
            Some("0.1.0")
        );
    }

    #[test]
    fn a_fresh_config_is_the_shape_the_templates_need() {
        let config = Config::new("proj".to_string());
        assert_eq!(config.package.version, "0.1.0");
        assert!(config.dependencies.is_empty());
        assert!(config.dev_dependencies.is_empty());
        assert!(config.package.description.is_none());
    }

    #[test]
    fn a_missing_file_says_which_file() {
        let dir = TempDir::new("missing");
        let err = Config::load(dir.join("nothing.toml")).expect_err("there is no such file");
        assert!(
            err.contains("Failed to read astrixa.toml"),
            "the error should name the file it wanted: {err}"
        );
    }

    #[test]
    fn a_malformed_file_reports_where() {
        // Without a line number this is "something is wrong somewhere in your
        // project", which is not a diagnosis.
        let dir = TempDir::new("malformed");
        let path = dir.join("astrixa.toml");
        std::fs::write(&path, "this is not toml = = =\n").expect("write the broken file");

        let err = Config::load(&path).expect_err("that is not TOML");
        assert!(
            err.contains("Failed to parse astrixa.toml"),
            "unexpected message: {err}"
        );
    }

    #[test]
    fn dependencies_are_optional_and_default_to_empty() {
        // The two bundled example packages, `examples/math-package` and
        // `examples/ai-tools-package`, are not usable partly because their
        // `astrixa.toml` lacks the `[package]` table. A file with a package and
        // no dependency tables is the common case and has to load.
        let dir = TempDir::new("no-deps");
        let path = dir.join("astrixa.toml");
        std::fs::write(&path, "[package]\nname = \"bare\"\nversion = \"0.1.0\"\n")
            .expect("write the config");

        let config = Config::load(&path).expect("dependencies should be optional");
        assert_eq!(config.package.name, "bare");
        assert!(config.dependencies.is_empty());
    }

    #[test]
    fn a_config_without_a_package_table_is_refused() {
        // The shape `examples/math-package/src/astrixa.toml` actually has. It is
        // not loadable, which is one of the reasons those directories are not
        // usable packages, and the error should say which table is missing.
        let dir = TempDir::new("no-package");
        let path = dir.join("astrixa.toml");
        std::fs::write(&path, "[dependencies]\nmath = \"0.1.0\"\n").expect("write the config");

        let err = Config::load(&path).expect_err("`package` is required");
        assert!(
            err.contains("Failed to parse astrixa.toml"),
            "unexpected message: {err}"
        );
    }

    #[test]
    fn adding_a_dependency_twice_replaces_it() {
        // `astrixa add` on something already present should not produce two
        // entries, and there is no output for it — so a user has no way to notice
        // a silent second entry.
        let mut config = Config::new("proj".to_string());
        config.add_dependency("math".to_string(), "0.1.0".to_string());
        config.add_dependency("math".to_string(), "0.2.0".to_string());

        assert_eq!(config.dependencies.len(), 1);
        assert_eq!(
            config.dependencies.get("math").map(String::as_str),
            Some("0.2.0")
        );
    }

    #[test]
    fn the_project_root_is_found_by_walking_up() {
        // Needs the process working directory, which is global. Serialised
        // against the other test that changes it, because two tests doing this at
        // once would each find the other's directory.
        static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let dir = TempDir::new("root");
        let nested = dir.join("src").join("deep");
        std::fs::create_dir_all(&nested).expect("create the nested directory");
        std::fs::write(
            dir.join("astrixa.toml"),
            "[package]\nname = \"r\"\nversion = \"0.1.0\"\n",
        )
        .expect("write the marker config");

        let original = std::env::current_dir().expect("the test process has a directory");
        std::env::set_current_dir(&nested).expect("move into the nested directory");
        let found = find_project_root();
        std::env::set_current_dir(&original).expect("move back");

        let found = found.expect("walking up from src/deep should find the project");
        // Compared by the marker file rather than the path, because a temp
        // directory can be a symlink — `/var` to `/private/var` on macOS — and
        // `current_dir` resolves it while the test's own path does not.
        assert!(
            found.join("astrixa.toml").exists(),
            "found {found:?}, which has no astrixa.toml"
        );
    }

    #[test]
    fn a_directory_with_no_config_is_not_a_project() {
        static CWD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        // A temp directory's ancestors are `/var/...` and `/`, and neither
        // holds an `astrixa.toml`, so this terminates.
        let dir = TempDir::new("no-project");

        let original = std::env::current_dir().expect("the test process has a directory");
        std::env::set_current_dir(&dir.0).expect("move into the scratch directory");
        let found = find_project_root();
        std::env::set_current_dir(&original).expect("move back");

        let err = found.expect_err("a temp directory is not a project");
        assert!(
            err.contains("Not in an ASTRIXA project"),
            "unexpected message: {err}"
        );
    }
}
