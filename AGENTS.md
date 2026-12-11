# bcloop

A parser of Bitcoin-like blockchains (Bitcoin, Litecoin, Bitcoin Cash) that reads a node's `blk*.dat` files directly, orders the best chain and walks it on many threads; its CLI dumps the unspent outputs to CSV, whose hash160 column feeds [ecloop](https://github.com/vladkens/ecloop)'s bloom filters. One crate, `bcloop`, a library and a binary, published on crates.io. Agents carry out each change end to end by following this file.

Each fact has one source: what bcloop does is `readme.md` and `bcloop --help`, the library API the rustdoc, dependencies `Cargo.toml`, checks the `Makefile`.

## Scope

- Input is a node's blocks directory, read as files: no RPC, no LevelDB, nothing written next to the node's data.
- Change the CLI, the CSV columns or the library API only with the person's approval: ecloop's users and crates.io users read them.
- Add a dependency only with the person's approval; prefer a small own routine. Change dependencies only with `cargo add`, `cargo remove` or `cargo upgrade`, never by hand.

## Code

- Start every `.rs` file with `// Copyright (c) vladkens | MIT License | https://github.com/vladkens/bcloop`, then a `//!` doc whose first sentence says what the file does.
- A file holds one feature (parsing, the walker, a command), not one helper each. Inside a file, `// MARK: <name>` separates its blocks.
- A comment adds what the code doesn't say, briefly: a protocol detail, a spec link, a unit. It never restates the code. Code taken from another project names it in the file's header (project, licence, link to the file).

## Tests

- Unit-test what breaks silently: txids, script kinds, chain order, the obfuscation of blk files. Fixtures are real blocks and transactions as hex, each with its explorer link; tests never touch the network.
- The proof of a change to reading or dumping is a run on a real node's blocks directory (Bitcoin Core synced to some height with `-stopatheight`), checked against the node's own `dumptxoutset` or `gettxoutsetinfo`. Say what was run in the PR.

## Workflow

- Every change reaches `main` through a pull request from its own branch; the person squash-merges it.
- Before committing, run `make check` and `make test`. `make prepare` rewrites files: not a check.
- A commit, and the PR title as the squash commit, is one short lowercase line (`fix: …`, `feat: …`), no body, with its docs in the same commit.
- Ask the person only when what bcloop outputs must change, a dependency is needed, or the request is ambiguous. Otherwise decide and say so in your report.
- CI runners are `ubuntu-latest` and the like, never pinned.
- Keep docs to `readme.md` (users), the rustdoc and `AGENTS.md`. No progress journals, run logs or disclaimer paragraphs.
