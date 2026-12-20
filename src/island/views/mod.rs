//! Drawing the island's content, one module per feature. The building
//! blocks they share live in the parent module.

use gpui::{AnyElement, Context};

use super::{Island, View};

mod compact;
mod media;
mod menu;
mod notifications;
mod panel;
mod power;
mod privacy;
mod sinks;
mod timer;
mod tray;

impl Island {
    pub(super) fn content(&self, cx: &Context<Self>) -> AnyElement {
        match self.shown {
            View::Info => self.info_view(),
            View::Volume | View::Brightness => self.meter_view(),
            View::Label => self.label_view(),
            View::Toast => self.toast_view(cx),
            View::Panel => self.panel_view(cx),
            View::Menu => self.menu_view(cx),
            View::TimerDone => self.timer_done_view(cx),
        }
    }
}
