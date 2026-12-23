# Contributing to Kite

Thanks for taking a look. Kite is a small Rust codebase, and most parts can be worked on without knowing the rest.

## Where to start

- Issues labelled [`good first issue`](https://github.com/khmuhtadin/kite/labels/good%20first%20issue) are scoped to one area and list the files involved.
- Issues labelled [`help wanted`](https://github.com/khmuhtadin/kite/labels/help%20wanted) are bigger and open to anyone.
- Questions and ideas go to [Discussions](https://github.com/khmuhtadin/kite/discussions). Bugs go to [Issues](https://github.com/khmuhtadin/kite/issues/new/choose).

Comment on an issue before you start on it, so two people don't build the same thing.

## Build from a fresh clone

You need macOS 15 or later on Apple Silicon, rustup, git and about 360 MB of disk for CEF.

```sh
git clone https://github.com/khmuhtadin/kite.git
cd kite
```

`.cargo/config.toml` points the build output and CEF at the maintainer's folders. Either edit it, or export your own paths:

```sh
export TARGET="$HOME/kite-target"
export CARGO_TARGET_DIR="$TARGET"
export CEF_PATH="$TARGET/cef"
scripts/fetch-cef.sh      # once; downloads CEF into $TARGET/cef
scripts/run-dev.sh        # builds, bundles without a DMG, launches with hot reload for ui/
```

Logs go to `/tmp/kite.log`. The README's "Build and run" section has the debug commands (`/tmp/kite-cmd`) that let you drive the app from a script.

## Map of the code

| Area | Where | Needs CEF to test? |
|---|---|---|
| Permission engine (what is allowed, what asks) | `crates/kite-perm` | No, pure table tests |
| History, bookmarks, chats, memory index | `crates/kite-store` | No |
| Agent drivers (Claude Code, Codex, ACP, OpenAI-compatible) | `crates/kite-agents` | No |
| MCP server, `kite` command | `crates/kite-mcp` | No for unit tests |
| Page automation over CDP | `crates/kite-automation` | Its integration tests use chrome-headless-shell and skip when it is missing |
| Window, tabs, Luau host | `crates/kite-app` | Yes |
| UI screens (sidebar, agent panel, settings) | `ui/` (Luau) | Yes, hot reloads with `run-dev.sh` |

`INTERFACES.md` describes the contracts between crates, and `ui/host/contract.luau` lists the state keys and actions shared between Rust and Luau. If you change one side of that contract, change the other in the same pull request.

## Before you open a pull request

```sh
cargo test --workspace
```

- Keep a pull request to one change. A bug fix and a refactor are two pull requests.
- For UI changes, add a before and after screenshot.
- For anything that touches `kite-perm`, add a row to its table tests. Permission changes get the closest review, because they decide what an agent may do without asking.
- Don't commit build output, CEF, or anything from `~/Library/Application Support/Kite`.

## Reporting a security issue

Please don't open a public issue for a way around the permission engine or the vault. Use GitHub's private vulnerability reporting on this repository (Security tab, "Report a vulnerability").

## License

By contributing you agree that your work is released under the MIT license, like the rest of Kite.
