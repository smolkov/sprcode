# Development

## Build

The toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it on
the first build.

```sh
cargo build --release
./target/release/sprcode --help
```

### Pipeline scripts

`ci/` holds the scripts the GitHub and GitLab pipelines run; they run
locally too:

| Script | Does |
|--------|------|
| `ci/check.sh` | `cargo fmt --check`, `clippy -D warnings`, and `ci/workflows.sh`. |
| `ci/workflows.sh` | The pipeline files keep their hardening: actions pinned by commit, checkouts without the token, secrets only on steps, `cargo publish --no-verify`, no cache in GitLab jobs with artifacts; every GitHub job has a GitLab job (`publish` excepted). |
| `ci/settings.sh` | Checks the GitHub settings that guard a release, read-only (needs `gh`); see [Release](#release). |
| `ci/live.sh build`, `ci/live.sh run` | The live tests against real APIs: built without the keys, run without cargo. |
| `ci/test.sh` | `cargo test`, and the tests of the scripts. |
| `ci/crate.sh [--allow-dirty]` | Packs the crate as crates.io gets it; builds and tests it. |
| `ci/build.sh TARGET` | Release build; Linux targets are musl and checked static. Needs `musl-tools`, or `cargo-zigbuild` for another architecture. |
| `ci/licenses.sh TARGET FILE` | The licence texts of everything linked into the binary, with `cargo-about`; `package.sh` and `deb.sh` ship them. |
| `ci/package.sh TARGET` | `dist/sprcode-VERSION-TARGET.tar.gz`. |
| `ci/deb.sh TARGET` | `dist/sprcode_VERSION-1_ARCH.deb` with `cargo-deb`; `lintian` if installed. |
| `ci/deb-test.sh DEB` | Installs, checks and removes the package; only in a throw-away container. |

## Specification

The behaviour is specified in [`spec/`](../spec/readme.md); changes are proposed
and decided in [`rfcs/`](../rfcs/readme.md) before they are built.

## Release

A tag `vX.Y.Z` releases; the pipelines do the rest (RFC 0020):

1. Move the entries under `Unreleased` in `CHANGELOG.md` into a new section
   `## X.Y.Z - YYYY-MM-DD`.
2. Set `version = "X.Y.Z"` in `Cargo.toml`, run `cargo build` (updates
   `Cargo.lock`), and commit.
3. Push the commit to `main`, then `git tag -a vX.Y.Z -m vX.Y.Z` and push
   the tag, to GitHub and to the GitLab mirror. A tag on a commit that is
   not on `main` releases nothing: the `version` job stops
   (`ci/version.sh on-main`).
4. GitHub audits the dependencies (nothing is built while an advisory
   is open, `ci/audit.sh`), checks, builds all targets (with `cargo
   auditable`), packs, tests the Debian packages,
   and publishes the release with the notes, `SHA256SUMS` and provenance;
   then `cargo publish`, once crates.io is set up (below). GitLab does
   the same, except `cargo publish`: it builds the Linux files (and the
   macOS files on a macOS runner), uploads them with the runner's
   provenance files to its package registry and creates its release.

A version with `-` (`0.2.0-rc.1`) is a pre-release: released on GitHub as
such, not published to crates.io.

### crates.io

To do once:

- The first version is published by hand: `ci/crate.sh`, then
  `cargo publish --locked` with your crates.io token. Publishing cannot be
  undone; a version can only be yanked.
- Then, in the crate's settings on crates.io, add a trusted publisher:
  repository `smolkov/sprcode`, workflow `release.yml`, environment
  `crates-io`. Create the `crates-io` environment in the GitHub repository
  (with yourself as required reviewer, if each publish should wait for
  you). Then set the repository variable `CRATES_IO` to `true`
  (`gh variable set CRATES_IO --body true`); until then the release skips
  crates.io. Later releases publish without a stored token.
- `cargo publish` runs with `--no-verify`: the `check` job already built
  and tested the packed crate, and no dependency's build code runs while
  the token exists.

### GitHub settings

Settings that guard a release (RFC 0049). `sh ci/settings.sh` checks them
and prints one line each; it changes nothing.

| Setting | Value |
|---------|-------|
| Ruleset on tags | Target tags `refs/tags/v*`, active; restrict creations, updates and deletions; only you in the bypass list. |
| Ruleset on `main` | Active; block force pushes; restrict deletions. No required checks or pull requests, so you can still push directly. |
| Environment `crates-io` | Required reviewer: you; admins cannot bypass; deployment branches and tags: selected, tag `v*`. Every publish then waits for your approval in the browser, which a stolen push credential or a coding agent cannot give. |
| Environment `live` | Created before the `ANTHROPIC_API_KEY` secret is added to it; required reviewer: you; deployment branch `main`. |
| Actions, general | Require actions to be pinned to a full-length commit SHA. |
| Advanced security | Dependabot alerts and security updates on. |

### GitLab settings

GitLab project settings (RFC 0053):

| Setting | Value |
|---------|-------|
| Protected tags | `v*`, maintainers only. |
| Pipeline schedules | On the default branch: one daily with the variable `SPRCODE_SCHEDULE` = `daily` (the audit only), one on Mondays with `SPRCODE_SCHEDULE` = `weekly` (every job, newest stable Rust and the MSRV). |
| `SPRCODE_ARM_RUNNER` | Optional: the tag of an arm64 runner. Tests on arm64 and installs the arm64 package before a release. |
| `SPRCODE_MACOS_RUNNER` | Optional: the tag of a macOS shell runner with `rustup`. Tests on macOS, and builds the macOS files of a release. |
| Environment `live` | `ANTHROPIC_API_KEY` (masked, protected); protected, with your approval, where the GitLab tier allows it. |

Without the runner variables the GitLab release has the Linux files only.
