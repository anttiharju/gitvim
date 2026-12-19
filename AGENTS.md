- Run shell commands from the Git repository root.
- If `nix` and `direnv` are available, activate the development environment with `direnv allow`.
- Before you finish, correct all errors from `lefthook run all`.
- If you need other Git checkouts, put them in `./.tmp/`.

Each nonhidden directory in `.release/` names a downstream repository under the same GitHub owner.
After publication, the release job dispatches `package.yml` with the package name, version, and CI image from the release plan.
The GitHub App needs Actions write access to both repositories.
Each workflow checks out `v<version>` and runs `.release/render.sh <repository> --output <absolute-path>` in the CI container.
