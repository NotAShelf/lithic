use std::{
  env,
  io::Write,
  path::{Path, PathBuf},
  process::Stdio,
};

use lithic_core::{
  Cancel,
  Error,
  Instance,
  fsutil::file_name_string,
  game,
  launch,
};
use serde::{Deserialize, Serialize};
use tokio::{
  io::{AsyncBufReadExt, BufReader},
  process::Command,
};

use crate::{
  Ctx,
  args::{LaunchArgs, LogsArgs},
  ui::{Result, Ui, fail, format_duration},
};

#[expect(
  clippy::print_stdout,
  clippy::print_stderr,
  reason = "dry-run commands go to stdout and game crash diagnostics go to \
            stderr"
)]
pub async fn launch(ctx: &Ctx, args: LaunchArgs) -> Result {
  let instance = ctx.instance(args.id.as_deref())?;

  if args.dry_run {
    let spec = ctx.lithic.launch_spec(&instance)?;
    if ctx.ui.json {
      #[derive(Serialize)]
      struct Out<'a> {
        program:    &'a Path,
        args:       &'a [String],
        cwd:        &'a Path,
        env:        &'a [(String, String)],
        pre_launch: &'a [String],
        post_exit:  &'a [String],
        hook_cwd:   PathBuf,
      }
      return Ui::print_json(&Out {
        program:    &spec.program,
        args:       &spec.args,
        cwd:        &spec.cwd,
        env:        &spec.env,
        pre_launch: &instance.launch.pre_launch,
        post_exit:  &instance.launch.post_exit,
        hook_cwd:   instance.data_dir(),
      });
    }
    if !instance.launch.pre_launch.is_empty() {
      println!(
        "pre-launch (cwd {}): {}",
        instance.data_dir().display(),
        shell_words::join(&instance.launch.pre_launch)
      );
    }
    for (k, v) in &spec.env {
      println!("{k}={v}");
    }
    println!("cd {}", spec.cwd.display());
    println!("{}", spec.command_line());
    if !instance.launch.post_exit.is_empty() {
      println!(
        "post-exit (cwd {}): {}",
        instance.data_dir().display(),
        shell_words::join(&instance.launch.post_exit)
      );
    }
    return Ok(());
  }

  if let Some(version) = instance.game_version.as_deref()
    && !args.no_install
    && game::needs_download(&ctx.lithic.game_installs()?, version)
  {
    ctx.ui.status(format!(
      "Game version {version} is not installed. Downloading it first."
    ));
    let progress = ctx.ui.progress();
    let result = ctx
      .lithic
      .ensure_game(version, &progress.reporter, &Cancel::new())
      .await;
    drop(progress);
    result?;
  }

  if args.detach {
    return detach(ctx, &instance).await;
  }
  let (session, waiter) = ctx.lithic.launch(&instance).await?;
  let pid = session
    .pid
    .map(|p| format!(" (pid {p})"))
    .unwrap_or_default();
  if args.supervised {
    let ready = DetachedReady {
      pid:      session.pid,
      log_path: session.log_path.clone(),
    };
    println!(
      "{}",
      serde_json::to_string(&ready)
        .map_err(|e| Error::parse("launch handshake", e))?
    );
    std::io::stdout()
      .flush()
      .map_err(|e| Error::io("stdout", e))?;
  } else {
    ctx.ui.status(format!(
      "Started {}{pid}. Waiting for the game to close.",
      instance.name
    ));
  }
  let exit = waiter.await?;
  if exit.success || exit.stopped {
    if let Some(error) = &exit.post_hook_error {
      return fail(format!(
        "the game closed, but its post-exit hook failed: {error}"
      ));
    }
    if !args.supervised {
      ctx.ui.success(format!(
        "game closed after {}",
        format_duration(exit.duration_ms)
      ));
    }
    return Ok(());
  }
  let code = exit
    .code
    .map_or_else(|| "a signal".to_string(), |c| format!("code {c}"));
  ctx.ui.error(format!(
    "the game exited with {code} after {}",
    format_duration(exit.duration_ms)
  ));
  if let Some(error) = &exit.post_hook_error {
    ctx.ui.error(format!("post-exit hook failed: {error}"));
  }
  for line in &exit.tail {
    eprintln!("  {line}");
  }
  if let Some(crash) = &exit.crash_report {
    eprintln!("Crash report: {}", crash.display());
  }
  eprintln!("Full output: {}", exit.log_path.display());
  fail("")
}

#[derive(Serialize, Deserialize)]
struct DetachedReady {
  pid:      Option<u32>,
  log_path: PathBuf,
}

/// Keep the launch waiter alive after the invoking terminal process returns.
async fn detach(ctx: &Ctx, instance: &Instance) -> Result {
  use lithic_core::error::IoContext;
  let exe =
    env::current_exe().map_err(|e| Error::io("current executable", e))?;
  let log = instance.logs_dir().join("supervisor.log");
  std::fs::create_dir_all(instance.logs_dir()).at(instance.logs_dir())?;
  let err = std::fs::File::create(&log).at(&log)?;
  let mut command = Command::new(&exe);
  command
    .args(["launch", &instance.id, "--no-install", "--supervised"])
    .env("LITHIC_CONFIG_DIR", &ctx.lithic.paths.config)
    .env("LITHIC_DATA_DIR", &ctx.lithic.paths.data)
    .env("LITHIC_CACHE_DIR", &ctx.lithic.paths.cache)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(err)
    .kill_on_drop(false);
  #[cfg(unix)]
  command.process_group(0);
  #[cfg(windows)]
  command.creation_flags(0x0800_0000);
  let mut child = command.spawn().map_err(|e| Error::io(&exe, e))?;
  let stdout = child
    .stdout
    .take()
    .ok_or_else(|| Error::invalid("missing launch supervisor output"))?;
  let mut reader = BufReader::new(stdout);
  let mut line = String::new();
  if reader
    .read_line(&mut line)
    .await
    .map_err(|e| Error::io(&exe, e))?
    == 0
  {
    let _ = child.wait().await;
    return fail(format!(
      "detached launch failed: {}\nSupervisor log: {}",
      launch::read_tail(&log, 16 * 1024).unwrap_or_default(),
      log.display()
    ));
  }
  let ready: DetachedReady = serde_json::from_str(&line)
    .map_err(|e| Error::parse("launch supervisor response", e))?;
  if ctx.ui.json {
    return Ui::print_json(&ready);
  }
  ctx.ui.success(format!(
    "started {} (pid {}); output goes to {}",
    instance.name,
    ready.pid.map_or_else(|| "?".into(), |p| p.to_string()),
    ready.log_path.display()
  ));
  Ok(())
}

#[expect(
  clippy::print_stdout,
  reason = "log paths and contents are CLI output"
)]
pub fn logs(ctx: &Ctx, args: &LogsArgs) -> Result {
  let instance = ctx.instance(args.id.as_deref())?;
  let files = ctx.lithic.log_files(&instance);

  if args.list {
    if ctx.ui.json {
      return Ui::print_json(&files);
    }
    for f in &files {
      println!("{}", f.display());
    }
    return Ok(());
  }

  let file = if args.game {
    Some(instance.game_logs_dir().join("client-main.log"))
      .filter(|p| p.is_file())
  } else {
    files
      .iter()
      .find(|f| file_name_string(f).starts_with("launch-"))
      .cloned()
  };
  let Some(file) = file else {
    return fail(format!("{} has no logs yet", instance.name));
  };
  let text = launch::read_tail(&file, 256 * 1024)?;
  let start = text.lines().count().saturating_sub(args.lines);
  ctx.ui.status(format!("==> {} <==", file.display()));
  for line in text.lines().skip(start) {
    println!("{line}");
  }
  Ok(())
}
