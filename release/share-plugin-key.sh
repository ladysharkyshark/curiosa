#!/usr/bin/env bash
# Lets GitHub sign and publish our plugins, and switches that on. The owner runs this once, on the
# computer with the key:
#
#     nix run github:ladysharkyshark/curiosa#share-plugin-key
#
# docs/plugin-repos.md explains who can use the key then, and how to switch it off again.
set -euo pipefail

repo=ladysharkyshark/curiosa
plugins=ladysharkyshark/curiosa-plugins
key=${1:-$HOME/.minisign/curiosa-plugins.key}
title="GitHub Actions of $repo"
# The flake says where this file is.
public=$(sed -n 's/^pub const OWN_KEY: &str = "\(.*\)";$/\1/p' "$CURIOSA_REPO_RS")
# Only we can read what this creates.
umask 077

if ! gh auth status --hostname github.com >/dev/null 2>&1; then
    echo "Log in to GitHub first: nix shell nixpkgs#gh --command gh auth login" >&2
    exit 1
fi
if [[ ! -f $key ]]; then
    echo "There is no key at $key. If it is somewhere else, add its path to this command." >&2
    exit 1
fi

# In memory, if there is such a place. The copies have no password.
work=$(mktemp -d -p "${XDG_RUNTIME_DIR:-/tmp}")
trap 'rm -rf "$work"' EXIT
cp "$key" "$work/key"
chmod 600 "$work/key"
echo "GitHub gets a copy of the key without its password. Your own file stays as it is."
minisign -C -W -s "$work/key"
echo test >"$work/test"
minisign -S -W -s "$work/key" -x "$work/test.minisig" -m "$work/test" >/dev/null
if ! minisign -V -q -P "$public" -x "$work/test.minisig" -m "$work/test"; then
    echo "This isn't the key that the app expects, so nothing was changed on GitHub." >&2
    exit 1
fi

echo "Only jobs on master get the key..."
gh api --silent -X PUT "repos/$repo/environments/plugins" --input - <<'END'
{ "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true } }
END
branches=$(gh api "repos/$repo/environments/plugins/deployment-branch-policies" --jq '.branch_policies[].name')
if [[ -z $branches ]]; then
    gh api --silent -X POST "repos/$repo/environments/plugins/deployment-branch-policies" -f name=master
elif [[ $branches != master ]]; then
    echo "The environment \"plugins\" on GitHub allows other branches than master: $branches" >&2
    exit 1
fi

echo "Letting them push to $plugins, and to nothing else..."
ssh-keygen -q -t ed25519 -N "" -C "$title" -f "$work/deploy"
# From an earlier try.
old=$(gh api "repos/$plugins/keys" --jq ".[] | select(.title == \"$title\").id")
for id in $old; do
    gh api --silent -X DELETE "repos/$plugins/keys/$id"
done
gh api --silent -X POST "repos/$plugins/keys" -f title="$title" -f key="$(cat "$work/deploy.pub")" -F read_only=false
gh secret set PLUGINS_DEPLOY_KEY --repo "$repo" --env plugins <"$work/deploy"

echo "Giving them the key, and switching it on..."
gh secret set PLUGIN_KEY --repo "$repo" --env plugins <"$work/key"
# At the end, because .github/workflows/plugins.yml does nothing without it.
gh variable set PUBLISH_PLUGINS --repo "$repo" --body true

cat <<END

Done. The next push to master that passes CI publishes every plugin that has a new version:

    https://github.com/$repo/actions/workflows/plugins.yml

Keep your own copy of the key and its password. GitHub never shows them again. To switch it off:

    gh variable delete PUBLISH_PLUGINS --repo $repo
END
