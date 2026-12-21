//! This file is the entry point of the native front end when it runs in the browser. It exports one C function, `nrl_web_start`, that the page calls to start the interface. The function mounts the main view with the regular font face and the background colour.
//!
//!
//! - `nrl_web_start`: the exported start function. It calls `web::mount` from the `nrl` crate with the font, the preview state, the view function and the background colour.

use nrl::geometry::Color;
use nrl::platform::web;

#[unsafe(no_mangle)]
pub extern "C" fn nrl_web_start() {
    web::mount(
        crate::face(crate::W::Regular).clone(),
        crate::preview_state(),
        crate::view,
        None::<fn(&mut crate::State) -> bool>,
        Color::hex(crate::BG),
    );
}
