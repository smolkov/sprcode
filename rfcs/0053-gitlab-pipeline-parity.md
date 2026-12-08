# GitLab pipeline with the behaviour of the GitHub pipelines

- RFC: 0053
- Status: accepted (built; the runs on the GitLab server are left)
- Milestone: Release (`todo.md`, "Next milestones")
- Spec: [`spec/security.md`](../spec/security.md), "Dependency
  advisories"; RFC 0020 (pipelines), RFC 0037 (audit), RFC 0049
  (hardening)

## Summary

`.gitlab-ci.yml` runs the same checks and releases as
`.github/workflows/ci.yml` and `release.yml`: the same triggers,
schedules, jobs and gates. Where GitLab lacks a runner (macOS, arm64),
the job runs once a runner is named in a project variable, and until
then the difference is written down. `ci/workflows.sh` fails when a
GitHub job has no GitLab job, so the two files do not drift apart again.

## Motivation

The code is pushed to both forges, and GitLab is the forge used at work.
RFC 0020 built `.gitlab-ci.yml` as a smaller copy; since then the GitHub
pipelines grew (MSRV, audit on every push, a daily audit-only schedule,
`ci/version.sh tools`) and GitLab did not follow. A change that is
green on GitLab can still fail on GitHub, and the reverse.

Differences today:

| Area | GitHub | GitLab |
|---|---|---|
| `check` | `version.sh toolchain` and `tools` | `toolchain` only |
| Tests on push | Linux, macOS | Linux |
| MSRV | weekly and manual | missing |
| `stable` | weekly | every schedule |
| Daily schedule | audit only | whole pipeline |
| Audit on push | always | only on `Cargo.lock`, `deny.toml` |
| Cancel older pipelines | not on `main` | also on `main` |
| Pushes that run | `main` and pull requests | every branch |
| Release tests | x86_64, arm64, macOS | x86_64 |
| Release builds | Linux and macOS, arm64 native | Linux, arm64 cross-built |
| `.deb` install test | amd64, arm64 | amd64 |
| Provenance | attested | none |
| crates.io | published | no |
| Dependency updates | Dependabot | none |

## Scope

In:

- Triggers, schedules, cancelling, and the check, test and audit jobs.
- arm64 and macOS jobs on runners named in project variables.
- Provenance of the GitLab release files.
- A guard in `ci/workflows.sh` against drift.
- `readme.md` ("Build", "Release") and `spec/security.md`.

Out:

- crates.io from GitLab: one crate, published once, from GitHub
  **(proposal)**; see open question 2.
- Dependency updates on GitLab (Renovate or similar); see open question 3.
- New `ci/*.sh` logic: both pipelines keep calling the same scripts.

## Design

### Triggers and cancelling

- Branch pipelines run on the default branch only; other branches run as
  merge requests, as GitHub runs `main` and pull requests **(proposal)**.
- `workflow:rules` sets `auto_cancel: on_new_commit: none` for the
  default branch, so a pipeline of `main` is never cancelled, as
  `cancel-in-progress` on GitHub.

### Schedules

GitHub has two crons; GitLab gets two pipeline schedules, told apart by
a schedule variable `SPRCODE_SCHEDULE` **(proposal)**:

- `weekly` (Mondays): every push job, plus `stable` and `msrv`.
- `daily`: `audit` only.

A shared rule (`!reference`) skips every job but `audit` when
`SPRCODE_SCHEDULE` is `daily`. A manual run from the web (`web`) runs
the weekly set, as `workflow_dispatch` does.

### Jobs

- `check` also runs `sh ci/version.sh tools`.
- `msrv`: new, in the `test` stage; reads `rust-version` from
  `Cargo.toml`, installs it with `rustup`, `cargo check --locked
  --all-targets`; weekly schedule and web only.
- `stable`: weekly schedule and web only.
- `audit`: every pipeline (the `changes:` rule goes), and the release
  gate as now.
- `live`: unchanged (manual, protected refs, web); it gets
  `environment: live`, so a protected environment can require approval
  where the GitLab tier allows it.

### Runners for arm64 and macOS

Two optional project variables, as `SPRCODE_ARM_RUNNER` today:

- `SPRCODE_ARM_RUNNER` (exists): on tags, `test:aarch64` runs
  `ci/test.sh`, and `deb-test:arm64` installs the arm64 package in
  Debian and Ubuntu, as on GitHub. The aarch64 binary stays cross-built
  with `cargo-zigbuild` **(proposal)**: the same file, one fewer job on
  a scarce runner. `smoke:aarch64` is replaced by these jobs.
- `SPRCODE_MACOS_RUNNER` (new): `test:macos` on every pipeline, and on
  tags `build:macos` builds `aarch64-apple-darwin` and
  `x86_64-apple-darwin` with `ci/build.sh` and `ci/package.sh`; `upload`
  and `release` take the archives when they exist.

Without the variable the jobs do not run, and the GitLab release has
only the files it can build; `readme.md` says so.

### Provenance

The build jobs and `deb` set `RUNNER_GENERATE_ARTIFACTS_METADATA:
"true"`: the runner writes a SLSA provenance file for the job's artifacts
(`NAME-metadata.json`, named by `artifacts:name`) **(proposal)**. `upload`
puts these files next to the release files and warns when there are
none; the release links what `upload` uploaded (`links.txt`, made with
`release-cli create`), so the links follow the files a pipeline could
build. They are not signed like GitHub's attestations.

### Guard against drift

`ci/workflows.sh` reads the job names of `.github/workflows/*.yml` and
fails when one has no GitLab job of the same name or with that name and
a `:` suffix (`build` → `build:x86_64`). Names that stay GitHub-only
are listed in the script with the reason (`publish`).

## Spec changes

- `spec/security.md`, "Dependency advisories": GitLab audits on every
  push too; its daily schedule runs the audit only.

## Implementation plan

1. **Triggers, schedules, check jobs**
   - Status: in progress (built; the GitLab run is left)
   - Files: `.gitlab-ci.yml`, `spec/security.md`, `readme.md`
   - Result: branch rules, no cancelling on `main`, `SPRCODE_SCHEDULE`,
     `version.sh tools`, `msrv`, `stable` weekly, audit always.
   - Tests: `ci/test.sh` (runs `ci/workflows.sh` on the file); one merge
     request pipeline and both schedules run once on the GitLab server.
2. **arm64 runner jobs**
   - Status: in progress (built; no arm64 runner yet)
   - Files: `.gitlab-ci.yml`, `readme.md`
   - Result: `test:aarch64`, `deb-test:arm64` with `SPRCODE_ARM_RUNNER`.
   - Tests: a pre-release tag on a fork or with the variable set; the
     jobs are skipped without it.
3. **macOS runner jobs**
   - Status: in progress (built; no macOS runner yet)
   - Files: `.gitlab-ci.yml`, `readme.md`
   - Result: `test:macos`, `build:macos`, release links for the darwin
     archives.
   - Tests: as step 2, with `SPRCODE_MACOS_RUNNER`.
4. **Provenance**
   - Status: in progress (built; the pre-release tag is left)
   - Files: `.gitlab-ci.yml`, `readme.md`
   - Result: provenance files in the GitLab release.
   - Tests: a pre-release tag; the files name the job and the commit.
5. **Drift guard**
   - Status: done
   - Files: `ci/workflows.sh`, its tests in `ci/test.sh`
   - Result: a GitHub job without a GitLab job fails `ci/check.sh`.
   - Tests: fixtures with a missing job, a `:`-suffixed job and a
     listed exception.

## Alternatives

- **Generate both files from one description.** One more tool and
  format to learn, for two files that change a few times a year; the
  drift guard is enough.
- **Drop `.gitlab-ci.yml` and mirror only.** GitLab is the forge used
  at work; merge requests there need their pipeline.
- **Build aarch64 natively on GitLab too.** Needs the arm64 runner for
  every release, not only for tests; the cross-built file is the same.

## Decisions

Answers to the open questions (2026-12-07):

1. No arm64 or macOS runner is known on the GitLab server: the jobs are
   built and stay off until `SPRCODE_ARM_RUNNER` or
   `SPRCODE_MACOS_RUNNER` is set.
2. crates.io is published from GitHub only.
3. Dependency updates on GitLab are out of scope.
4. Branch pipelines run for the default branch only; other branches run
   as merge requests.
