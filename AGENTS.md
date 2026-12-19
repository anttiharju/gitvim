- Run shell commands from the Git repository root.
- If `nix` and `direnv` are available, activate the development environment with `direnv allow`.
- Before you finish, correct all errors from `lefthook run all`.
- If you need other Git checkouts, put them in `./.tmp/`.

Each nonhidden directory in `.release/` names a downstream repository under the same GitHub owner.
After publication, the release job uses a separate step for each downstream repository in `build.yml`.
Each step requests Actions write access to one repository and dispatches `package.yml` with the package name and version.
Each workflow checks out `v<version>` and runs `.release/render.sh <repository> --output <absolute-path>` in the CI container.
`render.sh` gets the repository from `origin` and the commit from the tag.
For older tags, the receivers omit `GITHUB_REPOSITORY` and `GITHUB_SHA` from the environment of `render.sh` only.
