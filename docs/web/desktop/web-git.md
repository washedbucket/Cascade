# web/desktop/web-git.js

The Git app of the browser build. The Git app page asks for the commands `initial_repo`, `pick_folder`, `git_status`, `git_graph`, `git_show` and `git_diff`; this file answers them in the page, over a folder the visitor picks, with no server and no upload.

## The folder

`pick_folder` opens the folder with the File System Access API (`showDirectoryPicker`, read only) where the browser has it, and with a `webkitdirectory` file input everywhere else. Either way the files are kept as a map from path to a function that returns the `File`, so nothing is read until it is needed. Folders named `node_modules`, `target`, `dist`, `build`, `.venv` and `__pycache__` are left out, except inside `.git`. A folder without `.git/` is refused with a message.

## Reading the repository

- Objects: loose objects under `.git/objects/xx/` and objects in pack files (`.idx` version 2 with 64-bit offsets, `OFS_DELTA` and `REF_DELTA`). Data is inflated with `DecompressionStream`; the end of a packed object is the start of the next one in offset order, so trailing bytes never reach the inflater.
- References: `HEAD`, everything under `.git/refs/` and `packed-refs`. Annotated tags are followed to their commit.
- Index: versions 2, 3 and 4 (4 uses prefix-compressed paths).
- Ignore rules: the root `.gitignore` and `.git/info/exclude`, with `*`, `**`, `?`, a leading `/`, a trailing `/` and `!`.

## The commands

| Command | Result |
| --- | --- |
| `git_status` | branch, upstream from `.git/config`, and per file the staged letter (`A`, `M`, `D`), the working-tree letter, and whether it is untracked. A file whose size and modification second match the index is not hashed; any other is hashed with SHA-1 and compared. |
| `git_graph` | local, remote and tag tips, and up to `limit` commits (newest first) with id, parents, author, date and subject. |
| `git_show` | the files changed by a commit against its first parent, the added and removed line counts, and the patch text. |
| `git_diff` | the patch for one file, staged (HEAD against the index) or not (index against the working tree). |

Patches are unified diffs. The common start and end of the two files are cut off, the rest is compared with a longest-common-subsequence table (above four million cells the middle is shown as removed and added), and hunks carry three lines of context. A file with a zero byte in its first 8000 bytes is shown empty.

## What it does not do

`git_init`, `git_stage`, `git_unstage`, `git_commit` and `git_switch` write the repository through the File System Access API (Chrome and Edge; with the folder upload fallback the repository is read only). New objects are stored loose, the index is rewritten as version 2, and `core.autocrlf=true` turns CRLF into LF. A commit takes `user.name` and `user.email` from `.git/config` or asks once, and refuses a staged file that looks like it holds a private key or token unless secrets are allowed. Switching branches needs a clean working tree and will not overwrite an untracked file. Ahead and behind counts are always zero. Clone, fetch and push are not possible: git hosts do not send CORS headers.
