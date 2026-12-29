//! Entry point for the `birdproc-app` GPUI desktop application.

#![forbid(unsafe_code)]
#![allow(unreachable_pub)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod app;
#[allow(dead_code)]
mod form;
#[allow(dead_code)]
mod inputs;
#[allow(dead_code)]
mod jobs;
#[allow(dead_code)]
mod preview;
#[allow(dead_code)]
mod queue;
mod theme;
mod views;

use gpui::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crate::app::BirdApp;
use crate::theme::{WINDOW_HEIGHT, WINDOW_TITLE, WINDOW_WIDTH};

fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, |_window, cx| cx.new(|_cx| BirdApp::new()))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}
