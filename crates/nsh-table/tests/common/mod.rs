//! Common desktop environment for retained-grid interaction tests.

use nsh_core::{
    Size,
    platform::{Environment, Idiom, Os},
    prelude::*,
};
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};

pub(crate) fn start<C: Component<Props = ()>>() -> Result<Headless, String> {
    let viewport = Size::new(px(640.0), px(420.0));
    let mut app = Headless::start(EngineConfig {
        viewport,
        environment: Environment {
            idiom: Idiom::Desktop,
            os: Os::MacOs,
            window: viewport,
            ..Environment::default()
        },
        ..EngineConfig::new(windowed_root::<C>())
    })
    .map_err(|e| e.to_string())?;
    app.first_render()?;
    Ok(app)
}
