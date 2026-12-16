//! Whether there is a network (`useNetworkConnectivity.ts`), as the system tells it.

use gpui_kit::Context;
use nemora_app::net::{OnlineWatch, is_connected_to_internet};

/// Whoever says it observes the entity.
pub struct Network {
    is_online: bool,
    _watch: Option<OnlineWatch>,
}

impl Network {
    /// A window that only shows a profile, or is not to ask the internet anything, does not watch the
    /// network, which counts as there.
    pub fn new(is_asked: bool, cx: &mut Context<Self>) -> Self {
        if !is_asked {
            return Self { is_online: true, _watch: None };
        }
        let (wake, changed) = async_channel::bounded(1);
        let watch = OnlineWatch::start(move || {
            let _ = wake.try_send(());
        });
        cx.spawn(async move |network, cx| {
            while changed.recv().await.is_ok() {
                let is_online = is_connected_to_internet();
                let kept = network.update(cx, |network, cx| {
                    if std::mem::replace(&mut network.is_online, is_online) != is_online {
                        cx.notify();
                    }
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self { is_online: is_connected_to_internet(), _watch: watch }
    }

    pub fn is_online(&self) -> bool {
        self.is_online
    }
}
