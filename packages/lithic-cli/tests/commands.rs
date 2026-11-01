#![expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]

use std::{fs, path::Path, process::Output};

use lithic_core::{Lithic, Paths, instance::INSTANCE_FILE};
use serde_json::Value;
use tokio::process::Command;

async fn run(root: &Path, args: &[&str]) -> Output {
  Command::new(env!("CARGO_BIN_EXE_lithic-cli"))
    .args(args)
    .env("LITHIC_CONFIG_DIR", root.join("config"))
    .env("LITHIC_DATA_DIR", root.join("data"))
    .env("LITHIC_CACHE_DIR", root.join("cache"))
    .env("LITHIC_LOG", "off")
    .output()
    .await
    .unwrap()
}

async fn json(root: &Path, args: &[&str]) -> Value {
  let output = run(root, args).await;
  assert!(
    output.status.success(),
    "{}",
    String::from_utf8_lossy(&output.stderr)
  );
  serde_json::from_slice(&output.stdout).unwrap()
}

#[tokio::test]
async fn creating_instances_reports_actual_selection() {
  let root = tempfile::tempdir().unwrap();
  assert_eq!(
    json(root.path(), &["instance", "create", "First", "--json"]).await
      ["selected"],
    true
  );
  assert_eq!(
    json(root.path(), &["instance", "create", "Second", "--json"]).await
      ["selected"],
    false
  );
  assert_eq!(
    json(root.path(), &["instance", "show", "first", "--json"]).await
      ["selected"],
    true
  );
  assert_eq!(
    json(root.path(), &[
      "instance", "create", "Third", "--select", "--json"
    ])
    .await["selected"],
    true
  );
  assert_eq!(
    json(root.path(), &["instance", "show", "first", "--json"]).await
      ["selected"],
    false
  );
}

#[tokio::test]
async fn invalid_settings_do_not_create_or_rewrite_preferences() {
  let root = tempfile::tempdir().unwrap();
  let settings = Paths::rooted(root.path()).settings_file();
  let args = ["settings", "set", "mods.concurrency", "0"];
  assert!(!run(root.path(), &args).await.status.success());
  assert!(!settings.exists());
  let original = "# keep this comment\n[mods]\nconcurrency = 7\n";
  fs::write(&settings, original).unwrap();
  assert!(!run(root.path(), &args).await.status.success());
  assert_eq!(fs::read_to_string(&settings).unwrap(), original);
}

#[tokio::test]
async fn browsing_rejects_an_explicit_missing_instance() {
  let root = tempfile::tempdir().unwrap();
  let output = run(root.path(), &["search", "--instance", "missing"]).await;
  assert!(!output.status.success());
  assert!(String::from_utf8_lossy(&output.stderr).contains("missing"));
}

#[tokio::test]
async fn browsing_reports_a_corrupt_selected_instance() {
  let root = tempfile::tempdir().unwrap();
  json(root.path(), &["instance", "create", "First", "--json"]).await;
  let lithic = Lithic::new(Paths::rooted(root.path())).unwrap();
  let instance = lithic.instance("first").unwrap();
  fs::write(instance.dir.join(INSTANCE_FILE), "name = [").unwrap();
  let output = run(root.path(), &["search"]).await;
  assert!(!output.status.success());
  assert!(String::from_utf8_lossy(&output.stderr).contains("instance.toml"));
}
