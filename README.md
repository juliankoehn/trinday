# Trinday

A calendar for Linux that connects iCloud, Nextcloud and other CalDAV servers, works offline and keeps your data on a server you choose. In early development.

- `apps/ui`: the interface (React)
- `apps/desktop`: the desktop app (Tauri)
- `crates/domain`: events, recurrence and time zones, shared by server and interface
- `crates/server`: the API and the sync with calendar providers

## Development

Needs Rust, pnpm, wasm-bindgen, Docker and the [Tauri packages for Linux](https://tauri.app/start/prerequisites/).

```bash
pnpm install
scripts/dev
```

`scripts/test-server` runs the server tests, `pnpm exec vitest run --config apps/ui/vite.config.ts` those of the interface.

## Your own server

See [deploy/README.md](deploy/README.md).

## License

[AGPL-3.0](LICENSE). If you offer a changed version as a service, you have to publish your changes. Holiday data comes from [Vacanza Holidays](https://github.com/vacanza/holidays) under the MIT license.
