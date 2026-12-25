# trinday.com

The public pages of Trinday: plain HTML, one style sheet, one script, no cookies and nothing loaded from others.

```bash
node site/build.mjs
```

writes everything to `site/dist`. `src/pages.mjs` has the structure of the pages, `src/parts.mjs` what they share and the prices, `src/assets` looks and motion. The pages use absolute addresses, so look at them through a web server that serves `site/dist`.

## Previews

What people see when they share a page is drawn from the page itself:

```bash
node site/previews.mjs
```

needs Chrome and writes a picture for each page and language to `src/assets/previews`, and the icons. Run it after changing a headline, the looks or a language, and commit the pictures. The build stops when a picture is missing or shows an old headline. `node site/previews.mjs home` draws only the pictures with that name.

## Pictures of the app

The start page shows the app itself:

```bash
node site/shots.mjs
```

needs Chrome and the network. It opens the released app from app.trinday.com with made-up events, whose titles are in the texts under `shots`, and writes the pictures for each language to `src/assets/app`. No account is involved. Run it when the app looks different, and commit the pictures. `node site/shots.mjs phone` takes only the pictures with that name.

## Languages

Every text is in `src/texts/<language>.json`. To add a language, copy `en.json`, translate it and give the pages their own addresses, such as `/fr/`. Menus, links between the languages and the sitemap follow by themselves. The build stops and names the place when a text is missing or empty. The font in `src/assets` covers Western European languages; others need a further subset of Hanken Grotesk.

Titles and descriptions for search engines are `meta` and `description` of each page. They follow what people search for in that language, not a literal translation.

## Keep it true

- Prices are net, and paid plans are only for businesses.
- Everything on the security page has to match the server. Change `processors` together with `docs/subprocessors.md`.
- `security.txt` in `build.mjs` expires on 2027-12-01 and has to be renewed before.
- The page about Calendly states prices and features as of 2026-12-24. Check them once in a while.
- The structured data in `build.mjs` offers only the free plan, because nobody can buy the others yet. Add them once people can.
- The build reads the word `busy` from `crates/app/locales` and stops without it, so a new language needs it in the app first.
- `imprint` and `privacy` are `unlisted` in `src/pages.mjs`: search engines leave them out.

## install.sh

`src/assets/install.sh` installs the desktop app. It holds the public key that the app checks its updates with; if that key ever changes in `apps/desktop/tauri.package.json`, change it there too. `scripts/install.test.sh` tries it with the newest release and with damaged ones, without installing anything, and `scripts/install-mac.test.sh` tries the Mac part on a runner. `MAC_KEY` belongs to the secret `INSTALLER_KEY` in the environment `release`; to replace it, change both and publish a release and the website. When the package is built on a newer Ubuntu, raise the version of glibc that the script asks for.

## Publishing

The website has versions of its own. release-please collects the changes under `site/` in a pull request, and merging it uploads the site: the job `website` in `.github/workflows/main.yml` replaces the folder `public_html/trinday` on the web space at Hetzner and nothing else there. The release is never marked as the latest one, because the app and the server look there for their updates.

The environment `website` on GitHub holds `SITE_SFTP_USER` and `SITE_SFTP_PASSWORD`. If Hetzner changes the key of the server, compare the new one with konsoleH and enter it in the job.
