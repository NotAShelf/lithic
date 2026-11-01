use std::collections::HashMap;

use comfy_table::Cell;
use lithic_core::{
  Freshness,
  moddb::{self, ModSummary, Query, Sort},
  mods::resolve::{Target, pick_release},
  version,
};

use super::common::resolve_game_version;
use crate::{
  Ctx,
  args::{InfoArgs, SearchArgs, SortArg},
  ui::{Result, Ui, format_count},
};

pub async fn search(ctx: &Ctx, args: SearchArgs) -> Result {
  let query = args.query.join(" ");
  let game = if args.any_version {
    None
  } else {
    match args.game {
      Some(v) => Some(resolve_game_version(ctx, &v).await?),
      None => ctx.optional_instance()?.and_then(|i| i.game_version),
    }
  };

  let remote =
    args.remote || args.author_id.is_some() || !args.tag_id.is_empty();
  let pool: Vec<ModSummary> = if remote {
    let game_versions: Vec<i64> = if let Some(game) = &game {
      let minor = version::minor(game);
      ctx
        .lithic
        .moddb
        .game_versions()
        .await?
        .into_iter()
        .filter(|t| minor.is_some_and(|m| version::minor(&t.name) == Some(m)))
        .map(|t| t.tag_id)
        .collect()
    } else {
      Vec::new()
    };
    if game.is_some() && game_versions.is_empty() {
      return Err(
        lithic_core::Error::invalid(
          "the ModDB knows no matching game version; use --any-version to \
           search all mods",
        )
        .into(),
      );
    }
    ctx
      .lithic
      .moddb
      .mods(&Query {
        text: args.remote.then(|| query.clone()),
        game_versions,
        tags: args.tag_id,
        author: args.author_id,
        order_by: args.server_order.clone(),
        ascending: args.ascending,
        limit: args.server_limit.map(|n| n as usize),
      })
      .await?
  } else {
    let index = ctx
      .lithic
      .mod_index_for(
        game.as_deref().and_then(version::minor),
        freshness(args.refresh),
      )
      .await?;
    if let Some(error) = &index.refresh_error {
      ctx
        .ui
        .warn(format!("showing cached mod list; refresh failed: {error}"));
    }
    index.mods
  };

  let sort = match args.sort {
    SortArg::Relevance if query.trim().is_empty() => Sort::Downloads,
    SortArg::Relevance => Sort::Relevance,
    SortArg::Downloads => Sort::Downloads,
    SortArg::Follows => Sort::Follows,
    SortArg::Trending => Sort::Trending,
    SortArg::Updated => Sort::Updated,
    SortArg::Name => Sort::Name,
  };
  let ranked = if args.remote && (args.server_order.is_some() || args.ascending)
  {
    pool.iter().collect()
  } else {
    moddb::search(&pool, if args.remote { "" } else { &query }, sort)
  };
  let hits: Vec<&ModSummary> = ranked
    .into_iter()
    .filter(|m| !m.mod_ids.is_empty())
    .filter(|m| {
      args.category.iter().all(|category| {
        m.tags.iter().any(|tag| tag.eq_ignore_ascii_case(category))
      })
    })
    .filter(|m| {
      args
        .author
        .as_ref()
        .is_none_or(|author| m.author.eq_ignore_ascii_case(author))
    })
    .filter(|m| {
      args.side.as_ref().is_none_or(|side| {
        m.side
          .as_ref()
          .is_some_and(|s| s.eq_ignore_ascii_case(side))
      })
    })
    .filter(|m| {
      args
        .kind
        .as_ref()
        .is_none_or(|kind| m.kind.eq_ignore_ascii_case(kind))
    })
    .take(args.limit)
    .collect();

  if ctx.ui.json {
    return Ui::print_json(&hits);
  }
  if hits.is_empty() {
    ctx.ui.status("No mods found.");
    return Ok(());
  }
  let style = ctx.ui.style("search");
  let mut table = ctx.ui.table();
  table.set_header(vec![
    style.header("mod_id", "Id"),
    style.header("name", "Name"),
    style.header("author", "Author"),
    style.header("downloads", "Downloads"),
    style.header("summary", "Summary"),
  ]);
  for m in &hits {
    table.add_row(vec![
      style.cell("mod_id", m.mod_ids.first().map_or("", String::as_str)),
      style.cell("name", &m.name),
      style.cell("author", &m.author),
      style.cell("downloads", format_count(m.downloads)),
      style.cell("summary", m.summary.as_deref().unwrap_or("")),
    ]);
  }
  Ui::print_table(&table);
  if let Some(game) = game {
    ctx.ui.status(format!(
      "Showing mods with releases for {}.x; use --any-version to see all",
      version::minor(&game)
        .map_or_else(|| game.clone(), |(a, b)| format!("{a}.{b}"))
    ));
  }
  Ok(())
}

#[expect(
  clippy::print_stdout,
  reason = "mod details and changelogs are CLI output"
)]
pub async fn info(ctx: &Ctx, args: InfoArgs) -> Result {
  let cached = ctx
    .lithic
    .mod_details(&args.id, freshness(args.refresh))
    .await?;
  if let Some(error) = &cached.refresh_error {
    ctx.ui.warn(format!(
      "showing cached mod details; refresh failed: {error}"
    ));
  }
  let details = cached.details;
  let comments = if args.comments {
    ctx.lithic.moddb.comments(details.asset_id).await?
  } else {
    Vec::new()
  };
  if ctx.ui.json {
    return if args.comments {
      Ui::print_json(&serde_json::json!({"mod": details, "comments": comments}))
    } else {
      Ui::print_json(&details)
    };
  }
  let instance = ctx.optional_instance()?;
  let settings = ctx.lithic.settings()?;

  let mut table = ctx.ui.table();
  let mut row = |k: &str, v: String| {
    if !v.is_empty() {
      table.add_row(vec![Cell::new(k), Cell::new(v)]);
    }
  };
  row("Name", details.name.clone());
  row("Id", details.mod_id().unwrap_or_default().to_string());
  row("Author", details.author.clone());
  row("Page", details.page_url());
  row("Side", details.side.clone().unwrap_or_default());
  row("Tags", details.tags.join(", "));
  row("Type", details.kind.clone());
  row("Comments", details.comments.to_string());
  row(
    "Downloads",
    format!(
      "{} ({} follows)",
      format_count(details.downloads),
      format_count(details.follows)
    ),
  );
  row(
    "Latest release",
    details.last_released.clone().unwrap_or_default(),
  );
  for (label, url) in [
    ("Homepage", &details.homepage_url),
    ("Source", &details.source_url),
    ("Issues", &details.issues_url),
    ("Wiki", &details.wiki_url),
    ("Trailer", &details.trailer_url),
  ] {
    row(label, url.clone().unwrap_or_default());
  }
  for url in details
    .screenshots
    .iter()
    .filter_map(|shot| shot.url.as_ref())
  {
    row("Screenshot", url.clone());
  }
  if let Some(instance) = &instance {
    let target = Target {
      game_version:     instance.game_version.clone(),
      allow_prerelease: settings.mods.allow_prerelease,
    };
    let verdict = match pick_release(&details, &target, None) {
      Ok(r) => {
        format!(
          "{} would be installed",
          r.version.clone().unwrap_or_default()
        )
      },
      Err(e) => e.to_string(),
    };
    row(&format!("For {}", instance.name), verdict);
  }
  Ui::print_table(&table);

  let description = moddb::html_to_text(&details.text, 100);
  if !description.is_empty() {
    println!("\n{description}");
  }

  if args.releases {
    let mut releases = ctx.ui.table();
    releases.set_header(vec![
      "Version",
      "Game versions",
      "Released",
      "Downloads",
    ]);
    for r in &details.releases {
      releases.add_row(vec![
        Cell::new(r.version.clone().unwrap_or_default()),
        Cell::new(summarize_tags(&r.tags)),
        Cell::new(r.created.clone().unwrap_or_default()),
        Cell::new(format_count(r.downloads)),
      ]);
    }
    println!();
    Ui::print_table(&releases);
  }

  if args.changelog {
    for r in details.releases.iter().take(5) {
      let Some(changelog) =
        r.changelog.as_deref().filter(|c| !c.trim().is_empty())
      else {
        continue;
      };
      println!("\n{}", r.version.as_deref().unwrap_or("?"));
      println!("{}", moddb::html_to_text(changelog, 100));
    }
  }
  if args.comments {
    let authors: HashMap<i64, String> = ctx
      .lithic
      .moddb
      .authors()
      .await
      .unwrap_or_default()
      .into_iter()
      .map(|a| (a.id, a.name))
      .collect();
    for comment in comments {
      let author = authors
        .get(&comment.user_id)
        .cloned()
        .unwrap_or_else(|| format!("User #{}", comment.user_id));
      println!(
        "\n{author} — {}\n{}",
        comment.created,
        moddb::html_to_text(&comment.text, 100)
      );
    }
  }
  Ok(())
}

const fn freshness(refresh: bool) -> Freshness {
  if refresh {
    Freshness::Refresh
  } else {
    Freshness::Cached
  }
}

/// `1.21.0, 1.21.1, 1.21.2` becomes `1.21.0 to 1.21.2`.
fn summarize_tags(tags: &[String]) -> String {
  let Some((first, rest)) = tags.split_first() else {
    return String::new();
  };
  if rest.is_empty() {
    return first.clone();
  }
  let (first, last) = rest.iter().fold((first, first), |(first, last), tag| {
    (
      if version::compare(tag, first).is_lt() {
        tag
      } else {
        first
      },
      if version::compare(tag, last).is_gt() {
        tag
      } else {
        last
      },
    )
  });
  format!("{first} to {last}")
}

#[cfg(test)]
mod tests {
  use super::summarize_tags;

  #[test]
  fn tag_ranges() {
    let tags =
      |t: &[&str]| t.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
      summarize_tags(&tags(&["1.21.2", "1.21.0", "1.21.10"])),
      "1.21.0 to 1.21.10"
    );
    assert_eq!(summarize_tags(&tags(&["1.20.0"])), "1.20.0");
    assert_eq!(summarize_tags(&[]), "");
  }
}
