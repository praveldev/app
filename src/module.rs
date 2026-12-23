//! The module that provides the emitter of events.

use std::sync::Arc;

use pravel::{Export, Module, ProviderCell, Result};

use crate::WindowEmitter;

/// Provides and exports [`WindowEmitter`]. Import it in each module that sends events; all of them get the same
/// emitter.
///
/// NestJS has no counterpart; it is a module of the kind `EventEmitterModule` is.
pub struct WindowModule {
    emitter: Arc<WindowEmitter>,
}

impl Module for WindowModule {
    type Imports = ();

    /// Creates the emitter, unless a test replaced it (AP-R20). Never fails by itself.
    async fn create((): ()) -> Result<Self> {
        let emitter = ProviderCell::<WindowEmitter>::new()
            .get_or_init(async { Ok(Arc::new(WindowEmitter::current())) })
            .await?;
        Ok(Self { emitter })
    }
}

impl Export<WindowEmitter> for WindowModule {
    /// Returns the emitter, the same one for every importer.
    fn export(&self) -> Arc<WindowEmitter> {
        self.emitter.clone()
    }
}
