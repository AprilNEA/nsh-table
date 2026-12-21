#!/usr/bin/env bash
# Print one of: workspace, adapter, complete. Never publish from this script.
set -euo pipefail

metadata=$(cargo metadata --locked --no-deps --format-version 1)
version=$(jq -er '.packages[] | select(.name == "nsh-table-core") | .version' <<<"$metadata")
if ! jq -e --arg v "$version" '
  (.packages | map(.name) | sort == ["nsh-table", "nsh-table-core"]) and
  all(.packages[]; .version == $v and (.publish == null or (.publish | index("crates-io") != null))) and
  any(.packages[]; .name == "nsh-table" and
    any(.dependencies[]; .name == "nsh-table-core" and .kind == null and .req == ("^" + $v)))
' <<<"$metadata" >/dev/null; then
  echo 'Expected the two publishable crates and the core dependency at the same version.' >&2
  exit 1
fi

# Without a tag, run the full local/Actions rehearsal without querying crate owners.
if [[ $# == 0 ]]; then
  echo workspace
  exit 0
fi
if [[ $# != 1 || $1 != "v$version" ]]; then
  echo "Release tag must be v$version." >&2
  exit 1
fi
if ! git merge-base --is-ancestor HEAD refs/remotes/origin/master; then
  echo 'The tagged commit must be on master.' >&2
  exit 1
fi

# A previous upload may have succeeded even if Cargo timed out waiting for the index.
# Require an existing, bootstrapped crate. Never treat a registry error as absence.
published() {
  curl --fail --silent --show-error --retry 3 --max-time 30 \
    --user-agent 'nsh-table (https://github.com/AprilNEA/nsh-table)' \
    "https://crates.io/api/v1/crates/$1" |
    jq -er --arg version "$version" --arg name "$1" '
      if .crate.id != $name or (.versions | type) != "array" then error("Invalid crate response")
      elif any(.versions[]; .num == $version and .yanked) then error("Version is yanked")
      elif any(.versions[]; .num == $version) then "yes" else "no" end'
}
core=$(published nsh-table-core)
adapter=$(published nsh-table)
case "$core:$adapter" in
  no:no)   echo workspace ;;
  yes:no)  echo adapter ;;
  yes:yes) echo complete ;;
  *) echo 'Unexpected registry state: check the two versions before retrying.' >&2; exit 1 ;;
esac
