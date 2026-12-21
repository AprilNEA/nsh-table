# Releasing nsh-table

Both crates share one version. Cargo publishes `nsh-table-core` before `nsh-table`. Use the current stable Rust toolchain and a clean checkout of `master`.

## Rehearse without publishing

In GitHub Actions, choose **Release → Run workflow** on `master`. A manual run only runs CI and builds the packages. It cannot request a publishing token, even when run against a tag.

To check locally:

```sh
bash scripts/check-release.sh
cargo publish --registry crates-io --workspace --locked --dry-run
```

## First release only

[crates.io requires an initial publish](https://crates.io/docs/trusted-publishing) before it can trust a workflow. After reviewing both archives and approving the release, authenticate **locally** with `cargo login` using a short-lived token with permission to publish new crates. From the reviewed commit, run `cargo publish --registry crates-io --workspace --locked`. Revoke the bootstrap token and run `cargo logout` if you used a temporary Cargo login. Do not store this token in GitHub.

In **Settings → Trusted Publishing** on crates.io, add a GitHub publisher separately for **each** crate, with the same values:

| Field | Value |
| --- | --- |
| Repository owner | `AprilNEA` |
| Repository name | `nsh-table` |
| Workflow filename | `release.yml` |
| Environment | `crates-io` |

The GitHub environment must accept only tags matching `v*.*.*` and require approval by `AprilNEA`. Keep the environment name in both trust policies. The workflow does not fall back to a stored token.

## Subsequent releases

1. Update `workspace.package.version` and `workspace.dependencies.nsh-table-core.version` together in `Cargo.toml`. Refresh `Cargo.lock`, commit to `master`, and run the rehearsal.
2. Create and push a new `vX.Y.Z` tag matching the reviewed version on `master`. A branch push does not release anything.
3. Review the tag, SHA, and package plan in **Actions → Release** before approving the `crates-io` deployment. Only that job exchanges GitHub's OIDC identity for a short-lived token. The build runs separately, without publishing permissions.

If a run is interrupted, check crates.io first. Once the index has caught up, use **Re-run all jobs** on the original tag so the preflight runs again. It publishes both missing packages, only the adapter if the core already exists, or nothing if both versions exist. A failed registry lookup, a yanked version, or an adapter without its matching core stops the release. Never move a published tag or reuse a published version.
