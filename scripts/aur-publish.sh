#!/usr/bin/env bash
# Publish packaging/aur to the AUR package "asscode" (first upload creates it).
# Needs: an AUR account with the public key of ~/.ssh/aur (or $AUR_KEY) added (My Account -> SSH Public Key), and the
# release tag pushed (the PKGBUILD's checksum is taken from GitHub's archive of that tag).
# Usage: scripts/aur-publish.sh
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
key="${AUR_KEY:-$HOME/.ssh/aur}"
[[ -f "$key" ]] || { echo "no AUR key at $key" >&2; exit 1; }
export GIT_SSH_COMMAND="ssh -i $key -o IdentitiesOnly=yes -o StrictHostKeyChecking=accept-new"

cd "$repo_root/packaging/aur"
version="$(sed -n 's/^pkgver=//p' PKGBUILD)"
revision="$(sed -n 's/^pkgrel=//p' PKGBUILD)"
url="https://github.com/TheAssFoundation/asscode/archive/refs/tags/v$version.tar.gz"
sum="$(curl -fsSL "$url" | sha256sum | cut -d' ' -f1)"
sed -i "s/^sha256sums=.*/sha256sums=('$sum')/" PKGBUILD
makepkg --printsrcinfo > .SRCINFO

work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
git clone -q ssh://aur@aur.archlinux.org/asscode.git "$work/asscode"
cp PKGBUILD .SRCINFO asscode.install "$work/asscode/"
cd "$work/asscode"
git add PKGBUILD .SRCINFO asscode.install
if git diff --cached --quiet; then echo "AUR already up to date"; exit 0; fi
git -c user.name="TheAssFoundation" -c user.email="356856693+TheAssFoundation@users.noreply.github.com" commit -q -m "asscode $version-$revision"
git push -q origin HEAD:master
echo "published: https://aur.archlinux.org/packages/asscode ($version-$revision)"
