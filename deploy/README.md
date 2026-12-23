# Running a Trinday server

You need a server with Ubuntu 26.04, a domain, and an OpenID Connect provider. On your own computer you need this repository, SSH access to the server as root, and `age` (`sudo apt install age`).

## Once

1. Point the domain, for example `api.example.com`, to the server.
2. Copy `deploy/production.example` to `deploy/production.local` and fill it in. Nothing in it is secret.
3. Create the key that opens the backups. Keep a second copy of it outside this computer.
   ```bash
   scripts/deploy key
   ```
4. Prepare the server. This installs PostgreSQL and Caddy, opens only SSH and the web ports, and plans the nightly backup.
   ```bash
   scripts/deploy setup
   ```
5. With Auth0: enter the secret of the access that deletes sign-ins.
   ```bash
   scripts/deploy secret
   ```

## New versions

Builds the server here and starts it there. A backup is made first. If the new version does not answer, the previous one comes back.

```bash
scripts/deploy release
```

Migrations may only add things, because the previous version has to work with the newer database.

## Backups

The server writes an encrypted copy every night and keeps it for 30 days. The key never reaches the server. Fetch copies regularly, because those on the server are lost together with it:

```bash
scripts/deploy fetch
```

This also fetches the master key, encrypted. Without it the credentials of connected calendars cannot be read after moving to another server.

`scripts/deploy restore <file>` replaces the data on the server and keeps the replaced database beside it. Accounts that were deleted after the backup stay deleted, as long as the replaced database is still there.

After losing the server: run `setup` on a new one, put the line from the `master-key-….age` of the lost one into `/etc/trinday/server.env` in place of the new one, then run `release` and `restore`.

## Desktop app

`scripts/package` builds a `.deb` for the server in `deploy/production.local`.

## Trying it out

`scripts/rehearse` plays all of this through in a throwaway container.
