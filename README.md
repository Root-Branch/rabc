# rabc

`rabc` is the command-line client for **Root & Branch Cloud**. It manages
workspaces, projects, apps, databases, volumes and object-storage buckets
against the RAB Cloud API — including an interactive two-pane file browser,
remote shells, and streaming logs. Written in Rust (clap + reqwest + ratatui).

## Install

```sh
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/Root-Branch/rabc/releases/latest/download/rabc-installer.sh | sh
```

Prebuilt binaries for Linux (x86_64/aarch64), macOS (x86_64/arm64) and
Windows (x64) are attached to each
[release](https://github.com/Root-Branch/rabc/releases). The installer
verifies SHA-256 checksums before installing.

Or build from source: `cargo install --path .` (requires Rust stable).

## Quick start

```sh
rabc login                  # email + hidden password prompt (MFA supported),
                            # or `rabc login --google` for Google sign-in
rabc workspaces             # list your workspaces
rabc projects rab           # list projects in workspace "rab"
rabc apps rab/wagtail       # list apps in a project
rabc app rab/wagtail/wagtail show
```

## Configuration

Config lives at `~/.config/rabc/config.toml`:

```toml
api_url = "https://cloud-api.app.rootandbranch.io"
kratos_url = "https://kratos.app.rootandbranch.io"
output = "table"            # "table" | "json"
```

Manage it with `rabc config show|set-url|set-kratos-url|set-workspace|set-project`.
Every command also accepts global `--api-url <URL>` and `--output json|table`.

## Addresses

Resources are addressed by a slash path with fuzzy matching, so any
unambiguous prefix works:

```
[workspace/]project/app        e.g. rab/wagtail/wagtail  or just "wagtail"
<app-address>:<pvc>            e.g. rab/wagtail/wagtail/wagtail:wp-pvc   (volumes)
```

`wp` fuzzy-matches `wordpress`. Ambiguous prefixes list the candidates.

## Commands

Singular commands take a target address then a subcommand:
`rabc <command> <address> <subcommand> [options]`. Plural commands list
resources, optionally scoped to a parent address.

| Command | List | Subcommands |
|---|---|---|
| `workspace` | `rabc workspaces [account]` | `create <name>`, `show`, `rename`, `delete`, `permissions` |
| `project` | `rabc projects [workspace]` | `create [workspace] <name>`, `show`, `rename`, `delete` |
| `app` | `rabc apps [project]` | `create`, `show`, `containers`, `start`, `stop`, `scale <n>`, `redeploy`, `resize <tier>`, `deployments`, `logs`, `env`, `varnish-clear`, `delete`, `rename`, `metrics`, `browse`, `cp`, `shell`, `exec` |
| `database` | `rabc databases [project]` | `create`, `show`, `rename`, `delete`, `update`, `deployments`, `logs`, `metrics` |
| `volume` | `rabc volumes [app]` | `<addr>:<pvc> resize <size>`, `backups`, `backup`, `restore <backup-id>` |
| `bucket` | `rabc buckets [project]` | `create`, `show`, `grow`, `delete`, `usage`, `objects` |

Examples:

```sh
rabc app wagtail stop                       # with confirmation prompt
rabc app wagtail scale 2
rabc app wagtail logs                      # last 100 runtime log lines
rabc app wagtail logs run~1 --build        # previous deployment's build logs
rabc app wagtail logs --watch --duration 30 # follow for 30s (great for agents)
rabc app wagtail env                       # edit env vars in $EDITOR
rabc app wagtail env --set KEY=VAL --del OLD_KEY
rabc app create rab/wagtail myapp          # interactive form
rabc app create rab/wagtail myapp --json '{"name":"myapp",...}'   # agent mode
rabc app wagtail browse                    # mc-style two-pane file manager
rabc app wagtail cp local.txt :/remote/path.txt
rabc app wagtail shell --container app
rabc volume rab/wagtail/wagtail/wagtail:wp-pvc backups
```

`rabc app browse` keys: `Tab` switch pane, `↑↓` move, `Enter`/double-click
open, `F5` copy across, `e` edit file, `n`/`m` new file/dir, `c` rename,
`Del` delete, `/` filter, mouse supported.

Deployment logs take a recency ref: `run~0`/`build~0` is the current
deployment, `~1` the previous one, etc.

## Shell completion

```sh
echo 'source <(COMPLETE=zsh rabc)' >> ~/.zshrc     # zsh
# bash:  echo "source <(COMPLETE=bash rabc)" >> ~/.bashrc
# fish:  echo "COMPLETE=fish rabc | source" >> ~/.config/fish/config.fish
```

Completions are context-aware: after `rabc app` only app addresses are
offered, after `rabc volume` app addresses plus PVCs, etc. Filtering is
fuzzy against the full address.

## For AI agents

- Use `--output json` (or per-command `--json`) for machine-readable output.
- `rabc app create <project> <name> --json '<spec>'` (or `--json @file`,
  `--json -` for stdin) creates an app non-interactively.
- `rabc app <addr> logs --json --duration 10` watches logs for a fixed time
  instead of blocking forever.
- Destructive commands prompt for confirmation; agents should use the JSON
  output of read commands and treat prompts as "needs human input".

## Development

```sh
cargo build && cargo test && cargo clippy
```

Releases are built by cargo-dist: push a `vX.Y.Z` tag to trigger
`.github/workflows/release.yml`.
