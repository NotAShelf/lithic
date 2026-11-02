use std::path::PathBuf;

use caress::Shell;
use lithic_core::instance::InstanceSort;
use pound::{Parse, ValueEnum};

use crate::style::{CellAttr, CellColor};

/// Manage Vintage Story instances, game versions and mods.
///
/// Commands that work on mods act on the selected instance
/// (`lithic instance select`) unless --instance names another one.
#[derive(Debug, Parse)]
#[pound(name = "lithic", version = env!("CARGO_PKG_VERSION"))]
pub struct Cli {
  #[pound(flatten)]
  pub global: Global,

  #[pound(subcommand)]
  pub command: Command,
}

#[derive(Debug, Parse)]
pub struct Global {
  /// Instance to act on instead of the selected one
  #[pound(short, long, global, value_name = "ID")]
  pub instance: Option<String>,

  /// Print machine-readable JSON on stdout
  #[pound(long, global)]
  pub json: bool,

  /// Answer yes to confirmation prompts
  #[pound(short, long, global)]
  pub yes: bool,

  /// Show more log output; repeat for more detail
  #[pound(short, long, global, count)]
  pub verbose: u8,

  /// Only print errors
  #[pound(short, long, global, conflicts_with = "verbose")]
  pub quiet: bool,

  /// When to use colours
  #[pound(long, global, default = auto)]
  pub color: ColorChoice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
  Auto,
  Always,
  Never,
}

#[derive(Debug, Parse)]
pub enum Command {
  /// Create, change and remove instances
  #[pound(alias = ["i"])]
  Instance {
    #[pound(subcommand)]
    command: InstanceCommand,
  },

  /// Manage the mods of an instance
  #[pound(alias = ["m"])]
  Mods {
    #[pound(subcommand)]
    command: ModsCommand,
  },

  /// List the mods of an instance (same as `mods list`)
  List {
    #[pound(flatten)]
    args: ModsListArgs,
  },

  /// Install mods (same as `mods install`)
  Install {
    #[pound(flatten)]
    args: ModsInstallArgs,
  },

  /// Update mods (same as `mods update`)
  Update {
    #[pound(flatten)]
    args: ModsUpdateArgs,
  },

  /// Remove mods (same as `mods remove`)
  Remove {
    #[pound(flatten)]
    args: ModsRemoveArgs,
  },

  /// Search the `ModDB`
  Search {
    #[pound(flatten)]
    args: SearchArgs,
  },

  /// Show a mod's details from the `ModDB`
  Info {
    #[pound(flatten)]
    args: InfoArgs,
  },

  /// Install and manage game versions
  #[pound(alias = ["g"])]
  Game {
    #[pound(subcommand)]
    command: GameCommand,
  },

  /// Start the game for an instance
  Launch {
    #[pound(flatten)]
    args: LaunchArgs,
  },

  /// Show an instance's logs
  Logs {
    #[pound(flatten)]
    args: LogsArgs,
  },

  /// Log in to Vintage Story accounts
  Account {
    #[pound(subcommand)]
    command: AccountCommand,
  },

  /// Export and import modpacks
  Pack {
    #[pound(subcommand)]
    command: PackCommand,
  },

  /// Show and change settings
  #[pound(alias = ["config"])]
  Settings {
    #[pound(subcommand)]
    command: SettingsCommand,
  },

  /// Make install buttons on mods.vintagestory.at open lithic (Linux)
  DesktopEntry,

  /// Print a shell completion script
  Completions { shell: Shell },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum InstanceSortArg {
  Recent,
  Name,
  Created,
  PlayTime,
  Group,
}

impl InstanceSortArg {
  pub const fn core(self) -> InstanceSort {
    match self {
      Self::Recent => InstanceSort::Recent,
      Self::Name => InstanceSort::Name,
      Self::Created => InstanceSort::Created,
      Self::PlayTime => InstanceSort::PlayTime,
      Self::Group => InstanceSort::Group,
    }
  }
}

#[derive(Debug, Parse)]
pub enum InstanceCommand {
  /// List instances
  #[pound(alias = ["ls"])]
  List {
    #[pound(long, default = recent)]
    sort:  InstanceSortArg,
    /// Only this group; an empty value selects ungrouped instances
    #[pound(long)]
    group: Option<String>,
  },

  /// Show one instance
  Show { id: Option<String> },

  /// Create an instance
  Create {
    #[pound(flatten)]
    args: InstanceCreateArgs,
  },

  /// Turn an existing game data folder (such as the stock launcher's
  /// `VintagestoryData`) into an instance without moving it
  Adopt {
    #[pound(flatten)]
    args: InstanceAdoptArgs,
  },

  /// Change an instance's settings
  Edit {
    #[pound(flatten)]
    args: InstanceEditArgs,
  },

  /// Copy an instance, its mods and its settings
  Clone {
    id:                    String,
    name:                  String,
    /// Copy saved worlds too
    #[pound(long)]
    with_saves:            bool,
    #[pound(long)]
    without_mods:          bool,
    #[pound(long)]
    without_game_settings: bool,
    #[pound(long)]
    without_mod_config:    bool,
    #[pound(long)]
    without_other_data:    bool,
  },

  /// Delete an instance and its files (external data folders are kept)
  #[pound(alias = ["rm"])]
  Remove { id: String },

  /// Make an instance the one commands act on by default
  Select { id: String },

  /// Print one of an instance's folders
  Path {
    #[pound(flatten)]
    args: InstancePathArgs,
  },
}

#[derive(Debug, Parse)]
pub struct InstanceCreateArgs {
  pub name:     String,
  /// Folder name; derived from the name when omitted
  #[pound(long)]
  pub id:       Option<String>,
  /// Game version, such as 1.21.5 or `latest`
  #[pound(long, value_name = "VERSION")]
  pub game:     Option<String>,
  /// Use this data folder instead of one inside the instance
  #[pound(long, value_name = "DIR")]
  pub data_dir: Option<PathBuf>,
  /// Also load mods from this folder and install into it
  #[pound(long, value_name = "DIR")]
  pub mods_dir: Option<PathBuf>,
  /// Make the new instance the selected one
  #[pound(long)]
  pub select:   bool,
  #[pound(long, default = "")]
  pub group:    String,
  #[pound(long, default = "")]
  pub notes:    String,
}

#[derive(Debug, Parse)]
pub struct InstanceAdoptArgs {
  /// Data folder to adopt; the stock launcher's is used when omitted
  pub dir:  Option<PathBuf>,
  #[pound(long, default = "Vintage Story")]
  pub name: String,
  #[pound(long, value_name = "VERSION")]
  pub game: Option<String>,
}

#[derive(Debug, Parse)]
pub struct InstanceEditArgs {
  /// Instance to edit; defaults to the selected one
  pub id:          Option<String>,
  #[pound(long)]
  pub name:        Option<String>,
  /// Group name; empty to clear
  #[pound(long)]
  pub group:       Option<String>,
  /// Per-instance notes; empty to clear
  #[pound(long)]
  pub notes:       Option<String>,
  /// Game version, such as 1.21.5 or `latest`
  #[pound(long, value_name = "VERSION", conflicts_with = "no_game")]
  pub game:        Option<String>,
  #[pound(long)]
  pub no_game:     bool,
  /// Account uid or player name to launch with
  #[pound(long, conflicts_with = "no_account")]
  pub account:     Option<String>,
  /// Launch with the active account
  #[pound(long)]
  pub no_account:  bool,
  #[pound(long, value_name = "DIR", conflicts_with = "no_mods_dir")]
  pub mods_dir:    Option<PathBuf>,
  #[pound(long)]
  pub no_mods_dir: bool,
  /// Game arguments, parsed like a shell command line; replaces the current
  /// ones
  #[pound(long, value_name = "ARGS", allow_hyphen_values)]
  pub args:        Option<String>,
  /// Set an environment variable for the game
  #[pound(long, value_name = "KEY=VALUE")]
  pub env:         Vec<String>,
  /// Remove an environment variable
  #[pound(long, value_name = "KEY")]
  pub unset_env:   Vec<String>,
  /// Program to start the game through, such as `gamemoderun`; empty to clear
  #[pound(long, value_name = "COMMAND", allow_hyphen_values)]
  pub wrapper:     Option<String>,
  /// Command before launch, parsed into arguments; empty to disable
  #[pound(long, value_name = "COMMAND", allow_hyphen_values)]
  pub pre_launch:  Option<String>,
  /// Command after exit; empty to disable
  #[pound(long, value_name = "COMMAND", allow_hyphen_values)]
  pub post_exit:   Option<String>,
}

#[derive(Debug, Parse)]
pub struct InstancePathArgs {
  pub id:   Option<String>,
  #[pound(long, group = "which")]
  pub data: bool,
  #[pound(long, group = "which")]
  pub mods: bool,
  #[pound(long, group = "which")]
  pub logs: bool,
}

#[derive(Debug, Parse)]
pub enum ModsCommand {
  /// List installed mods
  #[pound(alias = ["ls"])]
  List {
    #[pound(flatten)]
    args: ModsListArgs,
  },
  /// Install mods from the `ModDB`
  #[pound(alias = ["add"])]
  Install {
    #[pound(flatten)]
    args: ModsInstallArgs,
  },
  /// Update mods, or list available updates with --check
  Update {
    #[pound(flatten)]
    args: ModsUpdateArgs,
  },
  /// Remove mods
  #[pound(alias = ["rm"])]
  Remove {
    #[pound(flatten)]
    args: ModsRemoveArgs,
  },
  /// Turn mods on
  Enable { mods: Vec<String> },
  /// Turn mods off without removing them
  Disable { mods: Vec<String> },
  /// Keep a mod on a version; updates skip it
  Pin {
    #[pound(value_name = "MOD")]
    id:      String,
    /// Defaults to the installed version
    version: Option<String>,
  },
  /// Let updates move a mod again
  Unpin {
    #[pound(value_name = "MOD")]
    id: String,
  },
  /// Report missing, outdated, duplicate and unreadable mods
  Check,
}

#[derive(Debug, Parse)]
pub struct ModsListArgs {
  /// Also show the file name of each mod
  #[pound(long)]
  pub files: bool,
}

#[derive(Debug, Parse)]
pub struct ModsInstallArgs {
  /// Mod ids, id@version, `ModDB` links or vintagestorymodinstall:// links
  #[pound(min_values = "1", value_name = "MOD")]
  pub mods:      Vec<String>,
  /// Do not install missing dependencies
  #[pound(long)]
  pub no_deps:   bool,
  /// Download again even if the version is already installed
  #[pound(long)]
  pub reinstall: bool,
}

#[derive(Debug, Parse)]
pub struct ModsUpdateArgs {
  /// Only these mods; all when omitted
  #[pound(value_name = "MOD")]
  pub mods:  Vec<String>,
  /// Only list what would be updated
  #[pound(long, alias = ["dry-run"])]
  pub check: bool,
}

#[derive(Debug, Parse)]
pub struct ModsRemoveArgs {
  #[pound(min_values = "1", value_name = "MOD")]
  pub mods:      Vec<String>,
  /// Keep dependencies that nothing else needs
  #[pound(long)]
  pub keep_deps: bool,
}

#[derive(Debug, Parse)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "command-line flags are independent toggles"
)]
pub struct SearchArgs {
  pub query:        Vec<String>,
  #[pound(long, default = relevance)]
  pub sort:         SortArg,
  #[pound(long, default = "25")]
  pub limit:        usize,
  /// Only mods with a release for this game version (the instance's by
  /// default when one is selected)
  #[pound(long, value_name = "VERSION", conflicts_with = "any_version")]
  pub game:         Option<String>,
  /// Do not filter by game version
  #[pound(long)]
  pub any_version:  bool,
  /// Fetch a fresh mod list instead of the cached one
  #[pound(long)]
  pub refresh:      bool,
  /// Search full descriptions online instead of the cached summaries
  #[pound(long)]
  pub remote:       bool,
  /// Category name from the mod listing (repeat to require multiple
  /// categories)
  #[pound(long)]
  pub category:     Vec<String>,
  /// Category ID used by the server (repeat for AND matching)
  #[pound(long)]
  pub tag_id:       Vec<i64>,
  /// Filter online by author ID
  #[pound(long)]
  pub author_id:    Option<i64>,
  /// Filter by author name
  #[pound(long)]
  pub author:       Option<String>,
  #[pound(long)]
  pub side:         Option<String>,
  #[pound(long)]
  pub kind:         Option<String>,
  /// Server ordering; preserves the server's result order
  #[pound(long, requires = remote, validate = validate_server_order)]
  pub server_order: Option<String>,
  #[pound(long, requires = remote)]
  pub ascending:    bool,
  /// Bound an online discovery list; this is not pagination
  #[pound(long, requires = remote, min = "1")]
  pub server_limit: Option<u32>,
}

fn validate_server_order(value: &str) -> Result<(), &'static str> {
  if [
    "asset.created",
    "lastreleased",
    "downloads",
    "follows",
    "comments",
    "trendingpoints",
  ]
  .contains(&value)
  {
    Ok(())
  } else {
    Err(
      "expected asset.created, lastreleased, downloads, follows, comments, or \
       trendingpoints",
    )
  }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SortArg {
  Relevance,
  Downloads,
  Follows,
  Trending,
  Updated,
  Name,
}

#[derive(Debug, Parse)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "command-line flags are independent toggles"
)]
pub struct InfoArgs {
  #[pound(value_name = "MOD")]
  pub id:        String,
  /// List every release
  #[pound(long)]
  pub releases:  bool,
  /// Show the changelog of the newest releases
  #[pound(long)]
  pub changelog: bool,
  /// Include the mod's discussion (JSON includes both mod and comments)
  #[pound(long)]
  pub comments:  bool,
  /// Refresh cached mod details
  #[pound(long)]
  pub refresh:   bool,
}

#[derive(Debug, Parse)]
pub enum GameCommand {
  /// Installed game versions
  #[pound(alias = ["ls"])]
  List,
  /// Versions that can be installed
  Available {
    /// Include release candidates and pre-releases
    #[pound(long)]
    unstable: bool,
    #[pound(long, default = "20")]
    limit:    usize,
  },
  /// Download and install a version for this computer
  Install {
    /// A version such as 1.21.5, or `latest`
    version: String,
  },
  /// Register a game folder you installed yourself
  Add { version: String, path: PathBuf },
  /// Forget a version; files are deleted only if lithic installed it
  #[pound(alias = ["rm"])]
  Remove { version: String },
  /// Download an archive or installer without installing it
  Download {
    version:  String,
    #[pound(long)]
    platform: Option<PlatformArg>,
    /// Defaults to the download folder from settings
    #[pound(long, value_name = "DIR")]
    dir:      Option<PathBuf>,
  },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PlatformArg {
  Linux,
  Windows,
  MacX64,
  MacArm64,
  LinuxServer,
  WindowsServer,
}

#[derive(Debug, Parse)]
#[expect(
  clippy::struct_excessive_bools,
  reason = "command-line flags are independent toggles"
)]
pub struct LaunchArgs {
  /// Instance to start; defaults to the selected one
  pub id:         Option<String>,
  /// Return after launch; a background supervisor records play time and runs
  /// hooks
  #[pound(long)]
  pub detach:     bool,
  /// Print the command instead of running it
  #[pound(long)]
  pub dry_run:    bool,
  /// Fail instead of downloading the instance's game version when it is not
  /// installed
  #[pound(long)]
  pub no_install: bool,
  #[pound(long, hidden, conflicts_with = [detach, dry_run])]
  pub supervised: bool,
}

#[derive(Debug, Parse)]
pub struct LogsArgs {
  pub id:    Option<String>,
  /// Lines to show
  #[pound(short = 'n', long, default = "60")]
  pub lines: usize,
  /// Show the game's client-main.log instead of lithic's launch output
  #[pound(long)]
  pub game:  bool,
  /// List log files instead of printing one
  #[pound(long)]
  pub list:  bool,
}

#[derive(Debug, Parse)]
pub enum AccountCommand {
  /// Log in; prompts for the password and a two-factor code if needed
  Login {
    #[pound(long)]
    email:          Option<String>,
    /// Read the password from standard input
    #[pound(long)]
    password_stdin: bool,
    /// Two-factor code, if you already have one
    #[pound(long, value_name = "CODE")]
    code:           Option<String>,
  },
  /// Known accounts
  #[pound(alias = ["ls"])]
  List,
  /// Check an account's session and show what the auth server reports
  Info { account: String },
  /// Use this account for instances that do not name one
  Switch { account: String },
  /// Forget an account and its session
  Logout { account: String },
}

#[derive(Debug, Parse)]
pub enum PackCommand {
  /// Write an instance to a pack file
  Export {
    /// Instance; defaults to the selected one
    id:          Option<String>,
    #[pound(short, long, value_name = "FILE")]
    output:      Option<PathBuf>,
    /// Include mod settings (`ModConfig`)
    #[pound(long)]
    config:      bool,
    /// Put every mod file in the pack so it installs without the `ModDB`
    #[pound(long)]
    bundle_all:  bool,
    #[pound(long)]
    description: Option<String>,
  },
  /// Create a new instance from a pack file
  Import {
    file: PathBuf,
    #[pound(long)]
    name: Option<String>,
  },
  /// Show what a pack contains
  Show { file: PathBuf },
}

#[derive(Debug, Parse)]
pub enum SettingsCommand {
  /// All settings
  Show,
  /// One setting, by dotted key such as `mods.allow_prerelease`
  Get { key: String },
  /// Change a setting
  Set { key: String, value: String },
  /// Reset a setting to its default
  Unset { key: String },
  /// Where lithic keeps its files
  Paths,
  /// Colours of the `list` and `search` tables
  Table {
    #[pound(subcommand)]
    command: TableCommand,
  },
}

#[derive(Debug, Parse)]
pub enum TableCommand {
  /// Current table colours
  Show,
  /// Colour a column
  Set {
    table:     TableName,
    part:      TablePart,
    column:    String,
    #[pound(long)]
    color:     Option<CellColor>,
    #[pound(long)]
    attribute: Option<CellAttr>,
  },
  /// Go back to the default colours
  Reset { table: Option<TableName> },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum TableName {
  List,
  Search,
}

impl TableName {
  pub const fn key(self) -> &'static str {
    match self {
      Self::List => "list",
      Self::Search => "search",
    }
  }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum TablePart {
  Headers,
  Cells,
}

impl TablePart {
  pub const fn key(self) -> &'static str {
    match self {
      Self::Headers => "headers",
      Self::Cells => "cells",
    }
  }
}

#[cfg(test)]
#[expect(
  clippy::unwrap_used,
  clippy::panic,
  reason = "test setup and assertions intentionally fail on error"
)]
mod tests {
  use pound::Parse;

  use super::*;

  #[test]
  fn global_flags_work_after_subcommands() {
    let cli = Cli::try_parse_from(["list", "-v", "--json", "-i", "x"]).unwrap();
    assert_eq!(cli.global.verbose, 1);
    assert!(cli.global.json);
    assert_eq!(cli.global.instance.as_deref(), Some("x"));
  }

  #[test]
  fn hyphenated_game_args_are_accepted() {
    let cli =
      Cli::try_parse_from(["instance", "edit", "--args", "-x --connect host"])
        .unwrap();
    let Command::Instance {
      command: InstanceCommand::Edit { args: edit },
    } = cli.command
    else {
      panic!("wrong command");
    };
    assert_eq!(edit.args.as_deref(), Some("-x --connect host"));
  }
}
