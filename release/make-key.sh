#!/usr/bin/env bash
# Makes the key that signs the Android app, and gives it to GitHub. The owner runs this once:
#
#     nix run github:ladysharkyshark/curiosa#make-release-key
#
# docs/releasing.md explains who can use the key then.
set -euo pipefail

repo=ladysharkyshark/curiosa
folder=${1:-$HOME/curiosa-release-key}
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

# With another key, phones refuse to update the app that they have.
secrets=$(gh api "repos/$repo/environments/release/secrets" --jq '.secrets[].name' 2>/dev/null || true)
if [[ $secrets == *SIGNING_KEY* ]]; then
    echo "GitHub has a key already. A new one would break updates for everyone who has the app." >&2
    exit 1
fi

echo "Only jobs on master get the key..."
gh api --silent -X PUT "repos/$repo/environments/release" --input - <<'END'
{ "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
END
branches=$(gh api "repos/$repo/environments/release/deployment-branch-policies" --jq '.branch_policies[].name')
if [[ -z $branches ]]; then
    gh api --silent -X POST "repos/$repo/environments/release/deployment-branch-policies" -f name=master
elif [[ $branches != master ]]; then
    echo "The environment \"release\" on GitHub allows other branches than master: $branches" >&2
    exit 1
fi

echo "Making the key..."
mkdir "$folder"
key=$folder/curiosa-release.p12
KEY_PASSWORD=$(head -c 32 /dev/urandom | base64 | tr -d '+/=\n')
export KEY_PASSWORD
printf '%s\n' "$KEY_PASSWORD" >"$folder/password.txt"
# Through the environment, because everyone on this computer can see the arguments of a program.
keytool -genkeypair -keystore "$key" -storetype PKCS12 -storepass:env KEY_PASSWORD \
    -alias curiosa -dname CN=Curiosa -keyalg RSA -keysize 4096 -validity 36500 2>/dev/null
certificate=$(keytool -exportcert -keystore "$key" -storepass:env KEY_PASSWORD -alias curiosa 2>/dev/null |
    sha256sum | cut -d ' ' -f 1)

echo "Giving it to GitHub..."
printf %s "$KEY_PASSWORD" | gh secret set SIGNING_KEY_PASSWORD --repo "$repo" --env release
gh variable set CERTIFICATE --repo "$repo" --env release --body "$certificate"
# At the end, because this script takes it as the sign that everything is there.
base64 -w0 "$key" | gh secret set SIGNING_KEY --repo "$repo" --env release

cat <<END

Done. Put both files from $folder into your password manager, and then delete the folder:

    curiosa-release.p12   the key
    password.txt          its password

GitHub never shows them again, and without them nobody can update the app if GitHub loses them.

The certificate's fingerprint is public: $certificate
END
