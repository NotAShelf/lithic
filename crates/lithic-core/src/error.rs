use std::{
  error::Error as StdError,
  fmt,
  io,
  path::{Path, PathBuf},
  result,
};

use crate::auth::AuthError;

pub type Report = misstep::Report<Error>;
pub type Result<T, E = Error> = result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
  Instance,
  GameVersion,
  Mod,
  Release,
  Account,
  World,
}

impl fmt::Display for Kind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::Instance => "instance",
      Self::GameVersion => "game version",
      Self::Mod => "mod",
      Self::Release => "release",
      Self::Account => "account",
      Self::World => "world",
    })
  }
}

#[derive(Debug)]
pub enum Error {
  Io {
    path:   PathBuf,
    source: io::Error,
  },
  Http {
    url:    String,
    source: reqwest::Error,
  },
  Api {
    endpoint: String,
    status:   String,
  },
  Parse {
    what:    String,
    message: String,
  },
  Corrupt {
    path:    PathBuf,
    message: String,
  },
  NotFound {
    kind: Kind,
    id:   String,
  },
  AlreadyExists {
    kind: Kind,
    id:   String,
  },
  InUse {
    what:  String,
    users: Vec<String>,
  },
  NoCompatibleRelease {
    mod_id:       String,
    game_version: String,
  },
  Checksum {
    file:     String,
    expected: String,
    actual:   String,
  },
  Invalid(String),
  Unsupported(String),
  Cancelled,
  Busy(String),
  Running(String),
  Auth(AuthError),
}

impl fmt::Display for Error {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
      Self::Http { url, source } => {
        write!(f, "request to {url} failed: {source}")
      },
      Self::Api { endpoint, status } => {
        write!(f, "{endpoint} answered with status {status}")
      },
      Self::Parse { what, message } => {
        write!(f, "could not parse {what}: {message}")
      },
      Self::Corrupt { path, message } => {
        write!(
          f,
          "{} could not be read and was left untouched: {message}",
          path.display()
        )
      },
      Self::NotFound { kind, id } => write!(f, "{kind} not found: {id}"),
      Self::AlreadyExists { kind, id } => {
        write!(f, "{kind} already exists: {id}")
      },
      Self::InUse { what, users } => {
        write!(f, "{what} is still used by {}", users.join(", "))
      },
      Self::NoCompatibleRelease {
        mod_id,
        game_version,
      } => {
        write!(
          f,
          "no release of {mod_id} works with game version {game_version}"
        )
      },
      Self::Checksum {
        file,
        expected,
        actual,
      } => {
        write!(
          f,
          "checksum mismatch for {file}: expected {expected}, got {actual}"
        )
      },
      Self::Invalid(message) | Self::Unsupported(message) => {
        f.write_str(message)
      },
      Self::Cancelled => f.write_str("the operation was cancelled"),
      Self::Busy(instance) => {
        write!(
          f,
          "{instance} is being changed by another lithic operation, try again \
           when it finishes"
        )
      },
      Self::Running(instance) => write!(f, "instance {instance} is running"),
      Self::Auth(error) => error.fmt(f),
    }
  }
}

impl StdError for Error {
  fn source(&self) -> Option<&(dyn StdError + 'static)> {
    match self {
      Self::Io { source, .. } => Some(source),
      Self::Http { source, .. } => Some(source),
      Self::Auth(source) => Some(source),
      _ => None,
    }
  }
}
impl From<AuthError> for Error {
  fn from(error: AuthError) -> Self {
    Self::Auth(error)
  }
}

impl Error {
  pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
    Self::Io {
      path: path.into(),
      source,
    }
  }
  pub fn http(url: impl Into<String>, source: reqwest::Error) -> Self {
    Self::Http {
      url: url.into(),
      source,
    }
  }
  pub fn parse(what: impl Into<String>, message: impl fmt::Display) -> Self {
    Self::Parse {
      what:    what.into(),
      message: message.to_string(),
    }
  }
  pub fn not_found(kind: Kind, id: impl Into<String>) -> Self {
    Self::NotFound {
      kind,
      id: id.into(),
    }
  }
  pub fn invalid(message: impl Into<String>) -> Self {
    Self::Invalid(message.into())
  }
  #[must_use]
  pub fn is_transient(&self) -> bool {
    match self {
      Self::Http { source, .. } => {
        source.is_timeout()
          || source.is_connect()
          || source.is_request()
          || source.status().is_some_and(|s| s.is_server_error())
      },
      _ => false,
    }
  }
}

pub trait IoContext<T> {
  /// # Errors
  /// Returns the error with path context attached.
  fn at(self, path: impl AsRef<Path>) -> Result<T>;
}
impl<T> IoContext<T> for io::Result<T> {
  fn at(self, path: impl AsRef<Path>) -> Result<T> {
    self.map_err(|e| Error::io(path.as_ref(), e))
  }
}
