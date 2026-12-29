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
mod mask_gen;
#[allow(dead_code)]
mod preview;
#[allow(dead_code)]
mod queue;
mod theme;
#[cfg(test)]
mod uat_tests;
mod views;

use std::sync::Arc;

use gpui::{AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crate::app::BirdApp;
use crate::jobs::{JobService, ProductionExecutor};
use crate::theme::{
    WINDOW_HEIGHT, WINDOW_MIN_HEIGHT, WINDOW_MIN_WIDTH, WINDOW_TITLE, WINDOW_WIDTH,
};

fn main() {
    let check_fonts = std::env::args().any(|a| a == "--check-fonts");

    gpui_platform::application().run(move |cx| {
        if check_fonts {
            let count = cx.text_system().all_font_names().len();
            let code = if count > 0 {
                let _ = std::io::Write::write_all(
                    &mut std::io::stdout(),
                    format!("fonts_loaded={count}\n").as_bytes(),
                );
                0
            } else {
                let _ = std::io::Write::write_all(
                    &mut std::io::stderr(),
                    b"error: 0 system fonts loaded (is gpui_platform `font-kit` enabled?)\n",
                );
                1
            };
            std::process::exit(code);
        }

        let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(WINDOW_MIN_WIDTH), px(WINDOW_MIN_HEIGHT))),
            titlebar: Some(TitlebarOptions {
                title: Some(WINDOW_TITLE.into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        cx.open_window(options, |_window, cx| {
            cx.new(|cx| {
                let mut app = BirdApp::new();
                let (service, rx) = JobService::start(Arc::new(ProductionExecutor));
                app.attach_job_service(service, rx, cx);
                BirdApp::refresh_models_status(cx);
                app
            })
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
