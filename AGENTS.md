# AGENTS.md

Guidance for coding agents (and humans) changing this repository.

## What this is

A read-only web file browser. A Rust server (axum + tower-http) scans one
folder and serves it; a dependency-free HTML/CSS/JS frontend renders it. It is
a rewrite of the PHP/jQuery "Cute File Browser" and keeps its URLs, JSON shape
and look.

## Layout

| Path | Contents |
| --- | --- |
| `src/lib.rs` | Router, `/api/tree` scan (`scan_tree`), hidden-path middleware, security headers (CSP etc.) |
| `src/main.rs` | Env config, share-mount wait, graceful shutdown, `healthcheck` subcommand |
| `tests/http.rs` | Route tests against a temporary share (via `tower::ServiceExt::oneshot`) |
| `static/index.html` | Page shell |
| `static/assets/app.js` | All UI logic: hash routing, rendering, search, preview dialog |
| `static/assets/styles.css` | All styles, including the pure-CSS folder/file icons |
| `images/` | `background.jpg`, `logos/Home/<folder path>.png` |
| `sample-files/` | Default share for local runs and CI |
| `Dockerfile` | Multi-stage: `rust:*-alpine` build + tests → `scratch` runtime |
| `compose.yaml`, `.env.example` | Deployment; users edit `.env` only |
| `.github/workflows/ci.yml` | fmt, clippy, tests, image build, smoke test |

## Commands

Run before every commit; CI runs the same checks:

```bash
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
docker build -t file-host:dev .        # also runs the tests
docker compose config --quiet
```

No local Rust toolchain? Run the cargo commands in the build image:

```bash
docker run --rm -v "$PWD:/src" -w /src rust:1.100.1-alpine3.25 \
  sh -c 'rustup component add rustfmt clippy && cargo test --locked'
```

Manual check: `cp .env.example .env && docker compose up -d --build`, open
<http://localhost:8080>, and exercise the part you changed. For UI changes,
check the browser console for errors and CSP violations.

## Rules that must hold

These are product guarantees. Do not break them without the owner's approval.

1. **Read-only.** No uploads, deletes, renames or writes of any kind. The
   share is mounted `:ro` and the container root is read-only.
2. **Hidden paths stay hidden.** Any URL path segment starting with `.` (raw
   or `%2e`-encoded) returns 404 before any handler runs, and `scan_tree`
   skips dot entries. This also blocks `..` traversal. Keep the tests in
   `blocks_hidden_files_and_traversal` passing; add a case for any new route.
3. **No directory listings** from the file service (`/Home/<folder>/` is 404).
   Listing happens only through `/api/tree`.
4. **`/api/tree` JSON shape is fixed:** folders are
   `{"type":"folder","name","path","items":[...]}`, files are
   `{"type":"file","name","path","size"}`, root is named and pathed `Home`,
   children are sorted case-insensitively. `tree_matches_old_scan_php_shape`
   locks this down.
5. **Frontend has no third-party code and makes no external requests.** No
   CDNs, frameworks, web fonts or build step. It must work under the CSP in
   `src/lib.rs` (`script-src 'self'; style-src 'self'`): no inline `<script>`,
   no `style=""` attributes, no `on*=` handlers.
6. **Build the DOM with `createElement` / `textContent`.** Never put file
   names into `innerHTML`; names can contain any character.
7. **Encode each path segment** with `encodeURIComponent` when building file
   URLs (`fileUrl()` in `app.js`). Names may contain spaces, `#`, `?`, `%`.
8. **The runtime image is `scratch`.** There is no shell or curl inside it.
   Health checks go through `/file-host healthcheck`. Keep the binary static
   (musl) and avoid dependencies that need system libraries or OpenSSL.
9. **Startup waits for the share.** If the share is missing or empty,
   `main.rs` sleeps `FILE_HOST_SHARE_WAIT_SECS` and exits non-zero so the
   restart policy retries. Do not replace this with an in-process loop:
   Docker must re-create the bind mount on each start, or the container never
   sees a share that mounts later.

## Conventions

- Rust 2024 edition, default rustfmt, clippy clean with `-D warnings`.
- Keep dependencies minimal and features trimmed (see `Cargo.toml`). Commit
  `Cargo.lock`; builds use `--locked`. Check new crates with `cargo audit`.
- Plain, commented code. The owner reads Python and Rust comfortably; keep
  `app.js` in a single file and avoid clever abstractions.
- New server behaviour needs a test in `tests/http.rs`.
- When bumping the Rust image tag, change it in `Dockerfile` and the
  no-toolchain command above.
- Conventional commit messages (`feat:`, `fix:`, `docs:`, `chore:`).
- Update `README.md` when user-facing behaviour, configuration or routes change.
