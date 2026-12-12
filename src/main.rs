#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod serial;
mod settings;
mod util;

use gpui::{
    point, px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions,
};
use gpui_component::{Root, Theme, ThemeMode};
use gpui_component_assets::Assets;

use app::{APP_WINDOW_TITLE, ChuanrApp};

fn apply_chuanr_theme(cx: &mut App) {
    use gpui::rgb;

    Theme::change(ThemeMode::Light, None, cx);
    let theme = Theme::global_mut(cx);
    theme.colors.background = rgb(0xf3f3f3).into();
    theme.colors.secondary = rgb(0xffffff).into();
    theme.colors.list = rgb(0xffffff).into();
    theme.colors.input = rgb(0xc8c8c8).into();
    theme.colors.border = rgb(0xe1e1e1).into();
    theme.colors.primary = rgb(0x0f6cbd).into();
    theme.colors.primary_hover = rgb(0x115ea3).into();
    theme.colors.primary_active = rgb(0x0c5199).into();
    theme.colors.primary_foreground = rgb(0xffffff).into();
    theme.colors.accent = rgb(0xebf3fc).into();
    theme.colors.muted = rgb(0xf9f9f9).into();
    // Lighter than label text (0x605e5c); used for input placeholders.
    theme.colors.muted_foreground = rgb(0xa19f9d).into();
    theme.colors.foreground = rgb(0x1f1f1f).into();
}

fn main() {
    Application::new()
        .with_assets(Assets)
        .run(|cx| {
            gpui_component::init(cx);
            apply_chuanr_theme(cx);

            cx.spawn(async move |cx| {
                cx.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds {
                            origin: point(px(100.), px(100.)),
                            size: size(px(1180.), px(740.)),
                        })),
                        titlebar: Some(TitlebarOptions {
                            title: Some(APP_WINDOW_TITLE.into()),
                            ..Default::default()
                        }),
                        // Used by some desktop environments to group windows;
                        // Windows loads the embedded resource icon for taskbar.
                        app_id: Some("chuanr".into()),
                        ..Default::default()
                    },
                    |window, cx| {
                        let view = cx.new(|cx| ChuanrApp::new(window, cx));
                        cx.new(|cx| Root::new(view, window, cx))
                    },
                )?;

                Ok::<_, anyhow::Error>(())
            })
            .detach();
        });
}