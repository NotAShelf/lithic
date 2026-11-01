//! Core operations for instances, mods, game builds, and accounts.

pub mod auth;
pub mod error;
pub mod fsutil;
pub mod game;
pub mod http;
pub mod instance;
pub mod launch;
pub mod migrate;
pub mod modconfig;
pub mod moddb;
pub mod modinfo;
pub mod mods;
pub mod pack;
pub mod paths;
pub mod progress;
pub mod settings;
pub mod version;
pub mod world;

use std::{
  fs,
  sync::{Arc, Mutex},
};

pub use error::{Error, Kind, Result};
use http::Http;
pub use instance::Instance;
use moddb::{ModDb, ModIndex};
pub use paths::Paths;
pub use progress::{Cancel, Event, Reporter, Step};
pub use settings::Settings;

/// Entry point to all operations. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Lithic {
  pub paths: Paths,
  pub http:  Http,
  pub moddb: ModDb,
  /// Sign-ins that last only as long as this process.
  transient: Arc<Mutex<auth::TransientAccounts>>,
}

/// Whether to use cached remote data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
  /// Use the cache if it is younger than the configured maximum age.
  Cached,
  /// Always fetch.
  Refresh,
}

impl Lithic {
  /// Creates the HTTP and `ModDB` clients for these paths.
  ///
  /// # Errors
  ///
  /// Returns an error if the HTTP client cannot be built.
  pub fn new(paths: Paths) -> Result<Self> {
    let http = Http::new()?;
    Ok(Self {
      moddb: ModDb::new(http.clone()),
      paths,
      http,
      transient: Arc::new(Mutex::new(auth::TransientAccounts::default())),
    })
  }

  /// Creates a handle using the configured directories, and removes game
  /// sessions an earlier run could not (see [`Self::clean_up_sessions`]).
  ///
  /// # Errors
  ///
  /// Returns an error if the directories cannot be resolved or the HTTP
  /// client cannot be built.
  pub fn from_env() -> Result<Self> {
    let lithic = Self::new(Paths::from_env()?)?;
    if let Err(e) = lithic.clean_up_sessions() {
      tracing::warn!("could not remove leftover game logins: {e}");
    }
    Ok(lithic)
  }

  /// Reads settings, using defaults if no settings file exists.
  ///
  /// # Errors
  ///
  /// Returns an error if the settings file cannot be read or parsed.
  pub fn settings(&self) -> Result<Settings> {
    Ok(fsutil::read_toml(&self.paths.settings_file())?.unwrap_or_default())
  }

  /// Re-reads the settings under a file lock before applying `f`.
  ///
  /// # Errors
  ///
  /// Returns an error if locking, reading, or writing the settings fails.
  pub fn update_settings<R>(
    &self,
    f: impl FnOnce(&mut Settings) -> R,
  ) -> Result<R> {
    fsutil::update_toml(&self.paths.settings_file(), |s: &mut Settings| {
      Ok(f(s))
    })
  }

  /// Reads mod details for browsing, with a TTL and stale fallback when
  /// offline. Install/update resolution uses the uncached
  /// `ModDb` client.
  ///
  /// # Errors
  /// Returns an error for invalid settings or when no usable response exists.
  pub async fn mod_details(
    &self,
    id: &str,
    freshness: Freshness,
  ) -> Result<moddb::ModDetailsCache> {
    let id = id.trim();
    if id.is_empty() {
      return Err(Error::invalid("empty mod id"));
    }
    let path = self
      .paths
      .cache
      .join("mod-details")
      .join(format!("{}.json", self.moddb.detail_cache_key(id)));
    let max_age =
      i64::from(self.settings()?.mods.index_max_age_hours) * 3_600_000;
    let cached: Option<moddb::ModDetailsCache> =
      fsutil::read_json(&path).ok().flatten();
    let cached = match cached {
      Some(entry)
        if freshness == Freshness::Cached
          && (0..max_age).contains(&(fsutil::now_ms() - entry.fetched_at)) =>
      {
        return Ok(entry);
      },
      cached => cached,
    };
    match self.moddb.mod_details(id).await {
      Ok(details) => {
        let entry = moddb::ModDetailsCache {
          fetched_at: fsutil::now_ms(),
          details,
          refresh_error: None,
        };
        if let Err(error) = fsutil::write_json(&path, &entry) {
          tracing::warn!("could not cache mod details: {error}");
        }
        Ok(entry)
      },
      Err(error @ Error::NotFound { .. }) => {
        let _ = fs::remove_file(&path);
        Err(error)
      },
      Err(error) => {
        match cached {
          Some(mut entry) => {
            entry.refresh_error = Some(error.to_string());
            Ok(entry)
          },
          None => Err(error),
        }
      },
    }
  }

  /// Returns the `ModDB` mod list, using stale cached data if a refresh fails.
  ///
  /// # Errors
  ///
  /// Returns an error if settings cannot be read, or if the request fails
  /// without a usable cache.
  pub async fn mod_index(&self, freshness: Freshness) -> Result<ModIndex> {
    self.mod_index_for(None, freshness).await
  }

  /// Like [`Self::mod_index`], but with `minor` set only lists mods that have
  /// a release for that major.minor game version. Each version is cached
  /// separately, with the same maximum age.
  ///
  /// # Errors
  ///
  /// Returns an error if settings cannot be read, or if the request fails
  /// without a usable cache.
  pub async fn mod_index_for(
    &self,
    minor: Option<(u64, u64)>,
    freshness: Freshness,
  ) -> Result<ModIndex> {
    let path = minor.map_or_else(
      || self.paths.mod_index_file(),
      |m| self.paths.mod_index_file_for(m),
    );
    let max_age = f64::from(self.settings()?.mods.index_max_age_hours);
    let cached = match ModIndex::load_cached(&path) {
      Some(index)
        if freshness == Freshness::Cached && index.age_hours() < max_age =>
      {
        return Ok(index);
      },
      cached => cached,
    };
    let fetched = match minor {
      None => self.moddb.mods(&moddb::Query::default()).await,
      Some(minor) => self.mods_for_minor(minor).await,
    };
    match fetched {
      Ok(mods) => {
        let index = ModIndex {
          fetched_at: fsutil::now_ms(),
          mods,
          refresh_error: None,
        };
        if let Err(e) = index.save(&path) {
          tracing::warn!("could not cache the mod index: {e}");
        }
        Ok(index)
      },
      Err(e) => {
        match cached {
          Some(mut index) => {
            tracing::warn!("using a stale mod index, refresh failed: {e}");
            index.refresh_error = Some(e.to_string());
            Ok(index)
          },
          None => Err(e),
        }
      },
    }
  }

  async fn mods_for_minor(
    &self,
    minor: (u64, u64),
  ) -> Result<Vec<moddb::ModSummary>> {
    let game_versions: Vec<i64> = self
      .moddb
      .game_versions()
      .await?
      .into_iter()
      .filter(|tag| version::minor(&tag.name) == Some(minor))
      .map(|tag| tag.tag_id)
      .collect();
    if game_versions.is_empty() {
      return Ok(Vec::new());
    }
    self
      .moddb
      .mods(&moddb::Query {
        game_versions,
        ..moddb::Query::default()
      })
      .await
  }
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn version_lists_are_cached_per_version() {
    let dir = tempfile::tempdir().unwrap();
    let mut lithic = Lithic::new(Paths::rooted(dir.path())).unwrap();
    // Nothing listens here, so any request fails.
    lithic.moddb = ModDb::with_base(lithic.http.clone(), "http://127.0.0.1:9");
    let index = |name: &str, fetched_at| {
      ModIndex {
        fetched_at,
        mods: vec![moddb::ModSummary {
          name: name.into(),
          ..moddb::ModSummary::default()
        }],
        refresh_error: None,
      }
    };
    index("fresh", fsutil::now_ms())
      .save(&lithic.paths.mod_index_file_for((1, 21)))
      .unwrap();
    let got = lithic
      .mod_index_for(Some((1, 21)), Freshness::Cached)
      .await
      .unwrap();
    assert_eq!(got.mods[0].name, "fresh");
    assert!(got.refresh_error.is_none());

    index("stale", 0)
      .save(&lithic.paths.mod_index_file_for((1, 20)))
      .unwrap();
    let got = lithic
      .mod_index_for(Some((1, 20)), Freshness::Cached)
      .await
      .unwrap();
    assert_eq!(got.mods[0].name, "stale", "a failed refresh falls back");
    assert!(
      got.refresh_error.is_some(),
      "fallback must preserve the refresh failure for callers"
    );
    assert!(
      lithic.mod_index_for(None, Freshness::Cached).await.is_err(),
      "each version has its own cache"
    );
  }
}
