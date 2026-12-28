#!/usr/bin/env bash
# Usage: cdn-publish.sh <tag> <artefacts-dir> [installer-dir]
# Needs R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY, R2_ENDPOINT, R2_BUCKET; aws, curl, jq, sha256sum.
# Optional: CDN_BASE (default https://cdn.swofty.net), PUBLISHED_AT, NOTES_URL.
set -euo pipefail

tag=${1:?tag}
dir=${2:?artefacts directory}
installers=${3:-}
version=${tag#v}
cdn=${CDN_BASE:-https://cdn.swofty.net}
notes=${NOTES_URL:-https://github.com/Swofty-Developments/SwoftyLauncher/releases/tag/$tag}
published=${PUBLISHED_AT:-$(date -u +%Y-%m-%dT%H:%M:%SZ)}
prefix="launcher/$tag"

export AWS_ACCESS_KEY_ID=$R2_ACCESS_KEY_ID
export AWS_SECRET_ACCESS_KEY=$R2_SECRET_ACCESS_KEY
export AWS_DEFAULT_REGION=auto
export AWS_EC2_METADATA_DISABLED=true
export AWS_REQUEST_CHECKSUM_CALCULATION=when_required
export AWS_RESPONSE_CHECKSUM_VALIDATION=when_required

put() {
  aws s3 cp "$1" "s3://$R2_BUCKET/$2" --endpoint-url "$R2_ENDPOINT" --only-show-errors \
    --cache-control "$3" ${4:+--content-type "$4"}
}

# The CDN can answer 404 for minutes after an upload, so a failed download is tried again for up to 10 minutes.
fetch_sha() {
  local url=$1 sha waited=0 step=5
  while true; do
    # A stalled download fails too: no connection in 30 s, or under 10 kB/s for 60 s.
    if sha=$(curl -fsSL --connect-timeout 30 --speed-limit 10240 --speed-time 60 "$url" | sha256sum | cut -d' ' -f1) && [ -n "$sha" ]; then
      echo "$sha"
      return 0
    fi
    [ "$waited" -lt 600 ] || break
    [ "$step" -le $((600 - waited)) ] || step=$((600 - waited))
    echo "$url is not there yet, trying again in $step s ($waited s waited)" >&2
    sleep "$step"
    waited=$((waited + step))
    step=$((step * 2 < 60 ? step * 2 : 60))
  done
  echo "::error::$url still could not be downloaded after $((waited / 60)) minutes of trying; it was uploaded, so re-run the publish once the CDN serves it" >&2
  return 1
}

cd "$dir"
sha256sum -c SHA256SUMS
files=(swofty-launcher-* SHA256SUMS)

assets='[]'
for f in "${files[@]}"; do
  put "$f" "$prefix/$f" "public, max-age=31536000, immutable"
  want=$(sha256sum "$f" | cut -d' ' -f1)
  got=$(fetch_sha "$cdn/$prefix/$f")
  if [ "$want" != "$got" ]; then
    echo "::error::$cdn/$prefix/$f has SHA-256 $got, expected $want"
    exit 1
  fi
  echo "verified $prefix/$f $want"
  assets=$(jq -c --arg name "$f" --arg url "$cdn/$prefix/$f" --argjson size "$(stat -c %s "$f")" --arg sha "$want" \
    '. + [{name: $name, url: $url, size: $size, sha256: $sha}]' <<<"$assets")
done

cd - >/dev/null

current=$(curl -fsSL --retry 3 "$cdn/launcher/latest.json" 2>/dev/null | jq -r '.version // empty' 2>/dev/null || true)
older=false
if [ -n "$current" ] && [ "$current" != "$version" ] && [ "$(printf '%s\n%s\n' "$current" "$version" | sort -V | tail -n1)" = "$current" ]; then
  older=true
fi

case "$version" in
  *-design.*)
    design=$(curl -fsSL --retry 3 "$cdn/launcher/design/latest.json" 2>/dev/null | jq -r '.version // empty' 2>/dev/null || true)
    if [ -n "$design" ] && [ "$design" != "$version" ] && [ "$(printf '%s\n%s\n' "$design" "$version" | sort -V | tail -n1)" = "$design" ]; then
      echo "launcher/design/latest.json stays at $design, $tag is older"
      exit 0
    fi
    manifest=$(mktemp)
    jq -n --arg version "$version" --arg tag "$tag" --arg published "$published" --arg notes "$notes" \
      --argjson assets "$assets" \
      '{schema: 1, version: $version, tag: $tag, published_at: $published, notes_url: $notes, assets: $assets}' >"$manifest"
    put "$manifest" "launcher/design/latest.json" "public, max-age=60" "application/json"
    echo "wrote launcher/design/latest.json for $tag"
    cat "$manifest"
    exit 0
    ;;
  *-*)
    echo "$tag is a pre-release; launcher/latest.json and the installers are left as they are"
    exit 0
    ;;
esac

if [ "$older" = false ] && [ -n "$installers" ] && [ -d "$installers" ]; then
  for f in "$installers"/SwoftyLauncherInstaller*; do
    [ -f "$f" ] || continue
    put "$f" "launcher/latest/$(basename "$f")" "public, max-age=300"
    echo "uploaded launcher/latest/$(basename "$f")"
  done
fi

if [ "$older" = true ]; then
  echo "launcher/latest.json stays at $current, $tag is older"
  exit 0
fi

manifest=$(mktemp)
jq -n --arg version "$version" --arg tag "$tag" --arg published "$published" --arg notes "$notes" \
  --argjson assets "$assets" \
  '{schema: 1, version: $version, tag: $tag, published_at: $published, notes_url: $notes, assets: $assets}' >"$manifest"
put "$manifest" "launcher/latest.json" "public, max-age=60" "application/json"
echo "wrote launcher/latest.json for $tag"
cat "$manifest"
