# Trinday

A calendar for macOS, Linux and the browser that connects iCloud, Google Calendar, Microsoft 365, Nextcloud and other CalDAV servers, works offline and keeps your data on a server you choose. In early development.

- `apps/ui`: the interface (React)
- `apps/desktop`: the desktop app (Tauri)
- `crates/domain`: events, recurrence and time zones, shared by server and interface
- `crates/server`: the API and the sync with calendar providers

## Install

On macOS 15, or on Ubuntu 24.04 or Debian 13 on a 64-bit PC, or newer:

```bash
curl -fsSL https://trinday.com/install.sh | sh
```

[The script](site/src/assets/install.sh) checks the signature of the package before it installs it. For Linux you can also download the `.deb` from the [latest release](https://github.com/juliankoehn/trinday/releases/latest) and open it. The app tells you when there is a new version and installs it once you agree. In a browser it runs at [app.trinday.com](https://app.trinday.com).

## Development

Needs Rust, pnpm, wasm-bindgen, Docker and the [Tauri packages for Linux](https://tauri.app/start/prerequisites/).

```bash
pnpm install
scripts/dev
```

`scripts/test-server` runs the server tests, `pnpm exec vitest run --config apps/ui/vite.config.ts` those of the interface.

## Releases

[Release Please](https://github.com/googleapis/release-please) collects the changes on `main` in a pull request. Merging it tags the version, and `.github/workflows/main.yml` builds, signs and publishes the packages for Linux and macOS and the image of the server, which installs it by itself. Commits therefore follow [Conventional Commits](https://www.conventionalcommits.org): `feat:` and `fix:` show up in the changelog. If a release stays a draft, start the workflow by hand with its tag. The Mac app is not signed with a certificate from Apple yet; `scripts/sign-mac` lists the secrets that the environment `apple` needs for that.

The last step waits until someone approves it on the page of the workflow run. The server installs nothing before that.

## Your own server

See [deploy/README.md](deploy/README.md).

## Security

Please report vulnerabilities [privately](SECURITY.md). [docs/controls.md](docs/controls.md) says what we do to protect data and where to check it.

## License

[AGPL-3.0](LICENSE). If you offer a changed version as a service, you have to publish your changes. Holiday data comes from [Vacanza Holidays](https://github.com/vacanza/holidays) under the MIT license.

Travel times use postal codes by [GeoNames](https://www.geonames.org), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
