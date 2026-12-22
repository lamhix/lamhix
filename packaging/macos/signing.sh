#!/bin/bash
# Once on a Mac you build Lamhix on: makes a certificate to sign your builds with.
#
# macOS remembers what you allowed (your folders, Accessibility, the network) by an app's
# signature. Without a certificate every build is a new app to it, and it asks again.
# build.sh --install uses the certificate when it is there.
#
# It is for this Mac only and nothing else is made to trust it. To remove it: Keychain
# Access > My Certificates > Lamhix Local Signing.
set -euo pipefail
name="Lamhix Local Signing"

if [ "$(uname -s)" != Darwin ]; then
  echo "This is for macOS." >&2
  exit 1
fi
if security find-certificate -c "$name" >/dev/null 2>&1; then
  echo "The certificate \"$name\" is already there."
  exit 0
fi

umask 077
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
password=$(uuidgen)
cat > "$dir/config" <<CONFIG
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = $name
[use]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CONFIG
# The system's openssl: what a newer one writes, the keychain can't read.
/usr/bin/openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 3650 -config "$dir/config" \
  -keyout "$dir/key" -out "$dir/certificate" 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey "$dir/key" -in "$dir/certificate" -name "$name" \
  -out "$dir/both.p12" -passout "pass:$password"
# Only codesign may use the key, and it can't be taken out of the keychain again.
security import "$dir/both.p12" -P "$password" -T /usr/bin/codesign -x >/dev/null
echo "Done: \"$name\" is in your keychain."
echo "Now run packaging/macos/build.sh --install. If macOS asks whether codesign may use the"
echo "key, type your Mac's password and choose Always Allow. Lamhix asks for your folders one"
echo "last time after that."
