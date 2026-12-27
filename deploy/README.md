# Running a Trinday server

The server is one image, built here with [LinuxKit](https://github.com/linuxkit/linuxkit): a kernel, PostgreSQL, Caddy, Trinday and [FerrisKey](https://github.com/ferriskey/ferriskey) for signing in, each in a read-only container without privileges it does not need. There is no package manager, no shell to log in to, and nothing changes while it runs. A new version, also of the kernel, is a new image. The data lives on a volume of its own.

Over SSH the server knows eleven commands (`deploy/image/ops/command`) and nothing else.

## What you need

- A project at [Hetzner Cloud](https://console.hetzner.cloud) that holds the DNS zone of your domain, and an API token with read and write access
- A [web client at Google](https://console.cloud.google.com/auth/clients) with `https://<TRINDAY_SIGNIN>/realms/trinday/broker/google/endpoint` as its only redirect. It asks for name and address only.
- Rust, Docker, `jq` and `zstd`, and in `.tools/bin`: `linuxkit` 1.8.2, `hcloud` and `hcloud-upload-image`
- `age` 1.3 or newer. Those of Ubuntu 24.04 and 26.04 are older. `age --version` tells; if needed, put a newer one into `.tools/bin`, where the scripts look first:
  ```bash
  (cd .tools/bin && curl -fsSLO https://github.com/FiloSottile/age/releases/download/v1.4.0/age-v1.4.0-linux-amd64.tar.gz && echo "63d2f666efd5456eff86c956449ecb322f2b6eb6c5a5af4714ebb318650867cd  age-v1.4.0-linux-amd64.tar.gz" | sha256sum -c && tar -xzf age-v1.4.0-linux-amd64.tar.gz --strip-components 1 age/age age/age-keygen && rm age-v1.4.0-linux-amd64.tar.gz)
  ```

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
4. Rent the server and its volume, and point its domains to it. This costs money every month.
   ```bash
   scripts/deploy create
   ```
   Without a token it also works by hand in the console: create the server, volume, firewall (`deploy/firewall.json`) and DNS records, start the rescue system, write the image from `deploy/image/build` to the system disk, clear the volume with `wipefs -a` and restart. The names `sda` and `sdb` change between starts, so tell the two apart by their size. The first server was made this way; `create` and `release` have not run against Hetzner yet.
5. Enter the secret of the Google client.
   ```bash
   scripts/deploy secret
   ```
6. For mail about bookings, fill in the `TRINDAY_MAIL_` settings with a mailbox of its own before the image is built, and enter its password.
   ```bash
   scripts/deploy secret mail
   ```
7. For Google calendars, fill in `TRINDAY_CALENDAR_CLIENT_ID` before the image is built, and enter the secret that belongs to it.
   ```bash
   scripts/deploy secret calendar
   ```
8. For Microsoft 365, fill in `TRINDAY_MICROSOFT_CLIENT_ID` and `TRINDAY_MICROSOFT_TENANT` before the image is built, and enter the secret that belongs to them. Microsoft lets it end after two years at most. The tenant is the directory whose accounts may connect. With `common` everyone may; then allow accounts of all organisations and private ones at Microsoft first, and add `https://<app>/auth/calendar/microsoft/approved` as a second redirect address, where administrators come back to after approving. Servers from before 0.1.25 with `common` need that second address too.
   ```bash
   scripts/deploy secret microsoft
   ```
9. To sell plans, fill in `TRINDAY_PLANS=on` before the image is built. Try it with a sandbox of Stripe first: a live key is refused until `TRINDAY_STRIPE_LIVE=on`. `TRINDAY_TERMS_URL` leads to the terms that people agree to when they buy.
   1. Create a restricted key at Stripe that may write customers, products, prices, tax rates, checkout sessions, subscriptions, and the customer portal (sessions and configurations), and nothing else.
      ```bash
      scripts/deploy secret stripe
      ```
   2. Create a webhook for `https://<TRINDAY_APP>/api/stripe` with the events `checkout.session.completed`, `customer.subscription.created`, `customer.subscription.updated`, `customer.subscription.deleted`, `invoice.paid` and `invoice.payment_failed`, and enter its signing secret.
      ```bash
      scripts/deploy secret stripe-webhook
      ```

   3. In the billing settings of Stripe, have subscriptions cancelled once all attempts to collect a payment have failed, and have Stripe send its mails about failed payments.

   The first start with plans gives everyone who has an account already the usual 14 days to try them. When a trial or a plan ends, what needs it pauses: nothing is deleted, and appointments that were booked stay. To give an account a plan for good, also for the teams it leads, use `scripts/deploy give`. `scripts/deploy give off` takes it back.

   Prices, VAT and the customer portal are set up by the server with the first purchase.

## New versions

Every release on GitHub carries a server image, built and rehearsed by `.github/workflows/image.yml` and signed with the same key as the desktop app. The server looks for a newer release at night, between one and three UTC, and installs it (`deploy/image/ops/update`):

1. It takes an image only if the signature, name and version are right, and never an older one.
2. It makes a backup, keeps the running system on the volume, writes the new one to its disk and restarts. The server is away for about a minute. Whoever opens the app in a browser meanwhile, and has used it there before, sees a page that says so and reloads by itself (`apps/ui/src/away.ts`).
3. If the API, the app and the sign-in service do not answer within five minutes, the version before comes back, and the broken one is skipped. `scripts/deploy status` says so.

So it takes a merged release pull request, and an approval for the environment `release` once image and package are built. GitHub cannot reach the server, it only offers the image. Two cases need an image written in the rescue system, as for the first start: the power fails in the seconds while the disk is written, or the new system does not even get as far as its services. The second is why the same build starts in a virtual machine before anything is published. After a failure of any other kind the server tries again six hours later.

Two things to keep: migrations only add things, also those of FerrisKey, or the version before cannot run on the data. It cannot read new values in old fields either: before going back by hand to a version without calls (0.1.6 or older), take Google Meet and Microsoft Teams out of the booking types. And whoever can publish a release can change the server, so the GitHub account needs two factors and `main` and the `release` environment their protection.

`scripts/deploy update` has the server look right away, for example for a security update. The desktop app offers a version only after the night that follows its release, so that it does not meet an older server. This only works for the address in `deploy/official.env`. For a server of your own leave `TRINDAY_UPDATES` empty, or publish images of your own.

By hand, from this computer:

```bash
scripts/deploy release
```

Builds an image, makes and fetches a backup, and swaps the image. The server is away for about a minute. If the new version does not answer, the previous image comes back. Migrations may only add things, because the previous version has to work with the newer database.

Security updates of the system arrive the same way: raise the tags in `deploy/image/trinday.yml`, then release. Do this at least once a month. Dependabot proposes newer images for `deploy/image/Dockerfile`; the tags of LinuxKit in `trinday.yml` are raised by hand.

## Signing in

FerrisKey sets itself up at the first start (`deploy/image/ops/signin`). People see only our page on `TRINDAY_SIGNIN`; Caddy passes on what signing in needs and nothing that manages FerrisKey. There are no passwords. People come in with Google or with a link by mail, which works for ten minutes, once, and only in the browser that asked for it.

The link needs the mailbox of step 6. FerrisKey makes and checks it, but hands its mail to our server on the same computer (port 4881), which writes its own mail in the language of the person and sends it. FerrisKey never gets the password of the mailbox. Without a mailbox the page offers only Google.

Signing up is signing in for the first time, on the same page with other words. `https://<TRINDAY_APP>/?new` opens it. Without `TRINDAY_SIGNUP=open` it offers new people only Google.

People without an account get a link only with `TRINDAY_SIGNUP=open`. It is off unless you set it. Signing in with Google makes an account for anyone either way. Accounts that nobody ever used are removed after two days.

FerrisKey keeps the IP address of each sign-in. It refuses a second Google account with the same mail address.

Follow its [security advisories](https://github.com/ferriskey/ferriskey/security/advisories). For a new version raise the tag and digest in `deploy/image/Dockerfile`, then run `scripts/test-signin`, which plays signing in with a stand-in for Google.

## Backups

The server writes two encrypted copies every night, the calendars and the sign-ins (`signin-…`), and keeps them for 28 days. The key never reaches the server. Fetch copies regularly, because those on the server are lost together with it:

```bash
scripts/deploy fetch
```

This also fetches the master key, encrypted. Without it the credentials of connected calendars cannot be read after moving to another server, and nobody could sign in with the old accounts.

`scripts/deploy restore <file>` replaces the data on the server and keeps the replaced database beside it. Accounts that were deleted after the backup stay deleted, as long as the replaced database is still there. Restore both copies of one night, first the calendars and then the sign-ins. Everyone has to sign in again after that.

After losing the volume: `create` a new server, send it the old master key with `.tools/bin/age -d -i ~/.config/trinday/backup.key master-key-….age | ssh root@… secret`, then `restore`.

### Changing the key

The key is a hybrid of ML-KEM-768 and X25519 (its public half starts with `age1pq1`), so that a copy someone keeps today cannot be opened by a quantum computer later. Keys made before the end of 2026 start with `age1` alone and lack that. To change one:

1. Fetch what is there, then create the new key. The one before becomes `backup.key.old` and still opens the older copies; `fetch` and `restore` use both.
   ```bash
   scripts/deploy fetch
   ```
   ```bash
   scripts/deploy key new
   ```
   Put a second copy of the new `~/.config/trinday/backup.key` where the one before is kept, and keep both.
2. The public key it prints goes into the image: into `TRINDAY_BACKUP_PUB` in `deploy/official.env` for the server that updates itself, which then changes with the next release. `scripts/deploy release` takes it from the key by itself. Until the new image runs, the server seals for the key before.
3. When the new version runs, wait for its first nightly backup and fetch it. `fetch` also saves the master key again, for the new key, and lists what only the key before opens. The new backup must not be in that list.
   ```bash
   scripts/deploy fetch
   ```
4. The older backups disappear after 28 days, here with the next `fetch`. The older copy of the master key stays until you delete it, and so do copies you made elsewhere. Delete them once the new ones open: whoever has one can keep trying. When `fetch` says that nothing needs `backup.key.old`, delete that too. Going back to an image from before the change brings the old key back, so check the list again after that.

The new key protects only what is sealed with it. If someone may have a copy sealed with the old one, the master key inside stays exposed.

## Desktop app

`scripts/package` builds a `.deb` for the server in `deploy/production.local`. Packages built this way do not update themselves, because the published ones are made for another server.

## Trying it out

`scripts/rehearse` starts the image in a virtual machine and plays through all of this except Hetzner, including an update that works and one that does not.
