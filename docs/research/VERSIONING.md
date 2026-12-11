# Versioning policy

**Status:** proposed; effective when adopted.
**Scope:** the TrialScope repository (`trialScope`; code identifiers still say
`browspriv`): the Rust workspace (5 crates), the Python tooling package, the
React web app, the on-disk index, the eligibility rules artifact, the public
HTTP API, deployments, git tags, and CI.
**Owner:** solo maintainer.
**Last updated:** 2026-12-11.

> **Policy in one paragraph.** TrialScope has **one product version**,
> `MAJOR.MINOR.PATCH` under Semantic Versioning 2.0.0. Every deployable part of
> the repo shares it. The HTTP API carries only its **major** version in the
> path (`/api/v1`). On-disk record, index, and rules formats carry their own
> **independent format versions**. Releases are annotated git tags `vX.Y.Z`,
> cut only from a commit whose CI is green, with a curated Keep a Changelog
> entry. Commits follow Conventional Commits so the bump is mechanical, but the
> changelog is written for humans, not generated from the log.

---

## 0. Where the project is today (verified 2026-12-11)

| Area | Observed state |
|---|---|
| Rust workspace | `Cargo.toml` has `[workspace.package] version = "0.1.0"`; all five crates use `version.workspace = true` |
| Web | `web/package.json`: `"name": "web"`, `"private": true`, `"version": "0.1.0"` |
| Python | `python/pyproject.toml`: `name = "browspriv-python"`, `version = "0.1.0"` |
| OpenAPI | `docs/api/openapi.yaml`: `openapi: 3.1.0`, `info.version: 1.0.0` |
| HTTP API | `/healthz`, `/api/v1/search`, `/api/v1/suggest`, `/api/v1/match`, `/api/v1/profile/extract`, `/api/v1/trial/{nct_id}`, `/api/v1/stats`, `POST /admin/reload` |
| Segment format | header `format version u32 = 3`; readers accept 2 and 3 and refuse 1 or unknown (`docs/formats.md`) |
| Trial record schema | `SCHEMA_VERSION = "1.0.0"` in `python/ingest/schema.py`; parsed store at `data/parsed/v1` |
| Rules artifact | `data/eligibility/v1..v3`; each manifest has `format_version: 1` and `parser_version` (`2.1.0` in v3) |
| Index generation | `data/indexes/v2` (latest local build), `v2.old`; immutable generation directories (ADR 015) |
| Git tag | one local annotated tag `v1.0`, created 2026-12-06, pointing at `5dfa678` ("tests:"), 85 commits behind `main`; no `v1.1` tag exists locally |
| Changelog | none (`CHANGELOG.md` does not exist) |
| CI | one workflow, `.github/workflows/ci.yml`, on push, PR, and nightly; `ci-status` is the aggregate job; no job publishes a release or creates a tag |
| Runtime version | `/healthz` returns the string `ok`; `/api/v1/stats` exposes `index_version` and `snapshot_date`, but no server/product version |
| Remote | `https://github.com/NobleChicken97/trialScope.git` |

Two conclusions follow from the table. First, the manifests say `0.1.0` while a
`v1.0` tag exists: the tag name is not SemVer, and the two numbers describe
different things. Second, data formats already have their own version numbers,
but they are expressed in three different ways (SemVer string, integer, and
directory name). The policy below keeps that separation and makes each number
mean one thing.

The remote tag state could not be checked in this session (`git ls-remote` did
not return), so treat `v1.0` as possibly published. Do not move or delete it
either way.

---

## 1. What the standards actually say

### 1.1 Semantic Versioning 2.0.0

The specification's summary is the rule most changes are judged against:

> "Given a version number MAJOR.MINOR.PATCH, increment the:
> 1. MAJOR version when you make incompatible API changes
> 2. MINOR version when you add functionality in a backward compatible manner
> 3. PATCH version when you make backward compatible bug fixes" [1]

The clauses that matter most for a small product:

> "1. Software using Semantic Versioning MUST declare a public API. This API
> could be declared in the code itself or exist strictly in documentation.
> However it is done, it SHOULD be precise and comprehensive." [1]

> "2. A normal version number MUST take the form X.Y.Z where X, Y, and Z are
> non-negative integers, and MUST NOT contain leading zeroes. X is the major
> version, Y is the minor version, and Z is the patch version. Each element
> MUST increase numerically. For instance: 1.9.0 -> 1.10.0 -> 1.11.0." [1]

> "3. Once a versioned package has been released, the contents of that version
> MUST NOT be modified. Any modifications MUST be released as a new version." [1]

> "4. Major version zero (0.y.z) is for initial development. Anything MAY
> change at any time. The public API SHOULD NOT be considered stable." [1]

> "5. Version 1.0.0 defines the public API. The way in which the version number
> is incremented after this release is dependent on this public API and how it
> changes." [1]

Pre-release identifiers order before the release they qualify:

> "Example: 1.0.0-alpha < 1.0.0-alpha.1 < 1.0.0-alpha.beta < 1.0.0-beta <
> 1.0.0-beta.2 < 1.0.0-beta.11 < 1.0.0-rc.1 < 1.0.0." [1]

And the `v` prefix belongs to the tag, not to the version:

> "No, 'v1.2.3' is not a semantic version. However, prefixing a semantic
> version with a 'v' is a common way (in English) to indicate it is a version
> number... Example: `git tag v1.2.3 -m "Release version 1.2.3"`, in which case
> 'v1.2.3' is a tag name and the semantic version is '1.2.3'." [1]

**Consequence for TrialScope.** SemVer governs the product version, not every
artifact in the repository. The specification requires a declared public API;
for this project that declaration is Section 2.5. The 0.y.z clause is why the
current `0.1.0` manifests cannot honestly describe a deployed product with a
public `/api/v1`: either the product is pre-1.0 and the API is unstable, or it
is 1.x. This policy chooses 1.x and says so.

### 1.2 Keep a Changelog 1.1.0

> "A changelog is a file which contains a curated, chronologically ordered list
> of notable changes for each version of a project." [2]

Its guiding principles are the quality bar:

> "- Changelogs are for humans, not machines.
> - There should be an entry for every single version.
> - The same types of changes should be grouped.
> - Versions and sections should be linkable.
> - The latest version comes first.
> - The release date of each version is displayed.
> - Mention whether you follow Semantic Versioning." [2]

The six standard groups are `Added`, `Changed`, `Deprecated`, `Removed`,
`Fixed`, and `Security` [2]. An `Unreleased` section at the top is the
recommended way to collect work before a release:

> "Keep an `Unreleased` section at the top to track upcoming changes... At
> release time, you can move the `Unreleased` section changes into a new
> release version section." [2]

And the point of the file is precisely what a commit log is not:

> "Don't let your friends dump git logs into changelogs." [2]

> "If you do nothing else, list deprecations, removals, and any breaking
> changes in your changelog." [2]

Dates should be ISO 8601 (`YYYY-MM-DD`) because they are unambiguous [2].

### 1.3 Conventional Commits 1.0.0

The message shape is:

> ```
> <type>[optional scope]: <description>
>
> [optional body]
>
> [optional footer(s)]
> ```
>
> [3]

The mapping to SemVer is stated as a correlation, not a hard rule:

> "1. fix: a commit of the type `fix` patches a bug in your codebase (this
> correlates with PATCH in Semantic Versioning).
> 2. feat: a commit of the type `feat` introduces a new feature to the
> codebase (this correlates with MINOR in Semantic Versioning).
> 3. BREAKING CHANGE: a commit that has a footer `BREAKING CHANGE:`, or appends
> a `!` after the type/scope, introduces a breaking API change (correlating
> with MAJOR in Semantic Versioning). A BREAKING CHANGE can be part of commits
> of any type." [3]

Other types are allowed, but do not imply a release:

> "Additional types are not mandated by the Conventional Commits specification,
> and have no implicit effect in Semantic Versioning (unless they include a
> BREAKING CHANGE)." [3]

A breaking change must be visible in the header or the footer:

> "Breaking changes MUST be indicated in the type/scope prefix of a commit, or
> as an entry in the footer." [3]

> "If included as a footer, a breaking change MUST consist of the uppercase
> text BREAKING CHANGE, followed by a colon, space, and description..." [3]

Tooling may infer a bump from commit types, but the changelog remains a
curated document; Conventional Commits explicitly lists changelog generation
as a reason to use it, not as a replacement for editing it [3]. Reverts are not
specified; the recommendation is a `revert` type with a footer naming the
reverted SHAs [3].

### 1.4 Data and file formats version separately

Three established formats show the same pattern: the bytes on disk have a
format version, and the software that reads them has a different version.

**SQLite.** The database header carries a file-format *read* version and a
file-format *write* version, separate from the SQLite library version:

> "The file format write version and file format read version at offsets 18 and
> 19 are intended to allow for enhancements of the file format in future
> versions of SQLite... If a database file with a read version greater than 2
> is encountered, then that database cannot be read or written." [4]

SQLite also records the library version that last wrote the file:

> "The 4-byte big-endian integer at offset 96 stores the SQLITE_VERSION_NUMBER
> value for the SQLite library that most recently modified the database file." [4]

That is two numbers for two questions: *can this reader open the file?* and
*which producer wrote it?*

**Apache Avro.** A data file carries the writer's schema, and readers resolve
differences explicitly:

> "Therefore, files or systems that store Avro data should always include the
> writer's schema for that data." [5]

> "Named types and fields may have aliases... This facilitates both schema
> evolution as well as processing disparate datasets." [5]

> "Default values are only used to fill in missing data when reading." [5]

**Protocol Buffers.** Evolution is governed by field numbers, not by the
software release:

> "Adding new fields is safe." [6]

> "Similarly, messages created by your new code can be parsed by your old code:
> old binaries simply ignore the new field when parsing." [6]

> "Field numbers should never be reused." [6]

> "To make sure this doesn't happen, add your deleted field number to the
> `reserved` list." [6]

**The convention that follows.** A data format gets an explicit version in the
artifact itself (header or manifest). A reader either accepts a known set of
versions or refuses with an error; it never guesses. Additive changes keep the
major format number and are tolerated by old readers (unknown fields ignored,
missing optional fields defaulted). Breaking changes increment the format
number. The producer's own version is recorded separately so a result can be
attributed to the tool that made it.

### 1.5 API versioning: path vs header

Google's API versioning guidance puts only the major version in the interface:

> "Google APIs must not expose minor or patch version numbers. For example,
> Google APIs use `v1`, not `v1.0`, `v1.1`, or `v1.4.2`. From a user's
> perspective, major versions are updated in place with minor/patch equivalent
> changes, and users receive new functionality without migration." [7]

Stripe versions with a dated identifier and a request header, pinned per
account:

> "Requests made with curl use your Stripe account's default API version...
> unless you override it by setting the `Stripe-Version` header." [8]

GitHub also uses a header (`X-GitHub-Api-Version`) with a date value, and
publishes what counts as breaking:

> "Breaking changes will be released in a new API version." [9]

Its list includes removing or renaming an operation, parameter, or response
field; adding a required parameter; making an optional parameter required;
changing a type; removing an enum value; adding a validation rule; and changing
authentication or authorization requirements [9].

Microsoft's API design guidance compares the mechanisms: URI versioning is
simple for clients and routing but "can become unwieldy as the web API matures
through several iterations"; header versioning needs more client and cache
logic [10].

**Decision for TrialScope.** Use **path versioning with the major only**
(`/api/v1`). The primary client is a browser app served from the same origin,
where a path is the least error-prone thing to route and cache; headers and
dated versions add machinery a solo project does not need. Never put a
minor/patch in the path. A breaking change gets a new major path (`/api/v2`)
served alongside the old one during migration. The API version and the product
version are independent axes; see Section 2.3.

### 1.6 Monorepo versioning: one version or many

Nx's release tooling documents independent releases [13] and states when they
pay off:

> "Nx Release supports releasing projects independently. This is useful when
> you have a monorepo with projects that are not released on the same schedule.
> ... This allows the version of each project to differ over time." [12]

Rust's workspace inheritance makes the unified model cheap: `[workspace.package]`
can define `version`, and members inherit it with `version.workspace = true`
[11].

**Decision for TrialScope.** Use **one product version for the whole repo**.
Nothing here is published to crates.io, npm, or PyPI; the server, web bundle,
and Python tooling are built and deployed together. Per-package versions would
create drift with no consumer that benefits. The exceptions are the data
formats and the API major, which are separate *contracts*, not separate
*products*.

---

## 2. TrialScope policy

### 2.1 Vocabulary

| Term | Example | What it identifies | Who consumes it |
|---|---|---|---|
| Product version | `1.1.0` | The release of the deployed system as a whole | Users, operators, changelog |
| API contract version | `v1` | The breaking-contract major of the HTTP API | Browser app, any API client |
| Index generation | `v2` | One immutable build of the index | The running server, rollback |
| Segment format | `3` | Byte layout of `segment.bpvs` | The indexer and server readers |
| Store schema | `1.0.0` | Fields and meaning of a parsed trial record | Python ingest and downstream tools |
| Rules layout | `1` | File set and record fields of the rules artifact | The eligibility parser and server |
| Eligibility parser | `2.1.0` | Extraction behavior that produced a rules file | Anyone comparing results |
| Build metadata | `+g6122da3` | The commit a binary was built from | Operators, logs, support |

Only the first row is "the version" in conversation. The others are always
named with their artifact ("index format 3", "rules layout 1") to avoid the
ambiguity this policy exists to remove.

### 2.2 The product version and its single source of truth

**P1. There is one product version.** It is SemVer `MAJOR.MINOR.PATCH`. It
describes the release, not any one crate.

**P2. Canonical location: a root `VERSION` file**, one line, no `v`, no build
metadata (for example `1.1.0`). A language-neutral file is used because the
repo spans three ecosystems and no existing manifest is naturally shared.

**P3. Mirrors must be equal.** Every release updates these in the same commit:

| File | Field | Role |
|---|---|---|
| `VERSION` | whole file | Canonical |
| `Cargo.toml` | `[workspace.package] version` | Rust mirror; inherited by all 5 crates via `version.workspace = true` |
| `web/package.json` | `version` | Web mirror; package stays `"private": true` |
| `python/pyproject.toml` | `version` | Python mirror; tooling is not published |
| `docs/api/openapi.yaml` | `info.version` | Document revision, set to the product version |

`docs/api/openapi.yaml` also has `openapi: 3.1.0`. That is the **OpenAPI
Specification** version and never the product or API version. The spec itself
draws the distinction: `info.version` is "the version of the OpenAPI document
(which is distinct from the OpenAPI Specification version or the API
implementation version)" [14].

**P4. CI enforces P3.** A `version-check` job compares `VERSION` with the four
mirrors and fails on drift. The check is cheap and prevents the exact failure
mode already present today (`0.1.0` manifests, `v1.0` tag, `info.version:
1.0.0`).

**P5. One version per commit, not per crate.** Do not version `browspriv-engine`
separately from `browspriv-server`. They are internal libraries with no
independent consumers. If a crate is ever published, that is the moment to
introduce independent versioning for it (and to set `publish = false` on the
rest).

**P6. Every user-facing deploy is a tagged release.** Staging may run `main`
between releases for testing; if a staging build is what stakeholders are
evaluating, tag it as a pre-release (`X.Y.Z-rc.N`). If the only change is
documentation or CI, do not deploy and do not bump. If a deploy is needed for
an operational reason and the code is unchanged, redeploy the existing tag and
record the deployment; do not mint a version.

**P7. The first release under this policy is `1.1.0`.** Rationale: the `v1.0`
tag represents a shipped/deployed milestone and 85 commits of features have
landed since. Starting at `1.1.0` preserves the public `v1` line, avoids a
second "1.0" tag, and matches the attempted `v1.1`. Do not renumber later; if
`v1.0` was never shown to anyone, `1.0.0` would also be defensible, but the
choice is made once.

**P8. Bump mechanics.** Preferred: a small `scripts/version.sh set X.Y.Z` that
rewrites `VERSION` and the four mirrors, and `scripts/version.sh check` used by
CI. Until that exists, edit the five files by hand and run `cargo check
--workspace` so `Cargo.lock` picks up the workspace version; stage the lockfile
if it changed. Do not hand-edit `Cargo.lock`.

### 2.3 The HTTP API version and its relation to the product

**A1. The path carries the contract major only:** `/api/v1`. There is no
`/api/v1.2`, no `/api/1.1.0`, and no `?version=`.

**A2. Additive changes stay in `v1`.** New endpoint, new optional query
parameter, new response field, a new enum value clients are expected to
tolerate, relaxed validation. These ship in a MINOR product release.

**A3. Breaking changes get `/api/v2`.** Use the GitHub list as the definition:
remove or rename an operation, parameter, or response field; add a required
parameter; make an optional parameter required; change a type; remove an enum
value; add a validation rule; change authentication or authorization [9].

**A4. Adding `v2` is a MINOR product release, not a MAJOR one, while `v1`
still works.** The product remains backward compatible for existing clients.
Removing `v1` is the MAJOR event.

**A5. Deprecate before removing.** Announce the deprecation in a MINOR release
(the changelog `Deprecated` section), keep the old path working for at least
one full release and 30 days, then remove it in a MAJOR release. SemVer's FAQ
recommends at least one minor release containing the deprecation before removal
[1]. For a solo project, the 30-day floor is a policy choice, not a standard.

**A6. `info.version` mirrors the product version; it is provenance, not a
compatibility promise.** A reader who needs the contract major reads the path.
A reader who needs to know which release documented this spec reads
`info.version`. Do not maintain a second API SemVer.

**A7. The API major does not track the product major.** Product `1.1.0` can
add `/api/v2`; product `2.0.0` can still serve `/api/v2`. The changelog records
both numbers when they move.

**A8. Runtime exposure.** `/api/v1/stats` should gain two additive fields
before this policy is enforced in the deployed environment:

```json
{ "server_version": "1.1.0", "api_version": "v1", "index_version": "v2" }
```

`/healthz` stays a minimal `"ok"` for probes. The startup log line already
reports the index version; add the product version to it. Both changes are
backward compatible and belong to a MINOR release.

### 2.4 Data, index, and rules formats

**D1. Format versions are independent of the product version.** A product
release may ship no format change; a format change may ship in a PATCH or
MINOR release. The changelog states both.

**D2. Each artifact states its own version inside the artifact.** A header or
manifest field is authoritative. Directory names and file names are labels, not
contracts.

| Artifact | Where the version lives | Current | Scheme | Bump when | Reader rule |
|---|---|---|---|---|---|
| Parsed trial record | `SCHEMA_VERSION` plus each store manifest's `schema_version` | `1.0.0` | SemVer | MAJOR: field removed/meaning changed; MINOR: additive optional field; PATCH: docs/validation only | Ignore unknown fields, default missing optional fields, refuse an unknown MAJOR |
| Parsed store generation | `data/parsed/vN` | `v1` | Build label | Every rebuild | Immutable; pointer selects the active one |
| Segment binary | `format version u32` in the `BPVS` header and the index manifest | `3` | Integer | Any byte-layout change | Accept a declared set (currently 2 and 3); refuse 1 and unknown versions with `UnsupportedVersion` |
| Index generation | `data/indexes/vN` plus `index.manifest.txt` | `v2` | Build label | Every build | Immutable; new directory, atomic swap, never overwrite (ADR 015) |
| Rules layout | `format_version` in `data/eligibility/vN/manifest.json` | `1` | Integer | File set or record-field meaning changes | Refuse unknown; parser version recorded beside it |
| Eligibility parser | `PARSER_VERSION` in `python/eligibility_parser/parser.py`, copied into the manifest | `2.1.0` | SemVer (producer) | MAJOR: output meaning incompatible; MINOR: new kinds/slots; PATCH: bug fix | Recorded for attribution; not a file-compatibility contract |

**D3. A directory label is not a format version.** `data/indexes/v2` currently
contains format 3 segments. That is legal under this policy but confusing; do
not infer compatibility from `vN`, and do not rename existing directories.
Every manifest must state `format_version` explicitly.

**D4. Published generations are immutable.** A rebuild creates a new
directory. The pointer file or symlink is the only thing that moves. This is
already ADR 015; versioning must not weaken it.

**D5. Readers refuse, never guess.** Unknown format version, unknown flag bit,
truncated file, bad checksum: hard error. `docs/formats.md` already states this
for segments; apply the same rule to rules and store manifests.

**D6. Additive format changes are preferred.** Add an optional field rather
than changing an existing one; ignore unknown fields; never reuse a removed
field name or number for a different meaning. This is the Avro/Protobuf
convention [5][6] and keeps old artifacts readable.

**D7. A format break is not automatically a product MAJOR.** If the format is
internal and ships atomically with its only reader (the index and the server),
the format integer increments and the product release can be MINOR, provided a
rollback to the previous tag plus previous index still works. If the format is
consumed outside the repo (a third-party reader, a published CLI workflow), a
reader-incompatible change is a product MAJOR. Today the index, store, and
rules formats have no external consumers, so D7's internal branch applies.

**D8. Record the producer.** Every manifest should carry `product_version`,
`format_version`, `producer_version`, `built_at` (UTC, ISO 8601), and the input
hash. The existing manifests already carry most of these; add
`product_version` where missing.

### 2.5 What "public API" means here

SemVer requires a declared public API [1]. For TrialScope it is:

- the HTTP JSON contract under `/api/v1` (paths, parameters, status codes,
  response fields, auth requirements);
- the command-line interface and documented flags of binaries shipped in
  `browspriv-tools` and `browspriv-server`;
- documented file formats that a user is told to produce or consume outside
  the repo (currently none; `docs/formats.md` is implementation documentation);
- environment variables documented in runbooks (`BROWS_PRIV_INDEX_POINTER`,
  `BROWS_PRIV_ADMIN_TOKEN`, and the rest of the documented set).

It is **not**: internal Rust module APIs, private Python functions, the React
component tree, CSS, log message wording, metric names, or the layout of
internal index directories. Those may change in a MINOR or PATCH release.

### 2.6 Where the version appears

The target state is:

| Surface | What appears | Source |
|---|---|---|
| `VERSION` | `1.1.0` | Canonical |
| Git tag | `v1.1.0` | Release commit |
| `CHANGELOG.md` | `## [1.1.0] - 2026-12-11` | Release commit |
| Rust binaries | `1.1.0` (via `CARGO_PKG_VERSION`) | `Cargo.toml` |
| `/api/v1/stats` | `server_version`, `api_version`, `index_version` | Runtime state |
| OpenAPI | `info.version: 1.1.0`, path `/api/v1` | Spec |
| Web UI | `TrialScope 1.1.0` in the footer/stats panel, plus the index version already shown | Build-time constant from `package.json` |
| Startup log | `version=1.1.0 index_version=v2 snapshot=...` | Binary |
| Python manifests | `product_version`, `parser_version` | Build script |

Only the file, tag, changelog, and Rust binary rows exist today. The runtime,
OpenAPI, web, startup-log, and Python-manifest rows are part of the adoption
checklist in Section 3.1.

The UI must not hardcode the version in a component. Inject it at build time
(Vite `define`, for example `__APP_VERSION__` from `web/package.json`) so P3
has one source. The API must not invent a second version string; it reads the
compiled package version.

### 2.7 Pre-releases and build metadata

- Release candidates use SemVer pre-release identifiers: `1.2.0-rc.1`, tag
  `v1.2.0-rc.1`. They sort before `1.2.0` [1].
- Pre-releases are for staging only. Production runs a final `X.Y.Z`.
- Build metadata (`1.1.0+g6122da3`) may be displayed in logs or a debug
  endpoint. It never appears in a git tag, a changelog heading, or
  `VERSION`.
- No `latest` tag, no floating Docker tag for a production deploy: deploy the
  digest built from the tagged commit.

---

## 3. Release workflow

### 3.1 One-time adoption

Do these once, in one or two commits, before the first release under the
policy. Only item 6 touches application code.

1. Add `VERSION` with `1.1.0`.
2. Set `Cargo.toml` workspace version, `web/package.json`, and
   `python/pyproject.toml` to `1.1.0`; run `cargo check --workspace`.
3. Set `docs/api/openapi.yaml` `info.version: 1.1.0` (keep `openapi: 3.1.0`).
4. Add `CHANGELOG.md` with `## [Unreleased]` and a short "pre-policy history"
   note pointing at `git log v1.0..HEAD`. Do not invent entries for work that
   was never recorded.
5. Add `scripts/version.sh` (`set`, `check`) and a `version-check` CI job.
6. Add `server_version` and `api_version` to `/api/v1/stats`, and the product
   version to the startup log and the web footer.
7. Leave the `v1.0` tag exactly where it is.

### 3.2 Normal release, step by step

Run from a clean `main`.

```bash
git switch main
git pull --ff-only
git status --porcelain          # must print nothing

# 1. See what is being released.
git log --oneline "$(git describe --tags --abbrev=0)..HEAD"
# 2. Read CHANGELOG.md's Unreleased section.
# 3. Choose the bump with the tables in Section 4.
# 4. Update VERSION and the four mirrors (or: scripts/version.sh set 1.1.0).
# 5. Move Unreleased entries under a new dated heading and add link refs.
# 6. Run the full local check.
make ci
```

Then:

```bash
git add VERSION Cargo.toml Cargo.lock web/package.json \
        python/pyproject.toml docs/api/openapi.yaml CHANGELOG.md
git commit -m "chore(release): 1.1.0"
git push origin main
```

Wait for CI on **that exact commit**, not on an earlier run:

```bash
COMMIT=$(git rev-parse HEAD)
gh run list --commit "$COMMIT" --json databaseId,status,conclusion
gh run watch <databaseId>
```

Tag only after the run for `$COMMIT` concludes `success`:

```bash
git tag -a v1.1.0 -m "TrialScope 1.1.0"
git push origin v1.1.0
```

`on: push` also runs the workflow for tag pushes, so this starts a second run,
on the tag. Treat that run as confirmation of the tag; the gate is still the
green run on the commit before tagging.

The annotated tag message may repeat the changelog highlights. The tag is the
release; a branch is not. Optionally create a GitHub Release from the tag and
paste the changelog section as its body; the changelog remains the canonical
record.

Deploy the tag, not `main`:

```bash
git fetch --tags
git checkout v1.1.0
# build and deploy exactly this commit per docs/runbooks/deploy.md
curl -fsS "https://<host>/api/v1/stats" | jq '{server_version, api_version, index_version}'
```

If the stats fields do not exist yet, verify what does exist (`index_version`,
`snapshot_date`) and the deployed binary's build commit. Do not report a
release as deployed without reading a response from the deployed instance.

### 3.3 Changelog format

```markdown
# Changelog

All notable changes to TrialScope are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.1.0] - 2026-12-11

### Added
- Eligibility ranker for disease and gene relevance.

### Changed
- **Index format 3.** The block index stores max tf and min doc length;
  readers accept formats 2 and 3 and refuse 1 or unknown versions.

### Fixed
- Nightly job now uses committed fixtures instead of the gitignored data
  directory.

[Unreleased]: https://github.com/NobleChicken97/trialScope/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/NobleChicken97/trialScope/compare/v1.0...v1.1.0
```

Rules for entries:

- One bullet per notable change, written for a user or operator, not a
  restatement of the diff.
- Put breaking changes first in `Changed`, explicitly say what breaks, and
  include the migration step.
- Name data format changes with their number ("rules layout 1", "segment
  format 3"). Do not bury them in a generic "update index" bullet.
- Do not list every dependency bump. List the ones with user-visible effect.
- Empty sections are removed before release.

### 3.4 Hotfix

```bash
git switch -c hotfix/1.1.1 v1.1.0
# fix and test
git add <changed files>
git commit -m "fix: ..."
# bump to 1.1.1 and add the Fixed entry in a separate release commit
git add VERSION Cargo.toml Cargo.lock web/package.json \
        python/pyproject.toml docs/api/openapi.yaml CHANGELOG.md
git commit -m "chore(release): 1.1.1"
git switch main
git merge --no-ff hotfix/1.1.1
make ci
# push main, wait for CI, tag v1.1.1, deploy
```

If `main` has moved far ahead and merging is risky, cherry-pick the fix onto
`main`, verify there, and tag from the verified `main` commit. Never tag the
hotfix branch tip before it has passed CI.

### 3.5 Rollback

- Bad release: redeploy the previous tag. Do not move or delete the bad tag;
  it is history and may be referenced.
- Bad index: repoint `CURRENT` to the previous immutable generation and reload
  (`docs/runbooks/rollback.md`, ADR 015).
- Bad release that cannot be rolled back: ship the next PATCH with the fix.
- If a tag was created on the wrong commit and **not pushed**, delete it
  locally. If it was pushed, leave it and release a new PATCH.

### 3.6 What CI must check

Add these to `.github/workflows/ci.yml` (the existing `ci-status` aggregate
should depend on them):

1. **Version consistency**: `VERSION` equals the Cargo workspace version, the
   web package version, the Python project version, and OpenAPI
   `info.version`.
2. **Changelog consistency**: the top released heading equals `VERSION`, and
   `Unreleased` exists.
3. **Tag consistency** (add this check to the existing workflow): on a tag
   push, `vX.Y.Z` matches `VERSION`, and the tagged commit is an ancestor of
   `main`.
4. **Reader compatibility**: the existing format tests already assert segment
   acceptance/refusal; add equivalent tests for rules and store manifests when
   those readers change.

---

## 4. Decision tables

### 4.1 Change type to version bump

| Change | Product | API path | Data/format | Changelog |
|---|---|---|---|---|
| Remove/rename endpoint, parameter, or response field; change a type; add a required parameter; tighten validation; change auth | **MAJOR** | new `/api/v2` (keep v1) | - | `Removed` / `Changed` (breaking first) |
| Add endpoint, optional parameter, response field, or tolerable enum value | **MINOR** | `/api/v1` | - | `Added` |
| Deprecate an endpoint, field, flag, or format | **MINOR** | `/api/v1` | - | `Deprecated` |
| Remove something previously deprecated | **MAJOR** | `/api/v2` (retire v1 after the window) | - | `Removed` |
| New user-visible feature, same contracts | **MINOR** | `/api/v1` | - | `Added` |
| Bug fix, no contract change | **PATCH** | `/api/v1` | - | `Fixed` |
| Performance, refactor, dependency bump, no behavior change | **PATCH** | `/api/v1` | - | `Changed` (only if notable) |
| Security fix | **PATCH** | `/api/v1` | - | `Security` |
| Segment layout change; readers accept old and new | **MINOR** | `/api/v1` | segment +1 | `Changed` |
| Segment layout change; only the new reader works; rebuild required | **MINOR** (internal, D7) | `/api/v1` | segment +1 | `Changed` + rollback note |
| Rules layout change | **MINOR** or **PATCH** by user effect | `/api/v1` | rules `format_version` +1 | `Changed` |
| Parser adds capability; decisions change | **MINOR** | `/api/v1` | parser MINOR | `Added` / `Changed` |
| Parser bug fix; decisions change | **PATCH** | `/api/v1` | parser PATCH | `Fixed` |
| Trial schema adds an optional field | **MINOR** | `/api/v1` | schema MINOR | `Added` |
| Trial schema changes a field's meaning | **MINOR** (internal, D7) | `/api/v1` | schema MAJOR | `Changed` |
| External data-format contract breaks | **MAJOR** | `/api/v1` (unchanged) | format +1 | `Changed` (migration first) |
| Docs, CI, tests only; no deploy | none | - | - | none |
| Release candidate | `X.Y.Z-rc.N` | `/api/v1` | as target | pre-release note |

The product bump and the API/format bumps are decided independently. A MINOR
product release may contain a format MAJOR; a MAJOR product release may contain
no format change at all.

### 4.2 Commit type to bump

| Commit | Effect on the next release |
|---|---|
| `feat:` | MINOR |
| `fix:` | PATCH |
| `perf:` | PATCH |
| `refactor:` | none by itself; PATCH if behavior changes |
| `docs:`, `test:`, `ci:`, `build:`, `chore:` | none by itself |
| `data:`, `index:`, `rules:` (project types) | depends on user effect; must name the format version in the body |
| `revert:` | depends on what is reverted |
| any type with `!` or a `BREAKING CHANGE:` footer | MAJOR |

`none` means "no release on its own"; the commit rides the next release. The
changelog is still curated at release time, because a commit log is not a
changelog [2].

---

## 5. What not to do

1. **Do not tag `v1.1`, `v1`, or `1.1`.** Tags are `vX.Y.Z`, and the version
   inside is `X.Y.Z` [1]. `v1.1` is ambiguous with the product line and sorts
   wrongly against `v1.10.0`.
2. **Do not bump a version with no changelog entry.** The changelog is part of
   the release commit, not a follow-up.
3. **Do not bump `/api/v1` for an internal refactor, performance work, or a bug
   fix.** The path changes only when a client's code must change [9].
4. **Do not put the product version in the API path.** `/api/1.1.0/search`
   makes every patch a new API.
5. **Do not expose minor/patch API versions in the path.** Google's rule is the
   right one: `v1`, not `v1.4.2` [7].
6. **Do not change an index or rules layout without incrementing its format
   version and updating the reader's accept/refuse test.** Silent format drift
   defeats the manifest and the rollback path.
7. **Do not overwrite or reuse a published index/eligibility generation.** ADR
   015 requires a new immutable directory and an atomic pointer flip.
8. **Do not infer the format from `data/indexes/vN`.** Read the manifest or
   header. `v2` currently holds format 3.
9. **Do not tag a commit whose CI is red, still running, or unknown.** "Queued"
   and "in progress" are not results. Check the run for the exact commit.
10. **Do not move or delete a pushed tag.** Release a new PATCH; the bad tag is
    part of the record.
11. **Do not tag from a dirty tree or from an unmerged branch tip.** The tag
    must point at a commit that is on `main` and has passed CI.
12. **Do not dump `git log` into the changelog.** Curate; group; write for
    humans [2].
13. **Do not put `+build` metadata in a tag or changelog heading.** It does not
    participate in precedence [1] and confuses sorting.
14. **Do not stay on `0.y.z` once outside users exist.** A deployed product
    with a public `/api/v1` is 1.x; `0.y.z` tells users nothing is stable [1].
15. **Do not version each crate independently.** Five drifting versions for
    one deployable product is noise. One product version; separate versions
    only for contracts.
16. **Do not confuse `openapi: 3.1.0` with the product or API version.** It is
    the specification version; `info.version` is the document revision [14].
17. **Do not use `v1.1` as a branch name.** Use `release/1.1` or
    `hotfix/1.1.1` if a branch is needed; the `v` form is reserved for tags.
    Do not keep long-lived version branches; tag from `main`.
18. **Do not deploy a commit different from the tag.** "It was basically the
    same" is how an unreproducible production state happens.
19. **Do not claim a format is compatible because the happy-path test passed.**
    Compatibility means the old reader rejects or accepts by an explicit rule,
    and the new reader has a test for the old artifact.
20. **Do not maintain a second, independently bumped API version string.**
    One path major, one `info.version` mirror, one product version. A
    read-only `api_version` field in stats is a copy, not a new version line.

---

## 6. References

1. Semantic Versioning 2.0.0. https://semver.org/
2. Keep a Changelog 1.1.0. https://keepachangelog.com/en/1.1.0/
3. Conventional Commits 1.0.0. https://www.conventionalcommits.org/en/v1.0.0/
4. SQLite Database File Format, section 1.3.3 and 1.3.16.
   https://www.sqlite.org/fileformat2.html
5. Apache Avro Specification 1.12.0, Schema Resolution and Aliases.
   https://avro.apache.org/docs/1.12.0/specification/
6. Protocol Buffers Language Guide (proto3), Updating A Message Type.
   https://protobuf.dev/programming-guides/proto3/
7. Google API Improvement Proposal AIP-185: API Versioning.
   https://google.aip.dev/185
8. Stripe API versioning. https://docs.stripe.com/api/versioning
9. GitHub REST API versions.
   https://docs.github.com/en/rest/about-the-rest-api/api-versions
10. Microsoft Azure Architecture Center, API design best practices:
    versioning a RESTful web API.
    https://learn.microsoft.com/en-us/azure/architecture/best-practices/api-design
11. The Cargo Book, Workspaces: the `workspace.package` table.
    https://doc.rust-lang.org/cargo/reference/workspaces.html
12. Nx Release, Release Projects Independently.
    https://nx.dev/docs/guides/nx-release/release-projects-independently
13. Nx Release overview (versioning, changelog, publishing).
    https://nx.dev/docs/features/manage-releases
14. OpenAPI Specification 3.1.0, Info Object and OpenAPI Object.
    https://spec.openapis.org/oas/v3.1.0.html

Internal references (not external standards):

- `docs/formats.md` - current segment, store, and rules layouts; the
  accept/refuse rule for segment versions.
- `docs/adr/015-immutable-versions-and-atomic-swap.md` - immutable index
  generations, pointer swap, rollback.
- `docs/api/openapi.yaml` - the hand-maintained HTTP contract.
- `docs/runbooks/deploy.md`, `docs/runbooks/rollback.md` - deployment and
  rollback commands.
- `docs/CI.md`, `.github/workflows/ci.yml` - the aggregate `ci-status` job.
