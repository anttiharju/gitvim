# gitvim

I like Vim, but sometimes it takes tens of seconds to start.
I want the same keys without the wait.

`gitvim` is a Vim-style terminal editor for Git commit messages and interactive rebases.
It runs as a single Rust binary and needs no Vim installation or configuration file.
The Nix package provides `gitvim` and `vim`. Both commands start gitvim.

`-V` and `--version` show the version and UTC build time. The NUR package uses the source commit time instead.

```sh
git config --global core.editor gitvim
git config --global sequence.editor gitvim
```

The editor starts in Normal mode and shows line numbers.
For commit messages, it wraps typed text at 72 columns.

- `i` enters Insert mode.
- `Esc` returns to Normal mode.
- `:wq` saves the file and exits.
- `:q!` discards unsaved changes and reports success to Git.
- `:cq` exits with an error so that Git stops the operation.
