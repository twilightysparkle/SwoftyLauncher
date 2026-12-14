#!/usr/bin/env bash
# receive.sh: on the f1m box, the forced command of the cook box's ship key (swofty's authorized_keys, from= the cook
# box's private address). SSH_ORIGINAL_COMMAND is "receive <lane> <dir>": the tar on stdin goes into
# /srv/re/<lane>/<dir>, each top-level entry it carries replacing the one of that name. Only regular files and folders
# are taken; anything else, a bad lane, a path outside /srv/re/<lane>, or a tar that would leave under 40G free on
# the box (BOX.md) refuses the whole tar.
set -euo pipefail
LANES=' port-ue port-prod-1 port-prod-2 port-prod-3 seasons-cars '
CAP=$((40 * 1024 * 1024 * 1024))
KEEP=$((40 * 1000 * 1000 * 1000))
die() { echo "ship: $*" >&2; exit 2; }
read -r verb lane dir extra <<< "${SSH_ORIGINAL_COMMAND:-}" || true
[ "${verb:-}" = receive ] && [ -n "${dir:-}" ] && [ -z "${extra:-}" ] || die "usage: receive <lane> <dir>"
case $LANES in *" $lane "*) ;; *) die "unknown lane $lane" ;; esac
[[ $dir =~ ^[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*$ ]] || die "bad dir $dir"
case /$dir/ in */../*|*/./*) die "bad dir $dir" ;; esac
root=$(realpath -e "/srv/re/$lane")
dest=$root/$dir
mkdir -p "$dest"
case $(realpath -e "$dest")/ in "$root"/*) ;; *) die "$dir leaves /srv/re/$lane" ;; esac
free=$(df --output=avail -B1 "$root" | tail -1)
max=$(( free - KEEP < CAP ? free - KEEP : CAP ))
[ "$max" -gt 0 ] || die "the f1m box has under 40G free"
stage=$(mktemp -d "$root/.ship.XXXXXX")
trap 'rm -rf "$stage"' EXIT
head -c "$max" | tar -x --no-same-owner --no-same-permissions -C "$stage" -f -
bad=$(find "$stage" -mindepth 1 ! -type f ! -type d -print -quit)
[ -z "$bad" ] || die "refused: ${bad#"$stage"/} is not a file or folder"
shopt -s nullglob dotglob
for e in "$stage"/*; do
    rm -rf "${dest:?}/${e##*/}"
    mv "$e" "$dest/"
    echo "shipped $(du -sh "$dest/${e##*/}" | cut -f1) to $dest/${e##*/}"
done
