#!/usr/bin/env bash
# Builds Swofty Core for Overcooked 2 into games/overcooked_2/dist/, the example addons into
# games/overcooked_2/examples/<name>/dist/ (Taco Stand also as a publishable zip there), checks that the templates
# build against it, and runs the host tests.
#
#   games/overcooked_2/build.sh [--no-tests] [--debug]
#
# Needs the .NET 8 SDK, curl and Python 3 (`nix develop` has them; on Windows, run it from Git Bash). Unity Doorstop (LGPL-2.1, shipped unmodified with its licence) is
# downloaded from its GitHub release and checked against the sha256 sums below; it is never committed.
set -euo pipefail

# `pwd -W` gives Git Bash on Windows a path dotnet reads too.
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && { pwd -W 2>/dev/null || pwd; })
cd "$here"

doorstop_version=4.5.0
doorstop_linux_sha256=732dd123f0b7e1165329633b9b998fa91c14046dd37af6f63a318937ebad47d4
doorstop_windows_sha256=7bb953e8d883c8bde76ced96f6d0e45660ad6e0151880d8ab5856bf4f532b147
doorstop_license_sha256=20c17d8b8c48a600800dfd14f95d5cb9ff47066a9641ddeab48dc54aec96e331

tests=1
config=Release
for arg in "$@"; do
  case $arg in
    --no-tests) tests=0 ;;
    --debug) config=Debug ;;
    *) echo "build.sh: unknown argument $arg" >&2; exit 2 ;;
  esac
done

if ! command -v dotnet >/dev/null; then
  echo "build.sh: dotnet not found; install the .NET 8 SDK or run inside 'nix develop'" >&2
  exit 1
fi
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_SKIP_FIRST_TIME_EXPERIENCE=1

# Windows has `python` and often a `python3` that only points at the Microsoft Store.
python=
for candidate in python3 python; do
  if "$candidate" -c 'import zipfile' >/dev/null 2>&1; then
    python=$candidate
    break
  fi
done
if [ -z "$python" ]; then
  echo "build.sh: python 3 not found" >&2
  exit 1
fi

unzip_one() {
  "$python" - "$1" "$2" "$3" <<'PY'
import os, sys, zipfile
src, member, dest = sys.argv[1:]
os.makedirs(dest, exist_ok=True)
with zipfile.ZipFile(src) as z, open(os.path.join(dest, os.path.basename(member)), "wb") as out:
    out.write(z.read(member))
PY
}

fetch() {
  local name=$1 sha=$2 url=$3 out=".downloads/$1"
  mkdir -p .downloads
  if [ ! -f "$out" ] || ! echo "$sha  $out" | sha256sum -c --status; then
    echo "downloading $name"
    curl -fsSL --retry 3 -o "$out.part" "$url"
    mv "$out.part" "$out"
  fi
  if ! echo "$sha  $out" | sha256sum -c --status; then
    echo "build.sh: $name does not match its sha256 $sha" >&2
    rm -f "$out"
    exit 1
  fi
}

release=https://github.com/NeighTools/UnityDoorstop/releases/download/v$doorstop_version
fetch "doorstop_linux_release_$doorstop_version.zip" "$doorstop_linux_sha256" "$release/doorstop_linux_release_$doorstop_version.zip"
fetch "doorstop_win_release_$doorstop_version.zip" "$doorstop_windows_sha256" "$release/doorstop_win_release_$doorstop_version.zip"
fetch "doorstop_LICENSE_$doorstop_version" "$doorstop_license_sha256" "https://raw.githubusercontent.com/NeighTools/UnityDoorstop/v$doorstop_version/LICENSE"

dotnet build core/Swofty.Overcooked2.Core.csproj -c "$config" -nologo -v quiet
dotnet build examples/hello-kitchen/HelloKitchen.csproj -c "$config" -nologo -v quiet
dotnet build examples/taco-stand/TacoStand.csproj -c "$config" -nologo -v quiet
dotnet build examples/haunted-larder/HauntedLarder.csproj -c "$config" -nologo -v quiet
dotnet build examples/carousel-cafe/CarouselCafe.csproj -c "$config" -nologo -v quiet
dotnet build examples/dungeon-larder/DungeonLarder.csproj -c "$config" -nologo -v quiet
dotnet build examples/dungeon-works/DungeonWorks.csproj -c "$config" -nologo -v quiet
dotnet build examples/clockwork-pastry/ClockworkPastry.csproj -c "$config" -nologo -v quiet
dotnet build examples/clockwork-works/ClockworkWorks.csproj -c "$config" -nologo -v quiet
dotnet build examples/molten-pantry/MoltenPantry.csproj -c "$config" -nologo -v quiet
dotnet build examples/molten-works/MoltenWorks.csproj -c "$config" -nologo -v quiet
dotnet build examples/sky-pantry/SkyPantry.csproj -c "$config" -nologo -v quiet
dotnet build examples/sky-works/SkyWorks.csproj -c "$config" -nologo -v quiet

prop() {
  sed -n "s:.*<$1>\(.*\)</$1>.*:\1:p" Directory.Build.props | head -n1
}
core_version=$(prop SwoftyCoreVersion)
std_version=$(prop SwoftyStdVersion)
harmony_version=$(prop HarmonyVersion)

rm -rf dist
mkdir -p dist/core dist/doorstop/linux_x64 dist/doorstop/windows_x86 dist/doorstop/windows_x64
cp "core/bin/$config/Swofty.Overcooked2.Core.dll" "core/bin/$config/Swofty.Overcooked2.dll" "core/bin/$config/0Harmony.dll" dist/core/
unzip_one ".downloads/doorstop_linux_release_$doorstop_version.zip" x64/libdoorstop.so dist/doorstop/linux_x64
unzip_one ".downloads/doorstop_win_release_$doorstop_version.zip" x86/winhttp.dll dist/doorstop/windows_x86
unzip_one ".downloads/doorstop_win_release_$doorstop_version.zip" x64/winhttp.dll dist/doorstop/windows_x64
cp ".downloads/doorstop_LICENSE_$doorstop_version" dist/doorstop/LICENSE
printf '{"core": "%s", "std": "%s", "harmony": "%s", "doorstop": "%s"}\n' \
  "$core_version" "$std_version" "$harmony_version" "$doorstop_version" > dist/core.json

example=examples/hello-kitchen
rm -rf "$example/dist"
mkdir -p "$example/dist"
cp "$example/swofty.json" "$example/bin/$config/HelloKitchen.dll" "$example/dist/"

zip_addon() {
  "$python" - "$1" "$2" <<'PY'
import os, sys, zipfile
src, dest = sys.argv[1], sys.argv[2]
files = sorted(os.path.relpath(os.path.join(d, f), src) for d, _, fs in os.walk(src) for f in fs)
with zipfile.ZipFile(dest, "w", zipfile.ZIP_DEFLATED) as z:
    for rel in files:
        info = zipfile.ZipInfo(rel.replace(os.sep, "/"), (2026, 1, 1, 0, 0, 0))
        info.external_attr = 0o644 << 16
        info.compress_type = zipfile.ZIP_DEFLATED
        with open(os.path.join(src, rel), "rb") as fh:
            z.writestr(info, fh.read())
PY
}

sample=examples/taco-stand
sample_version=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' "$sample/swofty.json" | head -n1)
rm -rf "$sample/dist"
mkdir -p "$sample/dist/swofty.taco-stand"
cp -r "$sample/swofty.json" "$sample/icon.png" "$sample/models" "$sample/textures" "$sample/icons" "$sample/bin/$config/TacoStand.dll" "$sample/dist/swofty.taco-stand/"
zip_addon "$sample/dist/swofty.taco-stand" "$sample/dist/swofty.taco-stand-$sample_version.zip"

for map in haunted-larder:HauntedLarder carousel-cafe:CarouselCafe dungeon-larder:DungeonLarder dungeon-works:DungeonWorks clockwork-pastry:ClockworkPastry clockwork-works:ClockworkWorks molten-pantry:MoltenPantry molten-works:MoltenWorks sky-pantry:SkyPantry sky-works:SkyWorks; do
  example=examples/${map%%:*}
  id=swofty.${map%%:*}
  version=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' "$example/swofty.json" | head -n1)
  out=$example/dist/$id
  rm -rf "$example/dist"
  mkdir -p "$out/art"
  cp "$example/swofty.json" "$example/bin/$config/${map##*:}.dll" "$out/"
  cp "$example/art/icon.png" "$out/icon.png"
  cp "$example"/art/*.obj "$out/art/"
  for png in "$example"/art/*.png; do
    [ "$(basename "$png")" = icon.png ] || cp "$png" "$out/art/"
  done
  zip_addon "$out" "$example/dist/$id-$version.zip"
done

template=../../templates/overcooked-2-addon
dotnet build "$template/MyKitchen.csproj" -c "$config" -nologo -v quiet -p:SwoftyCoreDir="$here/dist"
dotnet build ../../templates/overcooked-2-content-addon/MyFood.csproj -c "$config" -nologo -v quiet -p:SwoftyCoreDir="$here/dist"

if [ "$tests" = 1 ]; then
  dotnet test tests/Swofty.Overcooked2.Tests.csproj -c "$config" -nologo -v quiet
fi

echo "built $here/dist (core $core_version, std $std_version, Harmony $harmony_version, Doorstop $doorstop_version)"
