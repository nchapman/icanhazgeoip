#!/bin/sh
set -eu

: "${GEOIPUPDATE_ACCOUNT_ID:?MaxMind account ID required}"
: "${GEOIPUPDATE_LICENSE_KEY:?MaxMind license key required}"
export GEOIPUPDATE_EDITION_IDS='GeoLite2-City GeoLite2-ASN'

mkdir -p "$GEOIP_DIR"
stage=$(mktemp -d "$GEOIP_DIR/.update.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

# Seed the updater for conditional downloads, preserving unchanged mtimes.
for edition in $GEOIPUPDATE_EDITION_IDS; do
    file="$GEOIP_DIR/$edition.mmdb"
    if [ -s "$file" ]; then
        cp -p "$file" "$stage/"
    fi
done
geoipupdate -f /dev/null -d "$stage"

# Check both databases before publishing either via same-filesystem rename.
for edition in $GEOIPUPDATE_EDITION_IDS; do
    file="$stage/$edition.mmdb"
    if ! mmdblookup -v -f "$file" -i 127.0.0.1 2>/dev/null | grep -Eq "^ +Type: +$edition$"; then
        echo "Invalid or missing $edition database" >&2
        exit 1
    fi
    chmod 644 "$file"
done
for edition in $GEOIPUPDATE_EDITION_IDS; do
    mv -f "$stage/$edition.mmdb" "$GEOIP_DIR/"
done
