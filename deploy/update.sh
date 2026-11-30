#!/usr/bin/env bash
# Updates Airobot on this server to the newest release, safely:
#
#   ./update.sh            update now (nothing happens when already up to date)
#   ./update.sh --nightly  the same, and from now on every night at 03:15
#
# It refreshes these deploy files (new settings arrive with new releases),
# pulls the newest image, and only when there is a new one: backs up the
# database first (kept 14 days in ./backups), then restarts on it. Nothing to
# edit for a release: with AIROBOT_VERSION=latest in .env it follows them.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
FILES="https://raw.githubusercontent.com/azavibe/airo-bot/main/deploy"

if [ "${1:-}" = "--nightly" ]; then
	line="15 3 * * * $here/update.sh >> $here/update.log 2>&1"
	{ crontab -l 2>/dev/null | grep -vF "$here/update.sh" || true; echo "$line"; } | crontab -
	echo "Airobot now updates itself every night at 03:15 (server time); see $here/update.log."
fi

echo "== $(date -u '+%F %T') UTC"

# The deploy files: from git in a clone of the repository, else from GitHub.
# Each file is replaced, not rewritten, so this script can update itself.
if git -C "$here" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
	git -C "$here" pull --ff-only -q || echo "Couldn't update the deploy files with git pull; carrying on."
else
	for f in docker-compose.yml Caddyfile env.example README.md update.sh; do
		if curl -fsSL "$FILES/$f" -o "$f.new"; then
			mv "$f.new" "$f"
		else
			rm -f "$f.new"
			echo "Couldn't download $f; keeping the one here."
		fi
	done
	chmod +x update.sh
fi

pinned=$(sed -n "s/^AIROBOT_VERSION=['\"]\{0,1\}\([^'\"]*\)['\"]\{0,1\}$/\1/p" .env | head -1)
if [ -n "$pinned" ] && [ "$pinned" != "latest" ]; then
	echo "Note: .env pins AIROBOT_VERSION=$pinned. Set it to latest to follow new releases."
fi

image=$(docker compose config --images | grep -m1 '/airobot')
docker compose pull -q app
container=$(docker compose ps -q app)
running=$([ -n "$container" ] && docker inspect --format '{{.Image}}' "$container" || true)
newest=$(docker image inspect --format '{{.Id}}' "$image")

if [ "$running" = "$newest" ]; then
	# Same version; still apply any change to .env or the deploy files.
	docker compose up -d
	echo "Already on the newest Airobot."
	exit 0
fi

# A new version: back up first, and stop here if the backup fails.
mkdir -p backups
backup="backups/airobot-$(date -u +%F-%H%M).sql.gz"
docker compose exec -T postgres pg_dump -U airobot_user airobot | gzip >"$backup"
echo "Backed up the database to $here/$backup."

docker compose up -d
docker image prune -f >/dev/null
find backups -name 'airobot-*.sql.gz' -mtime +14 -delete
echo "Updated to $(docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.version"}}' "$image" 2>/dev/null || echo 'the newest release')."
