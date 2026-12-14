#!/usr/bin/env bash
# Publish packaging/aur to the AUR package "asscode" (first upload creates it).
# Needs: an AUR account with the public key of ~/.ssh/aur (or $AUR_KEY) added (My Account -> SSH Public Key), makepkg,
# the release key's public part in your keyring (gpg --import KEYS.asc), and the signed release tag v<pkgver> pushed.
# The PKGBUILD builds from that tag and makepkg checks its signature (validpgpkeys); this script refuses to publish
# unless that check passes here first.
# Usage: scripts/aur-publish.sh
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
key="${AUR_KEY:-$HOME/.ssh/aur}"
[[ -f "$key" ]] || { echo "no AUR key at $key" >&2; exit 1; }
export GIT_SSH_COMMAND="ssh -i $key -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new"

cd "$repo_root/packaging/aur"
version="$(sed -n 's/^pkgver=//p' PKGBUILD)"
revision="$(sed -n 's/^pkgrel=//p' PKGBUILD)"
fpr="$(sed -n "s/^validpgpkeys=('\([0-9A-F]\{40\}\)').*/\1/p" PKGBUILD)"
[[ -n "$fpr" ]] || { echo "PKGBUILD has no release key fingerprint in validpgpkeys" >&2; exit 1; }
grep -q "?signed\")" PKGBUILD || { echo "PKGBUILD source is not the signed tag" >&2; exit 1; }
# Fetch the tag and check its signature exactly as an AUR user's makepkg will.
check="$(mktemp -d)"
trap 'rm -rf -- "$check"' EXIT
SRCDEST="$check" BUILDDIR="$check" makepkg --verifysource -f \
    || { echo "v$version is not signed by $fpr (or the key is not in your keyring); not published" >&2; exit 1; }
makepkg --printsrcinfo > .SRCINFO

work="$(mktemp -d)"
trap 'rm -rf -- "$work" "$check"' EXIT
git clone -q ssh://aur@aur.archlinux.org/asscode.git "$work/asscode"
cp PKGBUILD .SRCINFO asscode.install "$work/asscode/"
cd "$work/asscode"
git add PKGBUILD .SRCINFO asscode.install
if git diff --cached --quiet; then echo "AUR already up to date"; exit 0; fi
git -c user.name="TheAssFoundation" -c user.email="356856693+TheAssFoundation@users.noreply.github.com" commit -q -m "asscode $version-$revision"
git push -q origin HEAD:master
echo "published: https://aur.archlinux.org/packages/asscode ($version-$revision)"
