mod account;
mod browse;
mod common;
mod desktop;
mod game;
mod instance;
mod launch;
mod mods;
mod pack;
mod settings;

use crate::{
  Ctx,
  args::{Command, ModsCommand},
  ui::Result,
};

pub async fn run(ctx: &Ctx, command: Command) -> Result {
  match command {
    Command::Instance { command: cmd } => instance::run(ctx, cmd).await,
    Command::Mods { command: cmd } => mods::run(ctx, cmd).await,
    Command::List { args } => mods::run(ctx, ModsCommand::List { args }).await,
    Command::Install { args } => {
      mods::run(ctx, ModsCommand::Install { args }).await
    },
    Command::Update { args } => {
      mods::run(ctx, ModsCommand::Update { args }).await
    },
    Command::Remove { args } => {
      mods::run(ctx, ModsCommand::Remove { args }).await
    },
    Command::Search { args } => browse::search(ctx, args).await,
    Command::Info { args } => browse::info(ctx, args).await,
    Command::Game { command: cmd } => game::run(ctx, cmd).await,
    Command::Launch { args } => launch::launch(ctx, args).await,
    Command::Logs { args } => launch::logs(ctx, &args),
    Command::Account { command: cmd } => account::run(ctx, cmd).await,
    Command::Pack { command: cmd } => pack::run(ctx, cmd).await,
    Command::Settings { command: cmd } => settings::run(ctx, cmd),
    Command::DesktopEntry => desktop::install(ctx),
    Command::Completions { .. } => Ok(()),
  }
}
