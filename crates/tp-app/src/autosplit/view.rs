//! Pasek podglądu auto-podziału: parametry, podsumowanie zmian, „Zastosuj” i „Anuluj”.
//! Widget niczego nie zapisuje – zwraca [`SplitEvent`]y.

use eframe::egui::{self, RichText, Ui};
use tp_core::parts::{MIN_GAP_RANGE_SECS, MIN_PART_RANGE_SECS};
use tp_core::PartParams;
use tp_i18n::I18n;

use super::SplitPreview;

/// Wynik interakcji z paskiem podglądu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitEvent {
    /// Nowe parametry – podgląd liczy się od nowa (bez zapisu).
    SetParams(PartParams),
    Apply,
    Cancel,
}

pub struct SplitBar<'a> {
    pub preview: &'a SplitPreview,
    pub i18n: &'a I18n,
}

impl SplitBar<'_> {
    pub fn show(&self, ui: &mut Ui) -> Vec<SplitEvent> {
        let mut events = Vec::new();
        let plan = &self.preview.plan;
        let i18n = self.i18n;
        let sep = i18n.language().decimal_separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(i18n.tr("split-title")).strong());
            let mut p = self.preview.params;
            let mut changed = false;
            ui.label(i18n.tr("split-gap"));
            changed |= ui
                .add(seconds_drag(&mut p.min_gap_secs, MIN_GAP_RANGE_SECS, sep))
                .on_hover_text(i18n.tr("split-gap-tip"))
                .changed();
            ui.label(i18n.tr("split-min-part"));
            changed |= ui
                .add(seconds_drag(&mut p.min_part_secs, MIN_PART_RANGE_SECS, sep))
                .on_hover_text(i18n.tr("split-min-part-tip"))
                .changed();
            if changed {
                events.push(SplitEvent::SetParams(p));
            }
            ui.separator();
            if plan.parts.is_empty() {
                ui.label(i18n.tr("split-none"));
            } else {
                ui.label(i18n.tr_args(
                    "split-summary",
                    &[
                        ("parts", (plan.parts.len() as i64).into()),
                        ("added", (plan.added() as i64).into()),
                        ("moved", (plan.updated() as i64).into()),
                        ("removed", (plan.removed.len() as i64).into()),
                    ],
                ));
                if plan.user_markers > 0 {
                    ui.label(
                        RichText::new(i18n.tr_args(
                            "split-user-markers",
                            &[("count", (plan.user_markers as i64).into())],
                        ))
                        .weak(),
                    );
                }
                if !plan.has_changes() {
                    ui.label(RichText::new(i18n.tr("split-up-to-date")).weak());
                }
            }
            ui.separator();
            let apply = ui
                .add_enabled(
                    plan.has_changes(),
                    egui::Button::new(i18n.tr("split-apply")),
                )
                .on_hover_text(i18n.tr("split-apply-tip"))
                .on_disabled_hover_text(i18n.tr("split-apply-tip"));
            if apply.clicked() {
                events.push(SplitEvent::Apply);
            }
            if ui.button(i18n.tr("split-cancel")).clicked() {
                events.push(SplitEvent::Cancel);
            }
        });
        events
    }
}

/// Pole liczby sekund z separatorem dziesiętnym języka („2,0 s”).
fn seconds_drag(
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    sep: char,
) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .range(range)
        .speed(0.05)
        .custom_formatter(move |v, _| format!("{v:.1}").replace('.', &sep.to_string()))
        .custom_parser(|text| text.trim().replace(',', ".").parse::<f64>().ok())
        .suffix(" s")
}
