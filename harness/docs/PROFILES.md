# Profiles: change the apps without rebuilding them

A profile works like an archiso profile: a folder of files that customises an installed Cascade. A new release keeps
using the same folder, so a customisation is made once instead of once per build.

Cascade reads, in this order (the first file found wins):

1. the folder in `CASCADE_PROFILE`,
2. `profile/` next to the executable (good for the portable .exe),
3. `profile/` in Cascade's data folder (`cascade profile init` creates it).

| Path | What it does |
| --- | --- |
| `ui/desktop/…`, `ui/studio/…` | Replaces the bundled interface file at the same path (`index.html`, `styles.css`, `bridge.js`, `js/photo/photo.js`…). |
| `mods/desktop/*.js|*.css`, `mods/studio/*.js|*.css` | Loaded after the bundled interface on every page, in name order. |
| `profile.toml` | `name`, `version`, `[features]` defaults by feature id, `[prompt] system` and `[prompt.modes]`. |
| `prompts/system.md` | Joins every system prompt (instead of `[prompt] system`). |
| `stock/` | A reference copy of the bundled interface; copy only the files you change into `ui/`. |

Restart the app after a change. Delete the folder to return to the stock app. Pages served from a profile keep the
app's content security policy, so scripts must be files (no inline `<script>` blocks).

```sh
cascade profile init                     # create the folder with a sample profile.toml
cascade profile export frontend/dist --app desktop  # refresh stock/desktop from an interface folder
cascade profile features                 # the ids [features] accepts
cascade profile show                     # what the active profile changes
```

Each Windows release also ships `Cascade-profile-kit.zip`, a ready profile folder with both apps' stock interfaces.
