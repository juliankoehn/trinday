# Running a Trinday server

The server is one image, built here with [LinuxKit](https://github.com/linuxkit/linuxkit): a kernel, PostgreSQL, Caddy and Trinday, each in a read-only container without privileges it does not need. There is no package manager, no shell to log in to, and nothing changes while it runs. A new version, also of the kernel, is a new image. The data lives on a volume of its own.

Over SSH the server knows eight commands (`deploy/image/ops/command`) and nothing else.

## What you need

- A project at [Hetzner Cloud](https://console.hetzner.cloud) that holds the DNS zone of your domain, and an API token with read and write access
- An OpenID Connect provider with two applications, both without a secret: a native one for the desktop app, and one for browsers with `https://<TRINDAY_APP>/auth/callback` as its only callback
- Rust, Docker, `age`, `jq` and `zstd`, and in `.tools/bin`: `linuxkit` 1.8.2, `hcloud` and `hcloud-upload-image`

## Once

1. Store the token. The program asks for it.
   ```bash
   .tools/bin/hcloud context create trinday
   ```
2. Copy `deploy/production.example` to `deploy/production.local` and fill it in. Nothing in it is secret.
3. Create the key that opens the backups. Keep a second copy of it outside this computer.
   ```bash
   scripts/deploy key
   ```
4. Rent the server and its volume, and point both domains to it. This costs money every month.
   ```bash
   scripts/deploy create
   ```
   Without a token it also works by hand in the console: create the server, volume, firewall (`deploy/firewall.json`) and DNS records, start the rescue system, write the image from `deploy/image/build` to the system disk, clear the volume with `wipefs -a` and restart. The names `sda` and `sdb` change between starts, so tell the two apart by their size. The first server was made this way; `create` and `release` have not run against Hetzner yet.
5. With Auth0: enter the secret of the access that deletes sign-ins.
   ```bash
   scripts/deploy secret
   ```

## New versions

```bash
scripts/deploy release
```

Builds an image, makes and fetches a backup, and swaps the image. The server is away for about a minute. If the new version does not answer, the previous image comes back. Migrations may only add things, because the previous version has to work with the newer database.

Security updates arrive the same way and never by themselves: raise the tags in `deploy/image/trinday.yml`, then release. Do this at least once a month.

## Backups

The server writes an encrypted copy every night and keeps it for 28 days. The key never reaches the server. Fetch copies regularly, because those on the server are lost together with it:

```bash
scripts/deploy fetch
```

This also fetches the master key, encrypted. Without it the credentials of connected calendars cannot be read after moving to another server.

`scripts/deploy restore <file>` replaces the data on the server and keeps the replaced database beside it. Accounts that were deleted after the backup stay deleted, as long as the replaced database is still there.

After losing the volume: `create` a new server, send it the old master key with `age -d -i ~/.config/trinday/backup.key master-key-….age | ssh root@… secret`, then `restore`.

## Desktop app

`scripts/package` builds a `.deb` for the server in `deploy/production.local`. Packages built this way do not update themselves, because the published ones are made for another server.

## Trying it out

`scripts/rehearse` starts the image in a virtual machine and plays through all of this except Hetzner.
