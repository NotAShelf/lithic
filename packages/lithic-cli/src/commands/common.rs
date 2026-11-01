use lithic_core::Freshness;

use crate::{
  Ctx,
  ui::{Failure, Result},
};

/// Turns `latest` into the newest stable game version and strips a leading
/// `v` from anything else.
pub(super) async fn resolve_game_version(
  ctx: &Ctx,
  input: &str,
) -> Result<String> {
  let input = input.trim();
  if input.eq_ignore_ascii_case("latest") {
    let manifest = ctx.lithic.game_manifest(Freshness::Cached).await?;
    return manifest
      .latest_stable()
      .map(|r| r.version.clone())
      .ok_or_else(|| Failure("the game release list is empty".to_string()));
  }
  Ok(input.trim_start_matches(['v', 'V']).to_string())
}

/// Notes when no build of `version` is installed, since the first launch
/// downloads it.
pub(super) fn warn_if_not_installed(ctx: &Ctx, version: &str) {
  if ctx.lithic.game_install(version).is_err() {
    ctx.ui.warn(format!(
      "game version {version} is not installed; the first launch downloads \
       it, or run `lithic game install {version}` now"
    ));
  }
}
