- Run shell commands from the Git repository root.
- If `nix` and `direnv` are available, activate the development environment with `direnv allow`.
- Before you finish, correct all errors from `lefthook run all`.
- If you need other Git checkouts, put them in `./.tmp/`.

Each nonhidden directory in `.release/` names a downstream repository under the same GitHub owner.
After publication, the release job uses a separate step for each downstream repository in `build.yml`.
Each step requests Actions write access to one downstream repository and dispatches `publish.yml`.
Both workflows accept the source repository name without the owner as `repository` and the release version as `version`.
The checkout and the GitHub CLI use an `anttiharju[bot]` token with Contents read access to the source repository.
Each workflow checks out `v<version>` and runs `.release/render.sh <downstream> --output <path>` in the CI container.
Relative output paths start at the root of the source repository.
`render.sh` gets the repository from `origin` and the commit from the tag.
