#!/bin/bash
# Creates the self-signed identity that Picu builds are signed with, in the login Keychain.
# A stable identity keeps macOS treating every build as the same app, for example for notifications.
# Run once per Mac. The first build after it asks to use the key: choose "Always Allow".
set -euo pipefail
NAME="Picu Local Signing"
if security find-identity -p codesigning | grep -q "$NAME"; then
  echo "\"$NAME\" already exists"
  exit
fi
DIR=$(mktemp -d)
trap 'rm -rf "$DIR"' EXIT
umask 077
/usr/bin/openssl rand -hex 24 >"$DIR/pass"
/usr/bin/openssl req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes -subj "/CN=$NAME" \
  -keyout "$DIR/key.pem" -out "$DIR/cert.pem" -config /dev/stdin 2>/dev/null <<'CONF'
[req]
distinguished_name = dn
x509_extensions = ext
[dn]
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CONF
/usr/bin/openssl pkcs12 -export -inkey "$DIR/key.pem" -in "$DIR/cert.pem" -name "$NAME" \
  -out "$DIR/id.p12" -passout "file:$DIR/pass"
security import "$DIR/id.p12" -k "$HOME/Library/Keychains/login.keychain-db" \
  -P "$(cat "$DIR/pass")" -T /usr/bin/codesign >/dev/null
echo "Created \"$NAME\""
