#!/usr/bin/env bash
# Makes the key that signs the Flatpak, gives it to GitHub, and switches on the site that the Flatpak
# updates from. The owner runs this once:
#
#     nix run github:ladysharkyshark/curiosa#make-flatpak-key
#
# docs/releasing.md explains who can use the key then.
set -euo pipefail

repo=ladysharkyshark/curiosa
site=https://ladysharkyshark.github.io/curiosa/
folder=${1:-$HOME/curiosa-flatpak-key}
# Only we can read what this creates.
umask 077

if ! gh auth status --hostname github.com >/dev/null 2>&1; then
    echo "Log in to GitHub first: nix shell nixpkgs#gh --command gh auth login" >&2
    exit 1
fi
if [[ -e $folder ]]; then
    echo "$folder exists already. Is there a key in it? This script never replaces one." >&2
    exit 1
fi

# With another key, installed Flatpaks refuse to update.
secrets=$(gh api "repos/$repo/environments/flatpak/secrets" --jq '.secrets[].name' 2>/dev/null || true)
if [[ $secrets == *FLATPAK_KEY* ]]; then
    echo "GitHub has a key already. A new one would break updates for everyone who has the Flatpak." >&2
    exit 1
fi

echo "Switching on GitHub Pages..."
if ! pages=$(gh api "repos/$repo/pages" --jq '.build_type + " " + .html_url' 2>/dev/null); then
    pages=$(gh api -X POST "repos/$repo/pages" -f build_type=workflow --jq '.build_type + " " + .html_url')
fi
# Installed Flatpaks ask at this address forever, so it has to be right from the start.
if [[ $pages != "workflow $site" ]]; then
    echo "GitHub Pages should be built by GitHub Actions, at $site. But it is: $pages" >&2
    echo "Look at https://github.com/$repo/settings/pages" >&2
    exit 1
fi

echo "Only jobs on master get the key..."
gh api --silent -X PUT "repos/$repo/environments/flatpak" --input - <<'END'
{ "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
END
branches=$(gh api "repos/$repo/environments/flatpak/deployment-branch-policies" --jq '.branch_policies[].name')
if [[ -z $branches ]]; then
    gh api --silent -X POST "repos/$repo/environments/flatpak/deployment-branch-policies" -f name=master
elif [[ $branches != master ]]; then
    echo "The environment \"flatpak\" on GitHub allows other branches than master: $branches" >&2
    exit 1
fi

echo "Making the key..."
mkdir "$folder"
# Not our own keyring. In memory, if there is such a place.
GNUPGHOME=$(mktemp -d -p "${XDG_RUNTIME_DIR:-/tmp}")
export GNUPGHOME
trap 'gpgconf --kill all || true; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --passphrase '' --quick-generate-key "Curiosa Flatpak" rsa4096 sign never 2>/dev/null
fingerprint=$(gpg --batch --list-secret-keys --with-colons | awk -F: '$1 == "fpr" { print $10; exit }')
key=$folder/curiosa-flatpak.asc
gpg --batch --armor --export-secret-keys "$fingerprint" >"$key"

echo "Giving it to GitHub..."
# Not in the environment, because .github/workflows/release.yml only signs if it is there.
gh variable set FLATPAK_FINGERPRINT --repo "$repo" --body "$fingerprint"
# At the end, because this script takes it as the sign that everything is there.
gh secret set FLATPAK_KEY --repo "$repo" --env flatpak <"$key"

cat <<END

Done. Put this file into your password manager, and then delete the folder:

    $key

It has no password, so whoever has it can sign updates. GitHub never shows it again, and without it nobody can
update the Flatpak if GitHub loses it.

The next release is the first one that updates itself. The key's fingerprint is public: $fingerprint
END
