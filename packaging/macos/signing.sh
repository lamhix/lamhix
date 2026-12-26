#!/bin/bash
# Makes a certificate to sign Lamhix with on macOS.
#
#   packaging/macos/signing.sh             for the builds of this Mac, once on each
#   packaging/macos/signing.sh --release   for the releases, once and for all
#
# macOS remembers what you allowed (your folders, Accessibility, the network) by an app's
# signature. Without a certificate every build is a new app to it, and it asks again.
# build.sh uses the certificates when they are there. Neither replaces Apple's: the first
# open of a download still needs Open Anyway.
#
# To remove one: Keychain Access > My Certificates > Lamhix Local Signing, or Lamhix Release
# Signing.
set -euo pipefail
cd "$(dirname "$0")/../.."
repository=lamhix/lamhix
public=packaging/macos/release.crt
kept=$HOME/.lamhix-signing/macos-release.p12

if [ "$(uname -s)" != Darwin ]; then
  echo "This is for macOS." >&2
  exit 1
fi
case "${1:-}" in
  "") release=false name="Lamhix Local Signing" days=3650 ;;
  --release) release=true name="Lamhix Release Signing" days=7300 ;;
  *) sed -n '2,5s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac

if $release; then
  if [ -e "$public" ] || [ -e "$kept" ]; then
    echo "The releases have a certificate already ($public, $kept)." >&2
    echo "With another one, macOS asks everybody for everything again." >&2
    exit 1
  fi
  if ! gh auth status >/dev/null 2>&1; then
    echo "This gives the certificate to GitHub, with its command line: brew install gh, gh auth login." >&2
    exit 1
  fi
  echo "The certificate is kept in $kept, behind a password."
  read -rs -p "A password for it: " password; echo
  read -rs -p "Once more: " again; echo
  if [ "${#password}" -lt 8 ] || [ "$password" != "$again" ]; then
    echo "The two have to be the same, with 8 characters or more. Nothing was made." >&2
    exit 1
  fi
else
  if security find-certificate -c "$name" >/dev/null 2>&1; then
    echo "The certificate \"$name\" is already there."
    exit 0
  fi
  password=$(uuidgen)
fi

umask 077
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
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
/usr/bin/openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days "$days" -config "$dir/config" \
  -keyout "$dir/key" -out "$dir/certificate" 2>/dev/null
PASSWORD=$password /usr/bin/openssl pkcs12 -export -inkey "$dir/key" -in "$dir/certificate" \
  -name "$name" -out "$dir/both.p12" -passout env:PASSWORD
# Only codesign may use the key, and it can't be taken out of the keychain again.
security import "$dir/both.p12" -P "$password" -T /usr/bin/codesign -x >/dev/null

if $release; then
  base64 < "$dir/both.p12" | gh secret set MACOS_CERTIFICATE --repo "$repository"
  printf %s "$password" | gh secret set MACOS_CERTIFICATE_PASSWORD --repo "$repository"
  mkdir -p "$(dirname "$kept")"
  cp "$dir/both.p12" "$kept"
  cp "$dir/certificate" "$public"
  chmod 644 "$public"
  echo
  echo "Done. GitHub signs the releases with it from now on, and so does this Mac its builds."
  echo "- Commit $public: a release that isn't signed with it is refused."
  echo "- Put a copy of $kept and its password in a safe place."
  echo "  Without them, macOS asks everybody for everything again after an update."
else
  echo "Done: \"$name\" is in your keychain."
fi
echo "Now run packaging/macos/build.sh --install. If macOS asks whether codesign may use the"
echo "key, type your Mac's password and choose Always Allow. Lamhix asks for your folders one"
echo "last time after that."
