#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// --- Módulos del navegador ---

mod adblock_engine;
mod addons;
mod bookmarks;
mod browser;
mod display_audit;
mod downloads;
mod ipc;
mod mcp;
mod passwords;
mod permissions;
mod search;
mod security;
mod settings;
mod shortcuts;
mod single_instance;
mod storage;
mod tabs;
mod updater;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
#[cfg(target_os = "windows")]
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::WindowBuilder;

use crate::browser::{BrowserApp, FlowAction};
use crate::ipc::AppEvent;

// --- Punto de entrada ---

fn show_startup_error(message: &str) {
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("NavIto — Error de inicio")
        .set_description(message)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

fn main() {
    if std::env::args().skip(1).any(|arg| arg == "--mcp") {
        mcp::run_stdio_bridge();
        return;
    }

    updater::cleanup_old_binary();

    let post_update_wait = std::env::args()
        .skip(1)
        .any(|arg| arg == updater::POST_UPDATE_WAIT_ARG);
    if post_update_wait {
        single_instance::wait_for_previous_instance_exit(std::time::Duration::from_secs(5));
    }

    let launch_url = single_instance::extract_launch_url_from_args();
    if !post_update_wait
        && matches!(
            single_instance::check_or_forward(launch_url.as_deref()),
            single_instance::SingleInstanceOutcome::Forwarded
        )
    {
        return;
    }

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    single_instance::start_listener(proxy.clone());

    #[allow(unused_mut)]
    let mut window_builder = WindowBuilder::new()
        .with_title("NavIto")
        .with_decorations(false)
        .with_transparent(true)
        .with_window_icon(browser::load_window_icon())
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0));

    #[cfg(target_os = "windows")]
    {
        window_builder = window_builder.with_taskbar_icon(browser::load_window_icon());
    }

    let window = match window_builder.build(&event_loop) {
        Ok(window) => window,
        Err(err) => {
            show_startup_error(&format!("No se pudo crear la ventana principal:\n{err}"));
            return;
        }
    };

    let mut app = match BrowserApp::new(window, proxy) {
        Ok(app) => app,
        Err(err) => {
            show_startup_error(&format!(
                "No se pudo inicializar NavIto:\n{err}\n\nVerifica que Microsoft Edge WebView2 Runtime esté instalado."
            ));
            return;
        }
    };
    if let Some(url) = launch_url {
        app.open_external_url(Some(url));
    }

    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app.handle_close_requested(window_id) {
                    app.save_session();
                    app.mark_clean_exit();
                    *control_flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Resized(size),
                ..
            } => {
                app.handle_resize(window_id, size);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::ScaleFactorChanged { new_inner_size, .. },
                ..
            } => {
                app.handle_scale_factor_changed(window_id, *new_inner_size);
            }
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Moved(_),
                ..
            } => {
                app.handle_moved(window_id);
            }
            Event::UserEvent(app_event) => {
                if matches!(app.handle_event(app_event, target), FlowAction::Exit) {
                    app.mark_clean_exit();
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}
