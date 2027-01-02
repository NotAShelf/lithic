//! Installs, dependency resolution, updates and pins against a local stand-in
//! for the `ModDB`.

#![expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]

use std::{
  collections::HashMap,
  fs,
  io::{Cursor, Write},
  sync::{Arc, Mutex},
};

use lithic_core::{
  Cancel,
  Error,
  Instance,
  Lithic,
  Paths,
  instance::NewInstance,
  moddb::ModDb,
  mods::{InstallOptions, ModRef, Reason, problems},
};
use serde_json::json;
use tokio::{
  io::{AsyncReadExt, AsyncWriteExt},
  net::TcpListener,
};
use zip::write::SimpleFileOptions;

#[derive(Default)]
struct Fake {
  mods:  HashMap<String, serde_json::Value>,
  files: HashMap<String, Vec<u8>>,
}

type Shared = Arc<Mutex<Fake>>;

fn mod_zip(modinfo: &serde_json::Value) -> Vec<u8> {
  let mut buf = Cursor::new(Vec::new());
  {
    let mut w = zip::ZipWriter::new(&mut buf);
    w.start_file("modinfo.json", SimpleFileOptions::default())
      .unwrap();
    w.write_all(modinfo.to_string().as_bytes()).unwrap();
    w.finish().unwrap();
  }
  buf.into_inner()
}

/// Publishes a release: its zip becomes downloadable and it is added to the
/// mod's release list.
fn publish(
  fake: &Shared,
  base: &str,
  moddb_id: i64,
  mod_id: &str,
  version: &str,
  tags: &[&str],
  deps: serde_json::Value,
) {
  let mut f = fake.lock().unwrap();
  let file = format!("{mod_id}-{version}.zip");
  let mut metadata =
    json!({"modid": mod_id, "name": mod_id.to_uppercase(), "version": version});
  metadata["dependencies"] = deps;
  f.files.insert(file.clone(), mod_zip(&metadata));
  let release = json!({
     "releaseid": moddb_id * 100 + i64::try_from(f.files.len()).unwrap(),
     "mainfile": format!("{base}/files/{file}?dl={file}"),
     "filename": file,
     "tags": tags,
     "modidstr": mod_id,
     "modversion": version,
  });
  let entry = f.mods.entry(mod_id.to_string()).or_insert_with(
      || json!({"modid": moddb_id, "name": mod_id.to_uppercase(), "urlalias": mod_id, "releases": []}),
   );
  entry["releases"].as_array_mut().unwrap().insert(0, release);
  let entry = entry.clone();
  f.mods.insert(moddb_id.to_string(), entry);
}

async fn serve(fake: Shared) -> String {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let base = format!("http://{}", listener.local_addr().unwrap());
  tokio::spawn(async move {
    loop {
      let Ok((mut sock, _)) = listener.accept().await else {
        return;
      };
      let fake = Arc::clone(&fake);
      tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        let mut len = 0;
        while !buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
          let n = sock.read(&mut buf[len..]).await.unwrap_or(0);
          if n == 0 {
            return;
          }
          len += n;
        }
        let request = String::from_utf8_lossy(&buf[..len]).to_string();
        let path = request
          .split_whitespace()
          .nth(1)
          .unwrap_or("/")
          .split('?')
          .next()
          .unwrap_or("/")
          .to_string();
        let (status, body, kind) = {
          let f = fake.lock().unwrap();
          path.strip_prefix("/mod/").map_or_else(
            || {
              path
                .strip_prefix("/files/")
                .and_then(|name| f.files.get(name))
                .map_or_else(
                  || ("404 Not Found", Vec::new(), "text/plain"),
                  |bytes| ("200 OK", bytes.clone(), "application/zip"),
                )
            },
            |id| {
              f.mods.get(&id.to_lowercase()).map_or_else(
                || {
                  (
                    "200 OK",
                    br#"{"statuscode":"404"}"#.to_vec(),
                    "application/json",
                  )
                },
                |m| {
                  (
                    "200 OK",
                    json!({"statuscode": "200", "mod": m})
                      .to_string()
                      .into_bytes(),
                    "application/json",
                  )
                },
              )
            },
          )
        };
        let head = format!(
          "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: \
           {}\r\nConnection: close\r\n\r\n",
          body.len()
        );
        let _ = sock.write_all(head.as_bytes()).await;
        let _ = sock.write_all(&body).await;
      });
    }
  });
  base
}

async fn setup() -> (tempfile::TempDir, Lithic, Instance, Shared, String) {
  let dir = tempfile::tempdir().unwrap();
  let fake: Shared = Arc::default();
  let base = serve(Arc::clone(&fake)).await;
  let mut lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
  lithic.moddb = ModDb::with_base(lithic.http.clone(), &base);
  let instance = lithic
    .create_instance(NewInstance {
      name: "Test".into(),
      game_version: Some("1.21.5".into()),
      ..Default::default()
    })
    .unwrap();
  (dir, lithic, instance, fake, base)
}

fn opts() -> InstallOptions {
  InstallOptions {
    dependencies: true,
    pin_versions: true,
    ..Default::default()
  }
}

#[tokio::test]
async fn install_resolves_dependencies_for_the_game_version() {
  let (_d, l, i, fake, base) = setup().await;
  publish(
    &fake,
    &base,
    1,
    "app",
    "1.0.0",
    &["1.21.0", "1.21.4"],
    json!({"lib": "1.0.0", "game": "1.21.0"}),
  );
  publish(
    &fake,
    &base,
    1,
    "app",
    "2.0.0",
    &["1.22.0"],
    json!({"lib": "1.0.0"}),
  );
  publish(&fake, &base, 2, "lib", "1.1.0", &["1.21.3"], json!({}));
  publish(
    &fake,
    &base,
    2,
    "lib",
    "1.2.0-dev.1",
    &["1.21.5"],
    json!({}),
  );

  let report = l
    .install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  assert!(report.is_success(), "{:?}", report.failures);
  let mut got: Vec<(String, String, Reason)> = report
    .changes
    .iter()
    .map(|c| (c.mod_id.clone(), c.to.clone(), c.reason.clone()))
    .collect();
  got.sort_by(|a, b| a.0.cmp(&b.0));
  assert_eq!(got, [
    ("app".to_string(), "1.0.0".to_string(), Reason::Requested),
    ("lib".to_string(), "1.1.0".to_string(), Reason::Dependency {
      of: "app".to_string(),
    }),
  ]);
  assert!(i.mods_dir().join("app-1.0.0.zip").is_file());
  assert!(i.mods_dir().join("lib-1.1.0.zip").is_file());

  let lock = l.mod_lock(&i).unwrap();
  assert!(lock.mods["lib"].dependency);
  assert!(!lock.mods["app"].dependency);
  assert_eq!(lock.mods["app"].moddb_id, Some(1));
  assert!(problems(&l.installed_mods(&i).unwrap()).is_empty());

  let again = l
    .install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  assert!(again.changes.is_empty());
  assert_eq!(again.unchanged, ["app"]);
}

#[tokio::test]
async fn updates_replace_files_and_respect_pins() {
  let (_d, l, i, fake, base) = setup().await;
  l.update_settings(|s| s.backups.enabled = true).unwrap();
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  publish(&fake, &base, 2, "other", "1.0.0", &["1.21.5"], json!({}));
  l.install_mods(
    &i,
    &[
      ModRef::parse("app").unwrap(),
      ModRef::parse("other@1.0.0").unwrap(),
    ],
    &opts(),
  )
  .await
  .unwrap();
  assert_eq!(
    l.mod_lock(&i).unwrap().mods["other"].pin.as_deref(),
    Some("1.0.0")
  );

  publish(&fake, &base, 1, "app", "1.1.0", &["1.21.5"], json!({}));
  publish(&fake, &base, 2, "other", "1.1.0", &["1.21.5"], json!({}));

  let updates = l.check_updates(&i, &Cancel::new()).await.unwrap();
  assert_eq!(updates.len(), 1, "the pinned mod stays put");
  assert_eq!(updates[0].mod_id, "app");
  assert_eq!(updates[0].release.version.as_deref(), Some("1.1.0"));

  let report = l.update_mods(&i, &updates, &opts()).await.unwrap();
  assert_eq!(report.changes[0].from.as_deref(), Some("1.0.0"));
  assert!(i.mods_dir().join("app-1.1.0.zip").is_file());
  assert!(!i.mods_dir().join("app-1.0.0.zip").exists());
  let backups = l.paths.backups_dir().join(&i.id).join("app");
  assert_eq!(fs::read_dir(backups).unwrap().count(), 1);

  l.set_mod_pin(&i, "other", None).unwrap();
  let updates = l.check_updates(&i, &Cancel::new()).await.unwrap();
  assert_eq!(updates.len(), 1);
  assert_eq!(updates[0].mod_id, "other");
}

#[tokio::test]
async fn disabled_mods_stay_disabled_when_updated() {
  let (_d, l, i, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  l.install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  l.set_mod_enabled(&i, "app", false).unwrap();
  publish(&fake, &base, 1, "app", "1.1.0", &["1.21.5"], json!({}));
  let updates = l.check_updates(&i, &Cancel::new()).await.unwrap();
  l.update_mods(&i, &updates, &opts()).await.unwrap();
  assert!(i.disabled_mods_dir().join("app-1.1.0.zip").is_file());
  assert!(!i.mods_dir().join("app-1.1.0.zip").exists());
}

#[tokio::test]
async fn failures_are_reported_per_mod() {
  let (_d, l, i, fake, base) = setup().await;
  publish(
    &fake,
    &base,
    1,
    "app",
    "1.0.0",
    &["1.21.5"],
    json!({"missinglib": "*"}),
  );
  publish(&fake, &base, 3, "old", "1.0.0", &["1.19.0"], json!({}));

  let report = l
    .install_mods(
      &i,
      &[
        ModRef::parse("app").unwrap(),
        ModRef::parse("old").unwrap(),
        ModRef::parse("nope").unwrap(),
      ],
      &opts(),
    )
    .await
    .unwrap();
  assert_eq!(report.changes.len(), 1);
  assert!(i.mods_dir().join("app-1.0.0.zip").is_file());

  let failure =
    |id: &str| report.failures.iter().find(|f| f.mod_id == id).unwrap();
  assert!(matches!(
    failure("old").error,
    Error::NoCompatibleRelease { .. }
  ));
  assert!(matches!(failure("nope").error, Error::NotFound { .. }));
  assert_eq!(failure("missinglib").needed_by.as_deref(), Some("app"));
}

#[tokio::test]
async fn changes_are_refused_while_another_operation_runs() {
  let (_d, l, i, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  let held = fs::OpenOptions::new()
    .create(true)
    .truncate(false)
    .write(true)
    .open(i.dir.join(".operation.lock"))
    .unwrap();
  held.lock().unwrap();

  let result = l
    .install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
    .await;
  assert!(matches!(result, Err(Error::Busy(_))));
  assert!(matches!(
    l.set_mod_enabled(&i, "app", false),
    Err(Error::Busy(_))
  ));

  drop(held);
  assert!(
    l.install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
      .await
      .unwrap()
      .is_success()
  );
}

#[cfg(unix)]
#[tokio::test]
async fn a_failed_update_keeps_the_old_mod() {
  use std::os::unix::fs::PermissionsExt;
  let (_d, l, i, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  l.install_mods(&i, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  publish(&fake, &base, 1, "app", "1.1.0", &["1.21.5"], json!({}));
  let updates = l.check_updates(&i, &Cancel::new()).await.unwrap();

  let mods = i.mods_dir();
  fs::set_permissions(&mods, fs::Permissions::from_mode(0o555)).unwrap();
  let report = l.update_mods(&i, &updates, &opts()).await.unwrap();
  fs::set_permissions(&mods, fs::Permissions::from_mode(0o755)).unwrap();

  assert_eq!(report.failures.len(), 1);
  assert!(report.changes.is_empty());
  assert!(
    mods.join("app-1.0.0.zip").is_file(),
    "the working version is still there"
  );
  assert_eq!(
    l.mod_lock(&i).unwrap().mods["app"].version.as_deref(),
    Some("1.0.0")
  );
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn game_install_contains_server_supplied_archive_names() {
  use std::collections::BTreeMap;

  use flate2::{Compression, write::GzEncoder};
  use lithic_core::{Reporter, fsutil, game};

  let (_dir, lithic, _instance, fake, base) = setup().await;
  let mut archive =
    tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
  let mut header = tar::Header::new_gnu();
  header.set_size(4);
  header.set_mode(0o755);
  header.set_cksum();
  archive
    .append_data(&mut header, "vintagestory/Vintagestory", &b"game"[..])
    .unwrap();
  let bytes = archive.into_inner().unwrap().finish().unwrap();
  fake
    .lock()
    .unwrap()
    .files
    .insert("game.tar.gz".into(), bytes);
  let manifest = game::Manifest {
    schema:     1,
    fetched_at: fsutil::now_ms(),
    releases:   vec![game::Release {
      version:   "1.21.5".into(),
      artifacts: BTreeMap::from([(game::Platform::Linux, game::Artifact {
        filename: "../escape.tar.gz".into(),
        url:      format!("{base}/files/game.tar.gz"),
        md5:      None,
        size:     None,
      })]),
    }],
  };
  fsutil::write_json(&lithic.paths.game_manifest_file(), &manifest).unwrap();
  let outside = lithic.paths.cache.join("escape.tar.gz");
  fs::write(&outside, b"unrelated").unwrap();

  let install = lithic
    .install_game("1.21.5", &Reporter::none(), &Cancel::new())
    .await
    .unwrap();

  assert_eq!(fs::read(&outside).unwrap(), b"unrelated");
  assert!(install.path.join("Vintagestory").is_file());
}

#[tokio::test]
async fn pack_import_does_not_ignore_failed_disabled_mod_restoration() {
  let (dir, lithic, _instance, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  let pack = dir.path().join("pack.zip");
  let mut writer = zip::ZipWriter::new(fs::File::create(&pack).unwrap());
  writer
    .start_file("lithic-pack.json", SimpleFileOptions::default())
    .unwrap();
  writer
    .write_all(br#"{"format":1,"name":"Imported","game_version":"1.21.5","mods":[{"id":"wrong-id","moddb_id":1,"version":"1.0.0","enabled":false}]}"#)
    .unwrap();
  writer.finish().unwrap();

  let result = lithic.import_pack(&pack, None, &opts()).await;

  assert!(matches!(result, Err(Error::NotFound { .. })));
  assert!(!lithic.paths.instance_dir("imported").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_later_backup_failure_keeps_every_old_mod_copy() {
  use std::os::unix::fs::symlink;

  let (_dir, lithic, instance, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  lithic
    .install_mods(&instance, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  let old_zip = instance.mods_dir().join("app-1.0.0.zip");
  let old_bytes = fs::read(&old_zip).unwrap();
  let duplicate = instance.disabled_mods_dir().join("duplicate");
  fs::create_dir_all(&duplicate).unwrap();
  fs::write(
    duplicate.join("modinfo.json"),
    br#"{"modid":"app","name":"ZZZ","version":"1.0.0"}"#,
  )
  .unwrap();
  symlink(duplicate.join("missing"), duplicate.join("broken")).unwrap();
  lithic
    .update_settings(|s| s.backups.enabled = true)
    .unwrap();
  publish(&fake, &base, 1, "app", "1.1.0", &["1.21.5"], json!({}));
  let updates = lithic
    .check_updates(&instance, &Cancel::new())
    .await
    .unwrap();

  let report = lithic
    .update_mods(&instance, &updates, &opts())
    .await
    .unwrap();

  assert_eq!(report.failures.len(), 1);
  assert!(report.changes.is_empty());
  assert_eq!(fs::read(&old_zip).unwrap(), old_bytes);
  assert!(duplicate.join("modinfo.json").is_file());
  assert_eq!(
    lithic.mod_lock(&instance).unwrap().mods["app"]
      .version
      .as_deref(),
    Some("1.0.0")
  );
}

#[tokio::test]
async fn cancellation_after_staging_removes_downloads_without_installing() {
  use lithic_core::{Event, Reporter};

  let (_dir, lithic, instance, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  let cancel = Cancel::new();
  let reporter_cancel = cancel.clone();
  let options = InstallOptions {
    reporter: Reporter::new(move |event| {
      if let Event::Log(line) = event
        && line.starts_with("fetched ")
      {
        reporter_cancel.cancel();
      }
    }),
    cancel,
    ..opts()
  };

  let result = lithic
    .install_mods(&instance, &[ModRef::parse("app").unwrap()], &options)
    .await;

  assert!(matches!(result, Err(Error::Cancelled)));
  assert!(lithic.installed_mods(&instance).unwrap().is_empty());
  assert_eq!(
    fs::read_dir(lithic.paths.downloads_dir()).unwrap().count(),
    0
  );
}

#[tokio::test]
async fn failed_lock_update_restores_old_mod_and_reports_no_change() {
  use lithic_core::{Event, Reporter, Step};

  let (_dir, lithic, instance, fake, base) = setup().await;
  publish(&fake, &base, 1, "app", "1.0.0", &["1.21.5"], json!({}));
  lithic
    .install_mods(&instance, &[ModRef::parse("app").unwrap()], &opts())
    .await
    .unwrap();
  let old_zip = instance.mods_dir().join("app-1.0.0.zip");
  let old_bytes = fs::read(&old_zip).unwrap();
  publish(&fake, &base, 1, "app", "1.1.0", &["1.21.5"], json!({}));
  let updates = lithic
    .check_updates(&instance, &Cancel::new())
    .await
    .unwrap();
  let lock_file = instance.lock_file();
  let options = InstallOptions {
    reporter: Reporter::new(move |event| {
      if matches!(event, Event::Step(Step::Installing)) {
        fs::write(&lock_file, b"broken").unwrap();
      }
    }),
    ..opts()
  };

  let report = lithic
    .update_mods(&instance, &updates, &options)
    .await
    .unwrap();

  assert_eq!(report.failures.len(), 1);
  assert!(matches!(report.failures[0].error, Error::Corrupt { .. }));
  assert!(report.changes.is_empty());
  assert_eq!(fs::read(&old_zip).unwrap(), old_bytes);
  assert!(!instance.mods_dir().join("app-1.1.0.zip").exists());
  assert_eq!(fs::read(instance.lock_file()).unwrap(), b"broken");
}
