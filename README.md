# file-host

A read-only web file browser. Point it at a folder and it serves a browsable,
searchable view of everything inside, with previews for images, PDFs and video.

It is a Rust rewrite of [Cute File Browser](https://github.com/Jhamende/Cute-File-Browser),
which is based on the Tutorialzine tutorial
[Cute File Browser with jQuery and PHP](https://tutorialzine.com/2014/09/cute-file-browser-jquery-ajax-php).
It looks and behaves the same, without PHP, jQuery or any other third-party
frontend code.

![file-host showing the sample folder](docs/screenshot.png)

## Features

- Folder grid with breadcrumbs, back/home buttons and browser history support
- Instant search across the whole share
- Image gallery (arrow keys, Esc), PDF and video previews in a lightbox
- Custom folder icons
- Single static binary in a 6 MB `scratch` image, running as `nobody` on a
  read-only filesystem
- No external requests: the page loads only its own script, stylesheet and images
- Waits for late-mounting network shares instead of failing at boot

## Quick start

Requires Docker with Compose v2.

```bash
git clone https://github.com/eddiepykosh/file-host.git
cd file-host
cp .env.example .env
docker compose up -d --build
```

Open <http://localhost:8080>. You should see the bundled `sample-files/` folder.
The first build compiles the Rust code inside Docker and takes a few minutes.
Later builds reuse the cached dependency layer.

## Publishing your own files

Edit `.env`:

```bash
SHARE_DIR=/path/to/your/files   # folder to publish (mounted read-only)
PORT=8080                       # host port
```

Then apply it:

```bash
docker compose up -d
```

New and changed files show up on the next page load; no restart needed.

**Permissions:** the container runs as UID 65534 (`nobody`), so files must be
world-readable (for example `644` files and `755` folders). Unreadable files
are left out of the listing.

**SELinux hosts (Fedora, RHEL, Rocky):** if the listing is empty and the logs
show permission errors, the share may need an SELinux label that containers can
read. For a local folder, add `:z` to the mount in `compose.yaml`
(`${SHARE_DIR}:/srv/files:ro,z`). Do not relabel system folders or network
mounts this way; check your platform's documentation for those.

### Network shares and reboots

If `SHARE_DIR` lives on an NFS/SMB/sshfs mount that comes up after Docker, the
app sees an empty or missing folder at boot. Instead of serving an empty page
it logs `... share not mounted yet; retrying in 30s`, exits, and
`restart: unless-stopped` starts it again. The first start after the mount
appears serves your files. Change the delay with `FILE_HOST_SHARE_WAIT_SECS`.

An empty `SHARE_DIR` is treated as not mounted, so the share needs at least
one file or folder.

## Customizing

| What | How |
| --- | --- |
| Folder icon | Put a PNG at `images/logos/Home/<folder path>.png`. Example: folder `Photos/` → `images/logos/Home/Photos.png`. Nested: `Trips/2024/` → `images/logos/Home/Trips/2024.png` |
| Background | Replace `images/background.jpg` (keep the name) |
| Page title, layout, styles | `static/index.html`, `static/assets/styles.css`, then `docker compose up -d --build` |

`images/` is mounted into the container, so icon and background changes apply
on the next page load.

## HTTPS and public access

The container serves plain HTTP on port 8080. To expose it on the internet,
put it behind a reverse proxy that terminates TLS (Caddy, nginx, Traefik,
Apache). Everything in `SHARE_DIR` is public to anyone who can reach the site.
There is no login.

## Configuration reference

Environment variables read by the binary. Compose sets the first one for you.

| Variable | Default | Purpose |
| --- | --- | --- |
| `FILE_HOST_SHARE` | `/srv/files` | Folder to publish (path inside the container) |
| `FILE_HOST_STATIC` | `/app/static` | UI files |
| `FILE_HOST_IMAGES` | `/app/images` | Background and folder icons |
| `FILE_HOST_PORT` | `8080` | Listen port inside the container |
| `FILE_HOST_SHARE_WAIT_SECS` | `30` | Wait before exiting when the share is missing or empty |

## HTTP routes

| Route | Serves |
| --- | --- |
| `/` | The UI |
| `/api/tree` | The whole share as JSON, same shape as the original `scan.php` |
| `/Home/<path>` | Shared files, with Range support for video seeking |
| `/images/...` | Background and folder icons |
| `/healthz` | `ok` (used by the Docker health check) |

Paths with a segment starting with `.` return 404, so hidden files are never
listed or served and `..` cannot escape the share. Folder URLs do not produce
directory listings.

## Development

With a Rust toolchain:

```bash
cargo test
FILE_HOST_SHARE=sample-files FILE_HOST_STATIC=static FILE_HOST_IMAGES=images cargo run
```

Then open <http://localhost:8080>. `docker build .` also runs the test suite;
a failing test fails the build. See [AGENTS.md](AGENTS.md) for the code layout
and project rules.

## Credits

- Original design and concept: [Cute File Browser with jQuery and PHP](https://tutorialzine.com/2014/09/cute-file-browser-jquery-ajax-php)
  by Tutorialzine, and the [Cute File Browser](https://github.com/Jhamende/Cute-File-Browser)
  fork by Jhamende. The server and script are new code; the stylesheet adapts
  the original design.
- Background image, sample files and sample folder icon were generated for this
  repository and are covered by its license.

## How this was built

This rewrite was written by an AI coding agent, with direction and review by
the repository owner, and is deployed in his homelab.

| | Version |
| --- | --- |
| Model | Claude Opus 5.5 (`claude-opus-5-5`, 1M context) by Anthropic |
| Agent | [Hermes Agent](https://github.com/NousResearch/hermes-agent) v1.0.6 (2026.9.24) by Nous Research |

## License

[MIT](LICENSE)
