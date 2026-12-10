//! Rysowanie banera aktualizacji (PLAN.md §5: pasek u góry okna z „×”), wiersza
//! w nagłówku „Lekcji” i okna potwierdzenia powrotu. Widgety niczego nie zmieniają –
//! zwracają [`BannerEvent`].

use eframe::egui::{self, RichText};
use tp_i18n::I18n;
use tp_launcher::AppVersion;

use super::banner::{Banner, BannerId, Stage};
use crate::controls::icons::Icon;

/// Akcja wybrana na banerze.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BannerEvent {
    Dismiss(BannerId),
    /// „Wróć do poprzedniej wersji” (potwierdzenie w osobnym oknie).
    RollBack,
    /// „Zainstaluj” (tryb „pinned”).
    Install,
    /// „Uruchom ponownie teraz”.
    Restart,
}

/// Tekst wiersza banera w bieżącym języku.
pub fn banner_text(banner: &Banner, i18n: &I18n) -> String {
    let ver = |v: &AppVersion| v.to_string();
    match banner {
        Banner::Fallback { from, to, folder } => match folder {
            Some(folder) => i18n.tr_args(
                "upd-fallback-restored",
                &[
                    ("from", ver(from).into()),
                    ("to", ver(to).into()),
                    ("folder", folder.clone().into()),
                ],
            ),
            None => i18n.tr_args(
                "upd-fallback",
                &[("from", ver(from).into()), ("to", ver(to).into())],
            ),
        },
        Banner::Restored { folder } => {
            i18n.tr_args("upd-restored", &[("folder", folder.clone().into())])
        }
        Banner::Updated { version, .. } => {
            i18n.tr_args("upd-updated", &[("version", ver(version).into())])
        }
        Banner::Available {
            version,
            failed_before,
            by_admin,
        } => i18n.tr_args(
            if *by_admin {
                "upd-available-admin"
            } else if *failed_before {
                "upd-available-failed"
            } else {
                "upd-available"
            },
            &[("version", ver(version).into())],
        ),
        Banner::Progress { version, stage, .. } => i18n.tr_args(
            match stage {
                Stage::Downloading => "upd-downloading",
                Stage::Verifying => "upd-verifying",
                Stage::Installing => "upd-installing",
            },
            &[("version", ver(version).into())],
        ),
        Banner::Installed { version } => {
            i18n.tr_args("upd-installed", &[("version", ver(version).into())])
        }
        Banner::Error { key } | Banner::Notice { key } => i18n.tr(key),
    }
}

/// Wiersze banera (układy Klasyczny i Studio). Pusty baner nic nie rysuje.
pub fn show_banners(ui: &mut egui::Ui, banners: &[Banner], i18n: &I18n) -> Vec<BannerEvent> {
    let mut events = Vec::new();
    for banner in banners {
        ui.horizontal_wrapped(|ui| {
            if let Some(e) = banner_row(ui, banner, i18n, false) {
                events.push(e);
            }
        });
    }
    events
}

/// Jeden komunikat w nagłówku „Lekcji” (mniejszy tekst, bez paska postępu).
pub fn show_lesson_banner(ui: &mut egui::Ui, banner: &Banner, i18n: &I18n) -> Option<BannerEvent> {
    banner_row(ui, banner, i18n, true)
}

fn banner_row(
    ui: &mut egui::Ui,
    banner: &Banner,
    i18n: &I18n,
    compact: bool,
) -> Option<BannerEvent> {
    let mut event = None;
    let mut text = RichText::new(banner_text(banner, i18n));
    if compact {
        text = text.small();
    }
    if matches!(banner, Banner::Error { .. }) {
        text = text.color(ui.visuals().error_fg_color);
    } else if matches!(banner, Banner::Fallback { .. }) {
        text = text.color(ui.visuals().warn_fg_color);
    }
    ui.label(text);
    let button = |ui: &mut egui::Ui, key: &str| {
        if compact {
            ui.small_button(i18n.tr(key))
        } else {
            ui.button(i18n.tr(key))
        }
    };
    match banner {
        Banner::Updated {
            previous,
            can_roll_back: true,
            ..
        } => {
            if button(ui, "upd-roll-back")
                .on_hover_text(i18n.tr_args(
                    "upd-roll-back-tip",
                    &[("version", previous.to_string().into())],
                ))
                .clicked()
            {
                event = Some(BannerEvent::RollBack);
            }
        }
        // Aktualizacje wyłączone przez administratora – zwykły użytkownik nie instaluje.
        Banner::Available {
            by_admin: false, ..
        } => {
            if button(ui, "upd-install").clicked() {
                event = Some(BannerEvent::Install);
            }
        }
        Banner::Installed { .. } => {
            if button(ui, "upd-restart").clicked() {
                event = Some(BannerEvent::Restart);
            }
        }
        Banner::Progress { fraction, .. } if !compact => {
            let bar = match fraction {
                Some(f) => egui::ProgressBar::new(*f).show_percentage(),
                None => egui::ProgressBar::new(0.0).animate(true),
            };
            ui.add(bar.desired_width(160.0));
        }
        _ => {}
    }
    if banner.dismissible() {
        let size = if compact { 12.0 } else { 14.0 };
        if ui
            .add(egui::Button::image(Icon::Close.image(size)).frame(false))
            .on_hover_text(i18n.tr("upd-dismiss"))
            .clicked()
        {
            event = Some(BannerEvent::Dismiss(banner.id()));
        }
    }
    event
}

/// Okno potwierdzenia powrotu do `target`. `Some(true)` – potwierdzone,
/// `Some(false)` – anulowane (też Esc), `None` – czeka.
pub fn show_confirm(ctx: &egui::Context, target: &AppVersion, i18n: &I18n) -> Option<bool> {
    let mut result = None;
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return Some(false);
    }
    egui::Window::new(i18n.tr("upd-confirm-title"))
        .id(egui::Id::unique("tp-update-confirm"))
        .collapsible(false)
        .resizable(false)
        .max_width((ctx.content_rect().width() - 48.0).clamp(200.0, 420.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(i18n.tr_args(
                "upd-confirm-text",
                &[("version", target.to_string().into())],
            ));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n.tr("upd-confirm-ok")).clicked() {
                    result = Some(true);
                }
                if ui.button(i18n.tr("upd-confirm-cancel")).clicked() {
                    result = Some(false);
                }
            });
        });
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_i18n::Language;

    fn v(s: &str) -> AppVersion {
        s.parse().unwrap()
    }

    #[test]
    fn teksty_banera_z_wersjami() {
        let i18n = I18n::new(Language::Pl);
        let t = banner_text(
            &Banner::Updated {
                version: v("1.3.0"),
                previous: v("1.2.0"),
                can_roll_back: true,
            },
            &i18n,
        );
        assert!(t.contains("1.3.0"), "{t}");
        let t = banner_text(
            &Banner::Fallback {
                from: v("1.3.0"),
                to: v("1.2.0"),
                folder: Some("rolled-back-x".into()),
            },
            &i18n,
        );
        assert!(t.contains("1.3.0") && t.contains("1.2.0") && t.contains("rolled-back-x"));
        let en = I18n::new(Language::En);
        let t = banner_text(
            &Banner::Available {
                version: v("2.0.0"),
                failed_before: false,
                by_admin: false,
            },
            &en,
        );
        assert!(t.contains("2.0.0") && !t.contains("upd-"), "{t}");
        for lang in [Language::Pl, Language::En, Language::De] {
            let t = banner_text(
                &Banner::Available {
                    version: v("2.0.0"),
                    failed_before: false,
                    by_admin: true,
                },
                &I18n::new(lang),
            );
            assert!(t.contains("2.0.0") && !t.contains("upd-"), "{t}");
        }
    }
}
