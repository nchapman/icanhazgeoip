#!/bin/sh
set -eu

if [ ! -s "$GEOIP_DIR/GeoLite2-City.mmdb" ] || [ ! -s "$GEOIP_DIR/GeoLite2-ASN.mmdb" ]; then
    update-geoip.sh
fi

# Only the updater needs credentials and write access to the volume.
unset GEOIPUPDATE_ACCOUNT_ID GEOIPUPDATE_LICENSE_KEY
exec setpriv --reuid=nobody --regid=nogroup --clear-groups icanhazgeoip
