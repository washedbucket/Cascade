//! The desktop's commands on LwLaF: each module registers its commands with plain arguments (generated blocks
//! marked `lwlaf:begin`); the ones that need the app handle, managed state or the raw request come in `host.rs`.

pub fn register(builder: lwlaf::Builder) -> lwlaf::Builder {
    let builder = crate::audio::lwlaf_commands(builder);
    let builder = crate::components::lwlaf_commands(builder);
    let builder = crate::deeplink::lwlaf_commands(builder);
    let builder = crate::gallery::lwlaf_commands(builder);
    let builder = crate::images::lwlaf_commands(builder);
    let builder = crate::lwlaf_commands(builder);
    let builder = crate::memories::lwlaf_commands(builder);
    let builder = crate::meshes::lwlaf_commands(builder);
    #[cfg(mobile)]
    let builder = crate::mobile::lwlaf_commands(builder);
    let builder = crate::models::lwlaf_commands(builder);
    let builder = crate::settings::lwlaf_commands(builder);
    let builder = crate::speech::lwlaf_commands(builder);
    let builder = crate::terminal::lwlaf_commands(builder);
    let builder = crate::toolkit::lwlaf_commands(builder);
    let builder = crate::training::lwlaf_commands(builder);
    #[cfg(desktop)]
    let builder = crate::updates::lwlaf_commands(builder);
    let builder = crate::wallet::lwlaf_commands(builder);
    let builder = crate::web::lwlaf_commands(builder);

    crate::webext::lwlaf_commands(builder)
}
