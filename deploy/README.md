# Running Airobot on a server

One small server (1–2 GB of memory is enough to start) running three
containers: Airobot, PostgreSQL and Caddy, which gets the HTTPS certificate by
itself. **Nothing is built on the server.** GitHub builds the Docker image when
a release is tagged and publishes it to `ghcr.io/azavibe/airobot`; the server
only pulls it.

## Quick install

On a fresh Debian or Ubuntu server, logged in as root (an SSH app on your
phone, such as Termius, or your provider's browser console works too):

```sh
curl -fsSL https://raw.githubusercontent.com/azavibe/airo-bot/main/deploy/install.sh | bash
```

It does steps 1, 3 and 4 below for you: Docker, the firewall (SSH, 80 and 443;
it keeps whatever port SSH uses open), the files in `/opt/airobot`, and the
settings. It makes the secrets on the server, where they stay (`.env`,
readable by root only), and asks only for the domain and your mail service's
SMTP settings. Point the domain at the server first (step 2). Running it again
keeps the settings and updates to the newest release.

You still do the rest of step 1 yourself: change the root password and switch
to an SSH key.

## 1. Prepare the server

Do this once, as root, on a fresh Debian or Ubuntu server.

```sh
# Change the root password you were emailed (it was sent in clear text), then
# log in with an SSH key instead: from your computer, `ssh-copy-id root@<server>`.
passwd

# Docker: follow https://docs.docker.com/engine/install/ for your system.

# Firewall: SSH, HTTP and HTTPS only.
ufw allow 22/tcp && ufw allow 80/tcp && ufw allow 443/tcp && ufw allow 443/udp
ufw enable
```

Once the key works, set `PasswordAuthentication no` in `/etc/ssh/sshd_config`
and `systemctl restart ssh`, so nobody can guess a password.

PostgreSQL is never published to the internet: only Caddy has ports (80, 443).

## 2. Point the domain at it

At your domain's DNS provider (Spaceship: Domains → the domain → DNS records),
make these records, and delete any others for `@` and `www` (parking pages,
old servers):

| Type | Host | Value |
|---|---|---|
| A | `@` | the server's IPv4 address |
| A | `www` | the server's IPv4 address |

Don't add an `AAAA` (IPv6) record yet. Docker doesn't pass IPv6 visitors'
addresses through to the app, so every IPv6 visitor would look like one person
to the per-address limits. Add it only after setting Docker up for IPv6.

Check from your computer: `dig +short <your domain>` shows the server's
address. Caddy can't get a certificate until it does.

## 3. Configure

```sh
git clone https://github.com/azavibe/airo-bot.git
cd airo-bot/deploy
cp env.example .env
chmod 600 .env
```

Fill in `.env`; every setting is explained in it. The ones the server refuses
to start without:

- `DOMAIN` (no `https://`), `POSTGRES_PASSWORD` (`openssl rand -hex 24`).
- `PROVIDER_KEY_SECRET` (`openssl rand -hex 32`). **It can never change** once
  people have saved AI keys or connected Google, Stripe or Shopify. Back it up
  somewhere safe, apart from the server.
- `VAPID_PRIVATE_KEY` (the command is in the file).
- `SMTP_*`: sign-in links are sent by email, so a mail service is required
  (Resend, Postmark, Amazon SES or your own SMTP server). Set up its SPF and
  DKIM records for the sending domain at your DNS provider, or the links land
  in spam.

## 4. Start

```sh
docker compose pull          # needs a published release, see "Releases" below
docker run --rm --env-file .env -v "$PWD/Caddyfile:/etc/caddy/Caddyfile:ro" caddy:2 caddy validate --config /etc/caddy/Caddyfile
docker compose up -d
docker compose logs -f app   # Ctrl-C to leave
```

**Mail not set up yet?** The server can print a one-time sign-in link for
you (it works once, for 3 hours):

```sh
docker compose exec app airobot sign-in-link you@example.com
```

Open it in your browser.

If the app stops right away, its last log line says which setting is missing
or wrong. When it's up, open `https://<your domain>/health` (it says `ok`),
then the site itself.

**You, the owner.** Put your address in `.env` as `OWNER_EMAILS=you@example.com`
(comma-separated for more than one) and run `docker compose up -d`. Owners
see **Settings → Platform** (the people, their bots, Airo on your website)
and are never limited by credits: what your own offices spend is still
recorded, but nothing stops them. Without it, the first account that signs
in becomes the owner, so sign in yourself before telling anyone the address.

If the certificate isn't issued, check `docker compose logs caddy`: nearly
always the DNS record hasn't spread yet, or port 80/443 is blocked.

## The front desk

People who aren't signed in are greeted by **Airo**, which is on from the
start. Airo leads with quick replies: what to take off their plate, what
kind of business, how busy, and then offers to set up an office right in
the chat (a guest office, no email). Those steps come from
[`src/front_desk_flow.json`](../src/front_desk_flow.json) and never call AI.
Only text the flow can't place goes to AI, and only with
`OPENROUTER_API_KEY` set; without it, Airo keeps what was said and offers
to pass the question to a person by email.

To let Airo answer from your own business, sign in as the admin, open
**Settings → Platform → Front desk** and choose an office. Put what Airo may
tell visitors in that office's profile or documents
([`src/front_desk_facts.md`](../src/front_desk_facts.md) is a starting
text). Every chat then shows in the office's Website room, and visitors who
leave an email become contacts there. Until you choose one, Airo answers
from the starter facts. The same page shows the funnel from visit to
sign-up, and can switch Airo off. A daily credit cap and per-visitor limits
keep the AI cost bounded; visitors' chats are removed after 90 days.

## Secure connection

What you get without extra setup:

- **HTTPS everywhere.** Caddy gets a free Let's Encrypt certificate for the
  domain, renews it by itself, speaks only modern TLS (1.2 and 1.3), and
  redirects plain HTTP to HTTPS.
- **HSTS.** Browsers that have visited once refuse to use plain HTTP for the
  site for a year, so nobody can be downgraded on a café network.
- **Secure sign-in cookies.** With `APP_BASE_URL` on `https://` (the production
  setup enforces this) the session cookie is sent over HTTPS only, and the
  server refuses to start otherwise.
- **Secrets encrypted at rest** (`PROVIDER_KEY_SECRET`), sign-in secrets stored
  only as hashes, and the database never reachable from outside the server.

Check it after the first start: `curl -sI https://<your domain>` shows
`HTTP/2 200` and a `strict-transport-security` line, and
`curl -sI http://<your domain>` answers with a redirect to `https://`. For a
fuller report, run the domain through <https://www.ssllabs.com/ssltest/>.

Connecting to the server itself is secured by the SSH key and firewall in
step 1; don't leave password login on.

## Notifications and the Android app

When a bot needs someone's OK, asks them something, or a job is stuck or
failed, the office's owner is told: on each phone or computer where they
turned on **Settings → Account → Notifications**, at once, and by email when
it is still waiting a few minutes later (one email with everything open, at
most every 15 minutes; each person can turn the email off there).

- Phones and browsers need `VAPID_PRIVATE_KEY` (already required).
- Email goes through the same mail service as sign-in links. To send it from
  its own address, set `NOTIFY_FROM`, e.g. `Airobot <notify@auth.example.com>`:
  any address at a domain verified with the mail service works (with Resend,
  the domain you verified for sign-in, or another one you add under
  **Domains** with its DNS records).

On Android, either open the site in Chrome and choose **Install app** (or
**Add to Home screen**), or install the Android app, which is the same web
app full screen with its own icon and notifications. GitHub Actions builds
it (**Actions → Android App → Run workflow**, or with every release); the APK
is in the run's artifacts and attached to the release. To sign every build
with the same key, so a new APK installs over the last one, add the
repository secrets `ANDROID_KEYSTORE_BASE64` (a keystore made with
`keytool -genkeypair -keystore airobot.keystore -alias airobot -keyalg RSA -validity 10000`,
then `base64 -w0 airobot.keystore`), `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. Put the SHA-256 fingerprint
from the build's summary in `.env` as `ANDROID_CERT_SHA256` and restart: the
site then lists the app at `/.well-known/assetlinks.json`, and the app opens
without an address bar.

## Releases

Maintainers release by publishing a GitHub release (or pushing a tag) named
for the version, like `v0.9.0` (`v.0.9.0` and `0.9.0` work too; see
`CHANGELOG.md`); GitHub Actions then builds and publishes the image. If `docker compose pull` says
`denied` or `not found`, either no release has been published yet, or the
package is private: make it public in GitHub (the repository's Packages →
`airobot` → Package settings), or run `docker login ghcr.io` on the server
with a token that has `read:packages`.

Publishing a GitHub release named `v<version>` also builds the desktop app
for Windows and macOS and attaches the installers to it.

### Desktop updates inside the app

The desktop app updates itself: it shows **Updates available**, downloads
the new version with a progress bar, installs it without questions and
restarts. Update files are signed so the app only installs ones you made;
the key is set up once:

1. On your own computer (with Node.js), make a key pair. It asks for a
   password; keep the key file and the password somewhere safe, because
   every later update must be signed with the same key:

   ```sh
   npx @tauri-apps/cli signer generate -w airobot-updates.key
   ```

2. In GitHub, open the repository's **Settings → Secrets and variables →
   Actions** and add three secrets:
   - `TAURI_SIGNING_PRIVATE_KEY`: the contents of `airobot-updates.key`;
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password;
   - `AIROBOT_UPDATER_PUBKEY`: the contents of `airobot-updates.key.pub`.

This is for you, once: people who download the app do nothing. From the next
release on, the build signs each installer and publishes `latest.json`,
which installed apps read. Install that release by hand once; it and every
later version update themselves. Without the secrets, releases still build,
and the app offers the download in the browser instead.

## Updating

Nothing to do for a release: keep `AIROBOT_VERSION=latest` in `.env`, and the
server follows the newest one. Turn on the nightly update once:

```sh
cd airo-bot/deploy           # /opt/airobot after install.sh, which turns it on itself
./update.sh --nightly
```

Every night at 03:15 (server time) `update.sh` refreshes these deploy files,
pulls the newest image and, only when there is a new one, backs up the
database to `backups/` (kept 14 days) and restarts on it. It writes what it
did to `update.log`. Run `./update.sh` to update right away.

The database is updated automatically when the new version starts. To go
back, set the previous version in `.env` (`AIROBOT_VERSION=0.8.3`) and run
`docker compose up -d`; while it's pinned, updates wait. A version that
changed the database can't read it in reverse, so after an update that did,
go back by restoring the backup `update.sh` took before it.

## Backups

The database is the only thing that matters (plus your `.env`, kept apart).

```sh
mkdir -p ~/backups
docker compose exec -T postgres pg_dump -U airobot_user airobot | gzip > ~/backups/airobot-$(date +%F).sql.gz
```

`update.sh` takes one before every update (in `backups/`, kept 14 days). For a
backup every night as well, add this with `crontab -e` (adjust the path to where
the deploy files are):

```cron
45 2 * * * cd /root/airo-bot/deploy && mkdir -p backups && docker compose exec -T postgres pg_dump -U airobot_user airobot | gzip > backups/airobot-$(date +\%F).sql.gz && find backups -name 'airobot-*.sql.gz' -mtime +14 -delete
```

Copy the backups off the server too (your provider's backup option, or `rsync`
to another machine); a backup on the same disk doesn't survive losing the server.

To restore into an empty database: stop the app (`docker compose stop app`),
then `gunzip -c ~/backups/airobot-<date>.sql.gz | docker compose exec -T postgres psql -U airobot_user airobot`
and start it again.

## How it's wired

- **Caddy** (`Caddyfile`) serves `https://<domain>`, sends `www.` to it, and
  forwards to the app. It has a fixed address (172.30.0.2) on the Compose
  network, which the app lists in `TRUSTED_PROXY_IPS`: the visitor address
  Caddy reports is the only one the app believes for its per-address limits.
- **The app** runs with `APP_ENV=production`, so it refuses to start with
  development shortcuts or missing secrets.
- **Data** lives in Docker volumes: `airobot_postgres_data` (the database) and
  `caddy_data` (certificates; keep them, Let's Encrypt limits how often it will
  issue new ones).
