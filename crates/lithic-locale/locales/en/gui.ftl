## Window and navigation

window-title = Lithic
window-title-instance = { $name } - Lithic
nav-instances = Instances
nav-browse = Browse mods
nav-games = Game versions
nav-accounts = Accounts
nav-settings = Settings
sidebar-signed-in = Signed in
sidebar-sign-in-again = Sign in again
sidebar-signed-out = Not signed in
sidebar-running = { $count ->
    [one] 1 game running
   *[other] { $count } games running
}
loading = Loading
load-failed = Could not read lithic's data

## Shared words

common-back = Back
common-cancel = Cancel
common-change = Change
common-choose-folder = Choose folder
common-close = Close
common-ok = OK
common-open = Open
common-open-folder = Open folder
common-refresh = Refresh
common-remove = Remove
common-reset = Reset
common-retry = Try again
common-revert = Revert
common-save = Save
common-saving = Saving

toast-dismiss = Dismiss
toast-show-details = Details
toast-hide-details = Hide

## Progress

step-starting = Starting
step-resolving = Looking up mods
step-downloading = Downloading
step-downloading-item = Downloading { $item }
step-verifying = Checking the download
step-extracting = Unpacking
step-installing = Installing
step-cleaning = Tidying up
op-already-running = Something is already running for this. Wait for it to finish.
op-cancelled = Cancelled
op-failed = Something went wrong with { $name }
open-failed = Could not open that

## Launching

launch-failed = The game could not be started
launch-exited = { $name } closed with error code { $code }
launch-lost = Lost track of { $name } while it was running
launch-crash-report = Crash report: { $path }
launch-game-downloading = Vintage Story { $version } is already downloading. Try again when it finishes.

quit-title = Quit while games are running?
quit-body = Games you started keep running, but lithic will not record how long you play them. Downloads in progress are abandoned.
quit-confirm = Quit

link-title = Install from the ModDB
link-mod = Install { $mod }?
link-mod-version = Install { $mod } { $version }?
link-into = Into
link-no-instances = Create an instance first, then use the install button on the ModDB again.

## Migration from 1.x

migrated-title = Your lithic setup was moved
migrated-body = This version of lithic stores things differently, so your old settings were converted. Here is what happened:
migrated-backup = Your old configuration is kept at { $path }
migration-failed-title = Your old settings could not be converted
migration-failed-body = Lithic will keep working, but your instances from the previous version are not here yet. Fix or move the file below and restart lithic.

## Instances

instances-new = New instance
instances-import = Import pack
instances-import-pick = Choose a pack to import
instances-importing = Importing pack:
instances-adopt = Use my existing game data
instances-empty-title = No instances yet
instances-empty-body = An instance is a separate game setup with its own mods, settings and worlds. Create one to get started, or use the game data you already have.
instances-broken = The instance { $id } could not be read: { $error }
instances-game = Vintage Story { $version }
instances-no-game = No game version set
instances-game-missing = Downloads on launch
instances-game-unavailable = Game version not found
instances-played = Played { $total }, last on { $when }
instances-never-played = Not played yet
instances-selected = Selected
instances-running = Running
instances-play = Play
instances-starting = Starting
instances-fetching-game = Downloading game
instances-stop = Stop
instances-create-title = New instance
instances-create = Create
instances-creating = Creating
instances-name = Name
instances-name-placeholder = My modded world
instances-game-version = Game version
instances-pick-game = Choose a version
instances-version-not-installed = { $version } (will be installed)
instances-will-install = Vintage Story { $version } will be downloaded after the instance is created.
instances-releases-unavailable = The list of game releases could not be loaded. You can set the version later.
instances-data-folder = Game data folder
instances-data-default = A new folder inside the instance
instances-data-hint = Pick an existing folder, such as VintagestoryData, to keep using its worlds and settings. Lithic never deletes a folder you chose.
instances-pick-data = Choose the game data folder
instances-all-groups = All groups
instances-ungrouped = Ungrouped
instances-sort-recent = Last played
instances-sort-name = Name
instances-sort-created = Newest created
instances-sort-play-time = Most played
instances-sort-group = Group
instances-preferences-failed = Could not save instance sorting
instances-group-empty = No instances in this group
instances-group-empty-hint = Choose another group or create an instance.
instance-group = Group
instance-notes = Notes

## One instance

instance-back = Back to instances
instance-tab-mods = Mods
instance-tab-mods-count = Mods ({ $count })
instance-tab-browse = Browse
instance-tab-worlds = Worlds
instance-tab-worlds-count = Worlds ({ $count })
instance-tab-logs = Logs
instance-tab-settings = Settings
instance-open-folder = Open folder
instance-clone = Copy
instance-export = Export pack
instance-delete = Delete
instance-select = Make selected
instance-game-not-installed = Vintage Story { $version } (downloads on launch)
instance-game-files-missing = Vintage Story { $version } (files missing, add the install again)
instance-no-game-warning = This instance has no game version, so mods are not checked for compatibility and it cannot be started. Set one in the Settings tab.
instance-filter = Filter mods
instance-add-mods = Add mods
instance-open-mods = Open folder
instance-check-updates = Check for updates
instance-checking = Checking
instance-update-all = Update all ({ $count })
instance-updating = Updating
instance-up-to-date = Every mod is up to date
instance-update-check-failed = Could not check for updates
instance-update = Update
instance-update-to = { $version } available
instance-pin = Pin
instance-unpin = Unpin
instance-pinned = Pinned at { $version }
instance-dependency = Dependency
instance-no-metadata = No mod info
instance-unreadable = Unreadable
instance-problems = Some mods may not load
instance-fix-install = Install it
instance-no-mods-title = No mods installed
instance-no-mods-body = Browse the ModDB to find mods for this instance. Missing dependencies are installed for you.
instance-change-failed = That change could not be made
instance-remove-title = Remove mod
instance-remove-body = Remove { $name }? Dependencies that nothing else needs are removed with it.
instance-remove-body-deps = Remove { $name }? { $dependents } will stop working without it.
instance-removed-mods = Removed { $names }
instance-remove-failed = Could not remove the mod
instance-delete-title = Delete { $name }?
instance-delete-body = Everything in { $path } is deleted, including saved worlds. This cannot be undone.
instance-delete-body-external = The instance is removed from lithic. Its game data in { $path } is kept.
instance-delete-busy = Stop the game and wait for downloads to finish first.
instance-delete-failed = Could not delete the instance
instance-clone-title = Copy instance
instance-copy-name = { $name } (copy)
instance-clone-saves = Copy saved worlds too
instance-clone-mods = Copy mods, disabled mods and pins
instance-clone-game-settings = Copy game settings
instance-clone-mod-config = Copy mod configuration
instance-clone-other-data = Copy other game data
instance-pre-launch = Pre-launch command
instance-post-exit = Post-exit command
instance-hook-hint = Runs in the instance's data folder. Shell-style quoting is supported; pipes and variable expansion require an explicit shell. Context variables: LITHIC_INSTANCE_ID, LITHIC_INSTANCE_NAME, LITHIC_INSTANCE_DIR, LITHIC_INSTANCE_DATA_DIR, LITHIC_GAME_DIR, LITHIC_LAUNCH_LOG. Post-exit also receives LITHIC_GAME_EXIT_CODE and LITHIC_GAME_STOPPED. Leave empty to disable.
instance-bad-hook = Invalid hook command: { $error }
launch-post-hook-failed = { $name } closed, but its post-exit command failed
instance-log-font = Text size
settings-console-font = Console font size
settings-console-buffer = Console history loaded
settings-console-buffer-hint = Maximum tail loaded into the log viewer. Does not truncate log files. Unlimited reads the whole file.
settings-console-buffer-value = { $count } KiB
settings-log-history = Launch logs per instance
settings-log-history-hint = Applies on the next launch. Unlimited keeps every Lithic launch log. The game's own logs are not removed.
settings-log-history-value = { $count } launches
settings-unlimited = Unlimited
settings-shader-cache = Keep compiled shaders between launches
settings-shader-cache-hint = Gives the game its own graphics driver shader cache, so other programs can't evict it. Works with Mesa and NVIDIA drivers. Cache variables you set yourself take precedence. Applies on the next launch.
settings-shader-cache-dir = Shader cache
settings-shader-cache-dir-hint = Shared by all instances. After clearing it, the next launch takes longer while shaders are compiled again.
settings-shader-cache-clear = Clear
settings-shader-cache-cleared = Shader cache cleared ({ $size })
settings-shader-cache-clear-failed = Could not clear the shader cache
instance-cloned = Created { $name }
instance-clone-failed = Could not copy the instance
instance-export-title = Export pack
instance-export-body = A pack lists this instance's mods so others can recreate it. Mods on the ModDB are downloaded when the pack is imported; others are put in the pack itself.
instance-export-config = Include mod settings
instance-export-bundle = Put every mod file in the pack (larger, but works offline)
instance-export-save = Choose where to save
pack-exported = Pack saved to { $path }
instance-no-logs = No logs yet
instance-no-logs-body = Logs appear here once the game has been started.
instance-follow-log = Follow
worlds-open-folder = Open folder
worlds-import = Import world
worlds-import-title = Choose a world to import
worlds-imported = World imported
worlds-duplicate = Duplicate
worlds-duplicated = Saved a copy as { $file }
worlds-delete = Delete world
worlds-delete-title = Delete { $name }?
worlds-delete-body = { $file } is deleted. This cannot be undone.
worlds-deleted = Deleted { $name }
worlds-change-failed = That change could not be made
worlds-busy = Close the game to import, duplicate or delete worlds.
worlds-none-title = No worlds yet
worlds-none-body = Worlds created in the game show up here. You can also import a .vcdbs save.
worlds-saved = Saved { $when }
worlds-played = Played { $time }
worlds-created = Created by { $who } in { $version }
worlds-seed = Seed { $seed }
worlds-copy-seed = Copy seed
worlds-seed-copied = Seed copied
worlds-unreadable = Details unavailable
worlds-unreadable-hint = The file could not be read as a save. It may be damaged.
worlds-edit = Edit world data
worlds-edit-title = Edit world
worlds-edit-body = Changes are written directly to the save file. Close the game before saving whenever possible.
worlds-name = World name
worlds-name-required = A world name is required
worlds-seed-value = World seed
worlds-seed-hint = A 32-bit integer. Changing it does not regenerate existing terrain.
worlds-seed-invalid = The seed must be a 32-bit integer
worlds-saved-changes = World data saved
worlds-force-title = Edit while the game is running?
worlds-force-body = Saving { $name } while Vintage Story is running can corrupt the save. Only continue if you understand the risk.
worlds-force-edit = Save anyway

## Mod settings
mod-settings-edit = Edit mod settings
mod-settings-loading = Mod settings are still loading
mod-settings-none = This instance has no files in ModConfig
mod-settings-title = Mod settings
mod-settings-body = Settings for { $mod }. Choose a file below. JSON files use a form editor; other formats use a safe text editor.
mod-settings-file = Configuration file
mod-settings-item = Item
mod-settings-choose-title = Choose a configuration file
mod-settings-choose-body = This mod has no obvious filename match. Select the file you want to edit.
mod-settings-enabled = Enabled
mod-settings-null = Not set
mod-settings-field-missing = That setting no longer exists
mod-settings-field-invalid = That setting cannot be edited this way
mod-settings-bool-invalid = Enter true or false
mod-settings-number-invalid = Enter a valid number
mod-settings-invalid-json = This JSON file could not be edited as a form: { $error }
mod-settings-saved = Mod settings saved
mod-settings-discard = Discard changes
mod-settings-unsaved = Save or discard the current changes first
playstyle-surviveandbuild = Standard
playstyle-exploration = Exploration
playstyle-wildernesssurvival = Wilderness Survival
playstyle-homosapiens = Homo sapiens
playstyle-creativebuilding = Creative Building
instance-launch-log = Game output, { $when }
instance-log-failed = Could not read the log
instance-account = Account
instance-account-active = Active account ({ $name })
instance-account-none = No account (the game will ask)
instance-account-hint = The account the game signs in with.
instance-args = Game arguments
instance-args-hint = Passed to the game when it starts. Quote values that contain spaces.
instance-bad-args = The game arguments could not be read: { $error }
instance-env = Environment variables
instance-env-hint = One KEY=value per line.
instance-bad-env = "{ $line }" is not KEY=value
instance-wrapper = Start through
instance-wrapper-hint = A program the game is started with, such as gamemoderun or prime-run.
instance-bad-wrapper = The command could not be read: { $error }
instance-mods-dir = Extra mods folder
instance-mods-dir-default = None, mods live in the data folder
instance-mods-dir-hint = Lithic installs mods here and the game also loads them from here.
instance-pick-mods = Choose a mods folder
instance-data-dir = Game data folder
instance-data-internal = Kept inside the instance and deleted with it.
instance-data-external = A folder you chose. Deleting the instance leaves it alone.
instance-name-required = The instance needs a name
instance-saved = Saved

## Mods

mods-count = { $count ->
    [one] 1 mod
   *[other] { $count } mods
}
mods-installed = { $count ->
    [one] Installed 1 mod in { $name }
   *[other] Installed { $count } mods in { $name }
}
mods-updated = { $count ->
    [one] Updated 1 mod in { $name }
   *[other] Updated { $count } mods in { $name }
}
mods-already-installed = Already installed
mods-some-failed = { $count ->
    [one] 1 mod could not be installed
   *[other] { $count } mods could not be installed
}
mods-needed-by = needed by { $name }

problem-missing = { $mod } needs { $dep }, which is not installed
problem-missing-version = { $mod } needs { $dep } { $version } or newer, which is not installed
problem-outdated = { $mod } needs { $dep } { $version } or newer, but { $installed } is installed
problem-disabled = { $mod } needs { $dep }, which is turned off
problem-duplicate = { $mod } is installed more than once: { $files }
problem-unreadable = { $file } could not be read: { $error }

## Browse

browse-search = Search mods
browse-install-into = Install into
browse-pick-instance = Choose an instance
browse-compatible = Only compatible mods
browse-compatible-with = Only mods for { $version }
browse-favorites-only = Favourites only
browse-hide-installed = Hide installed mods
browse-loading = Loading mods from the ModDB
browse-failed = The ModDB could not be reached
browse-no-results = No mods found
browse-no-results-body = Try other words, or turn off the filters.
browse-no-instances = Create an instance first; mods are installed into one.
browse-no-instance = Choose an instance to install into
browse-installed-failed = Could not read the installed mods
browse-favorite-failed = Could not save your favourites
browse-result-count = { $count ->
    [one] 1 mod
   *[other] { $count } mods
}
browse-more = Show more ({ $count } left)
browse-all = All
browse-category = Category
browse-author = Author
browse-filter-side = Side
browse-kind = Type
browse-online-search = Search descriptions online
browse-unknown-game = The ModDB knows no matching game version. Turn off compatibility filtering to search all mods.
browse-by = by { $author }
browse-mod-heading = Mod
browse-downloads-heading = Downloads
browse-downloads = { $count } downloads
browse-side = { $side } only
browse-install = Install
browse-installed = Installed { $version }
browse-update-available = Update available
browse-update-to = Update to { $version }
browse-favorite = Favourite
browse-unfavorite = Unfavourite
browse-details = Details
browse-open-page = Open on the ModDB
browse-source = Source code
browse-issues = Issue tracker
browse-wiki = Wiki
browse-homepage = Homepage
browse-trailer = Trailer
browse-comments = Load / refresh comments ({ $count })
browse-no-comments = No comments yet.
browse-comment-user = User #{ $id }
browse-details-fetched = Details fetched { $time }
browse-details-stale = Showing cached details because refresh failed.
browse-retry-images = Retry failed images
browse-index-fetched = Mod list fetched { $time }
browse-index-stale = Showing a cached mod list because refresh failed.
browse-online-results = Online description matches for “{ $query }”. Refresh restores the full catalogue.
browse-would-install = Version { $version } fits this instance
browse-releases = Releases
browse-changelog = Changelog
browse-install-version = Install this version
browse-pin-hint = Installing a specific version pins the mod to it, so updates leave it alone until you unpin it.
browse-no-game-versions = No game versions listed
browse-version-range = { $from } to { $to }
browse-sort-relevance = Best match
browse-sort-downloads = Most downloaded
browse-sort-trending = Trending
browse-sort-updated = Recently updated
browse-sort-follows = Most followed
browse-sort-name = Name
browse-select = Select for installing together
browse-unselect = Remove from the selection
browse-selected = { $count ->
    [one] 1 mod selected
   *[other] { $count } mods selected
}
browse-install-selected = Install selected
browse-clear-selection = Clear

## Game versions

games-installed = Installed
games-none = No game versions installed yet.
games-by-lithic = Installed by lithic
games-by-you = Added by you
games-missing = Files missing
games-unused = Not used by any instance
games-used-by = Used by { $names }
games-remove-title = Remove Vintage Story { $version }?
games-remove-managed = Its files in { $path } are deleted.
games-remove-external = Lithic forgets this install. Its files in { $path } are kept.
games-remove-failed = Could not remove the game version
games-install-title = Install a version
games-install-hint = Downloads the official build for this computer and checks it before unpacking.
games-pick-version = Choose a version
games-install = Install
games-installing-short = Installing
games-installing = Installing Vintage Story { $version }
games-working = Working
games-show-unstable = Show pre-releases
games-download-size = Download size: { $size }
games-list-unavailable = The list of game releases could not be loaded.
games-unsupported-os = There are no Vintage Story builds for this operating system.
game-installed = Vintage Story { $version } is installed
games-add-title = Use an existing install
games-add-hint = Point lithic at a Vintage Story folder you installed some other way.
games-add-no-folder = No folder chosen
games-add-pick = Choose the Vintage Story folder
games-add-version = Version, such as 1.21.5
games-add = Add
games-adding = Adding
games-added = Added Vintage Story { $version }
games-add-failed = Could not add that install

## Accounts

accounts-none = No accounts yet
accounts-none-body = Sign in with your Vintage Story account so the game starts already logged in.
accounts-add = Add account
accounts-active = Active
accounts-session-missing = No saved session. Sign in again.
accounts-checking = Checking the session
accounts-valid = Signed in
accounts-rejected = The session has expired. Sign in again.
accounts-check-failed = Could not check the session: { $error }
accounts-sign-in-again = Sign in again
accounts-refresh = Check the session again
accounts-uid = Id { $uid }
accounts-entitlements = Entitlements: { $list }
accounts-game-server = Has a game server
accounts-played = Played { $total } in Lithic, last on { $when }
accounts-never-played = Not played in Lithic yet
accounts-make-active = Make active
accounts-logout = Sign out
accounts-logout-title = Sign out?
accounts-logout-body = Lithic will forget { $name } and its session.
accounts-login-title = Sign in to Vintage Story
accounts-email = Email
accounts-password = Password
accounts-login = Sign in
accounts-logging-in = Signing in
accounts-code-title = Two-factor code
accounts-code-hint = Enter the code from your authenticator app.
accounts-verify = Verify
accounts-logged-in = Signed in as { $name }
accounts-change-failed = That change could not be made

## Settings

settings-general = General
settings-theme = Theme
settings-theme-preset = Preset
settings-theme-preset-pick = Choose a preset
settings-start-page = Open on
settings-mods = Mods
settings-prerelease = Offer pre-release mod versions
settings-prerelease-hint = When off, versions like 2.0.0-dev.3 are used only if a mod has nothing else for your game version.
settings-concurrency = Parallel downloads
settings-index-age = Refresh mod metadata after
settings-index-age-hint = Mod lists and details are cached on disk until this age. Their refresh buttons always request fresh data.
settings-index-age-hours = { $count ->
    [one] 1 hour
   *[other] { $count } hours
}
settings-index-age-days = { $count ->
    [one] 1 day
   *[other] { $count } days
}
settings-backups = Back up mods before replacing or removing them
settings-backups-keep = Copies to keep per mod
settings-backups-dir = Backup folder
settings-storage = Storage
settings-game-dir = Game versions folder
settings-game-dir-hint = Where downloaded game versions go. Existing installs are not moved.
settings-path-config = Settings and accounts
settings-path-data = Instances and games
settings-path-cache = Downloads and caches
settings-save-failed = Could not save settings

theme-system = Follow the system
theme-light = Light
theme-dark = Dark
theme-preset = Preset
