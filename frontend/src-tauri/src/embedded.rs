//! The desktop apps of the other repositories, run inside the Cascade window. Each is nested under its own prefix (`git/…`, `minis/…`, `scade/…`, `ide/…`, `studio/…`); their interfaces are copied to `dist/apps/<name>/` by `scripts/prepare-dist.mjs`. The same crates still build their standalone programs. Nrl and LwLaF are libraries, not apps, so they are not listed. `shutdown` stops MiniS stacks and closes Studio's scratch files.

pub fn mount(builder: lwlaf::Builder) -> lwlaf::Builder {
    builder
        .nest("git", git_app::mount)
        .nest("minis", minis_app::mount)
        .nest("scade", scade_app::mount)
        .nest("ide", cascade_ide::mount)
        .nest("studio", cascade_studio_app::mount)
}

pub fn shutdown() {
    minis_app::shutdown();
    cascade_studio_app::shutdown();
}
