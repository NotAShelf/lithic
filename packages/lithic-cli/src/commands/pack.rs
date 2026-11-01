use std::{env, path::Path};

use comfy_table::Cell;
use lithic_core::{
  fsutil,
  mods::InstallOptions,
  pack::{ExportOptions, ImportResult},
};

use super::common::warn_if_not_installed;
use crate::{
  Ctx,
  args::PackCommand,
  ui::{Result, Ui, fail},
};

#[expect(clippy::print_stdout, reason = "pack metadata is CLI output")]
pub async fn run(ctx: &Ctx, cmd: PackCommand) -> Result {
  match cmd {
    PackCommand::Export {
      id,
      output,
      config,
      bundle_all,
      description,
    } => {
      let instance = ctx.instance(id.as_deref())?;
      let dest = output.unwrap_or_else(|| {
        let name = match fsutil::slugify(&instance.name) {
          s if s.is_empty() => instance.id.clone(),
          s => s,
        };
        env::current_dir()
          .unwrap_or_default()
          .join(format!("{name}.lithicpack.zip"))
      });
      let progress = ctx.ui.progress();
      progress
        .reporter
        .log("Checking which mods are on the ModDB");
      let result = ctx
        .lithic
        .export_pack(&instance, &dest, &ExportOptions {
          description,
          include_config: config,
          bundle_all,
        })
        .await;
      drop(progress);
      let manifest = result?;
      let bundled = manifest.mods.iter().filter(|m| m.file.is_some()).count();
      ctx.ui.success(format!(
        "wrote {} with {} mods ({bundled} included as files)",
        dest.display(),
        manifest.mods.len()
      ));
      Ok(())
    },
    PackCommand::Import { file, name } => {
      import(ctx, &file, name.as_deref()).await
    },
    PackCommand::Show { file } => {
      let manifest = ctx.lithic.read_pack(&file)?;
      if ctx.ui.json {
        return Ui::print_json(&manifest);
      }
      println!("{}", manifest.name);
      if let Some(d) = &manifest.description {
        println!("{d}");
      }
      println!(
        "Game version: {}",
        manifest.game_version.as_deref().unwrap_or("not set")
      );
      let mut table = ctx.ui.table();
      table.set_header(vec!["Mod", "Version", "Source", "Enabled"]);
      for m in &manifest.mods {
        table.add_row(vec![
          Cell::new(&m.id),
          Cell::new(if m.version.is_empty() {
            "latest"
          } else {
            &m.version
          }),
          Cell::new(if m.file.is_some() {
            "included"
          } else {
            "ModDB"
          }),
          Cell::new(if m.enabled { "yes" } else { "no" }),
        ]);
      }
      Ui::print_table(&table);
      Ok(())
    },
  }
}

async fn import(ctx: &Ctx, file: &Path, name: Option<&str>) -> Result {
  let progress = ctx.ui.progress();
  let result = ctx
    .lithic
    .import_pack(file, name, &InstallOptions {
      reporter: progress.reporter.clone(),
      ..InstallOptions::default()
    })
    .await;
  drop(progress);
  let imported = result?;
  print_import(ctx, &imported)
}

fn print_import(ctx: &Ctx, imported: &ImportResult) -> Result {
  for failure in &imported.install.failures {
    ctx.ui.error(format!(
      "{} could not be installed: {}",
      failure.mod_id, failure.error
    ));
  }
  ctx.ui.success(format!(
    "created instance `{}` with {} mods from the ModDB and {} from the pack",
    imported.instance.id,
    imported.install.changes.len(),
    imported.bundled
  ));
  if let Some(version) = &imported.instance.game_version {
    warn_if_not_installed(ctx, version);
  }
  if !imported.install.is_success() {
    return fail(format!(
      "instance `{}` was created, but {} mod(s) could not be installed",
      imported.instance.id,
      imported.install.failures.len()
    ));
  }
  Ok(())
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use clap::Parser;
  use lithic_core::{Error, Lithic, Paths, instance::NewInstance, mods};

  use super::*;
  use crate::args::Cli;

  #[test]
  fn partial_import_is_an_error_without_hiding_the_created_instance() {
    let root = tempfile::tempdir().unwrap();
    let lithic = Lithic::new(Paths::rooted(root.path())).unwrap();
    let instance = lithic
      .create_instance(NewInstance {
        name: "Imported".into(),
        ..NewInstance::default()
      })
      .unwrap();
    let cli =
      Cli::try_parse_from(["lithic", "pack", "import", "pack.zip"]).unwrap();
    let ctx = Ctx {
      lithic,
      ui: Ui::new(&cli.global, toml::Table::new()),
      instance: None,
    };
    let mut imported = ImportResult {
      instance,
      install: mods::Report::default(),
      bundled: 0,
    };
    assert!(print_import(&ctx, &imported).is_ok());
    imported.install.failures.push(mods::Failure {
      mod_id:    "missing".into(),
      needed_by: None,
      error:     Error::invalid("download failed"),
    });
    assert!(print_import(&ctx, &imported).is_err());
    assert!(ctx.lithic.instance(&imported.instance.id).is_ok());
  }
}
