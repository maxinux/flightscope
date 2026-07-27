#!/usr/bin/env bash
# Populates assets/manufacturer-logos/ with a small set of aircraft
# manufacturer logos, for the FIDS board's "use the manufacturer's logo when
# it's a private/general-aviation aircraft" fallback
# (src/adapters/logos/manufacturer_static.rs).
#
# That directory is gitignored -- these are third-party brand marks, not
# this project's to redistribute -- so run this script locally after
# cloning if you want the fallback to actually resolve anything. Without
# it, the FIDS board just falls back to text-only rendering, exactly like
# an unresolved airline logo already does.
#
# Source: Google's public, unauthenticated favicon endpoint
# (google.com/s2/favicons?domain=...), live-verified during this script's
# creation to return real PNGs for every domain listed below. There is no
# known free, unauthenticated, manufacturer-name-keyed *logo* API (unlike
# pics.avs.io for airline IATA codes) -- a site favicon is what's actually
# available, so quality varies by manufacturer and this is knowingly a
# lower bar than a proper brand logo.
#
# Each key on the left MUST match what
# `manufacturer_static::manufacturer_logo_key` produces for that
# manufacturer's typical adsbdb.com-reported name (lowercase, non-alphanumeric
# runs collapsed to single dashes) -- e.g. "Cessna" -> "cessna". Add a new
# line here for any other manufacturer you want covered; the FIDS board picks
# it up automatically once the file exists, no code change needed.

set -uo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out_dir="$script_dir/../assets/manufacturer-logos"
mkdir -p "$out_dir"

# key                domain
manufacturers="
cessna              cessna.com
piper                piper.com
beechcraft           beechcraft.com
cirrus               cirrusaircraft.com
mooney               mooney.com
robinson             robinsonheli.com
bell                 bellflight.com
airbus               airbus.com
boeing               boeing.com
embraer              embraer.com
bombardier           bombardier.com
gulfstream           gulfstream.com
dassault             dassault-aviation.com
daher                daher.com
"

fetched=0
failed=0

while read -r key domain; do
  [ -z "$key" ] && continue
  dest="$out_dir/$key.png"
  tmp="$dest.tmp"
  if curl -fsSL --max-time 10 -o "$tmp" \
      "https://www.google.com/s2/favicons?domain=${domain}&sz=256"; then
    # PNG magic-byte sanity check -- mirrors
    # adapters/logos/avs_io.rs's/manufacturer_static.rs's own is_valid_png.
    if [ "$(head -c8 "$tmp" | xxd -p)" = "89504e470d0a1a0a" ]; then
      mv "$tmp" "$dest"
      echo "fetched: $key ($domain)"
      fetched=$((fetched + 1))
      continue
    fi
    echo "skipped: $key ($domain) -- response wasn't a valid PNG" >&2
  else
    echo "skipped: $key ($domain) -- request failed" >&2
  fi
  rm -f "$tmp"
  failed=$((failed + 1))
done <<< "$manufacturers"

echo
echo "$fetched fetched, $failed skipped -- see $out_dir"
