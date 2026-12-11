use chrono::{Datelike, Local, Months, NaiveDate};
use egui::{Align, Align2, Color32, Frame, Id, Key, Layout, Sense, Stroke, Ui, vec2};

use super::HomeState;
use crate::{
    i18n::t,
    icons::Icon,
    quick_help::Hint,
    song_report::{Range, date},
    studio::{LINE, PANEL, TEXT},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Preset {
    ThisMonth,
    LastMonth,
    ThreeMonths,
    Custom,
}

pub struct SongReportSheet {
    today: NaiveDate,
    first: NaiveDate,
    preset: Preset,
    from: String,
    to: String,
}

impl Default for SongReportSheet {
    fn default() -> Self {
        let today = Local::now().date_naive();
        let first = today.with_day(1).unwrap_or(today);
        Self { today, first, preset: Preset::ThisMonth, from: first.to_string(), to: today.to_string() }
    }
}

impl SongReportSheet {
    /// The sheet on Custom range, with these dates typed.
    #[cfg(test)]
    pub fn custom(from: &str, to: &str) -> Self {
        Self { preset: Preset::Custom, from: from.to_owned(), to: to.to_owned(), ..Self::default() }
    }

    fn range(&self) -> Option<Range> {
        let (from, to) = match self.preset {
            Preset::ThisMonth => (self.first, self.today),
            Preset::LastMonth => (self.first.checked_sub_months(Months::new(1))?, self.first.pred_opt()?),
            Preset::ThreeMonths => (self.today.checked_sub_months(Months::new(3))?, self.today),
            Preset::Custom => (date(self.from.trim())?, date(self.to.trim())?),
        };
        Range::new(Some(from), Some(to))
    }
}

fn sheet_frame() -> Frame {
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(14.0).inner_margin(egui::Margin {
        left: 18,
        right: 18,
        top: 16,
        bottom: 16,
    })
}

fn title_row(ui: &mut Ui, title: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(crate::studio::semibold(15.0)).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (close, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
            crate::studio::quiet_icon(ui, close, ui.scope_id().with("close"), Icon::Close, 11.0, 0.7, None)
                .hint(t("import.close", "Close"))
                .clicked()
        })
        .inner
    })
    .inner
}

pub(super) fn show(ui: &mut Ui, state: &mut HomeState) {
    let Some(sheet) = state.song_report_sheet.as_mut() else { return };
    let id = Id::unique("song report");
    let area = egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0)).fade_in(false);
    let mut closed = false;
    let mut save = None;
    egui::Modal::new(id).area(area).backdrop_color(Color32::from_black_alpha(110)).frame(sheet_frame()).show(
        ui.ctx(),
        |ui| {
            ui.set_width(370.0);
            closed |= title_row(ui, t("song_report.title", "Song Report"));
            for (preset, label, hint) in [
                (
                    Preset::ThisMonth,
                    t("song_report.this_month", "This month"),
                    t("song_report.this_month.hint", "The songs shown from the first of this month to today"),
                ),
                (
                    Preset::LastMonth,
                    t("song_report.last_month", "Last month"),
                    t("song_report.last_month.hint", "The songs shown in the whole of last month"),
                ),
                (
                    Preset::ThreeMonths,
                    t("song_report.three_months", "Last 3 months"),
                    t("song_report.three_months.hint", "The songs shown in the three months up to today"),
                ),
                (
                    Preset::Custom,
                    t("song_report.custom", "Custom range"),
                    t("song_report.custom.hint", "The songs shown between two days you type"),
                ),
            ] {
                ui.radio_value(&mut sheet.preset, preset, label).hint(hint);
            }
            if sheet.preset == Preset::Custom {
                egui::Grid::new("song report dates").show(ui, |ui| {
                    for (label, typed, hint) in [
                        (
                            t("song_report.from", "From (YYYY-MM-DD)"),
                            &mut sheet.from,
                            t("song_report.from.hint", "The first day counted, as year, month and day: 2026-12-01"),
                        ),
                        (
                            t("song_report.to", "To (YYYY-MM-DD)"),
                            &mut sheet.to,
                            t("song_report.to.hint", "The last day counted (it counts too), as year, month and day"),
                        ),
                    ] {
                        ui.label(label);
                        ui.add(egui::TextEdit::singleline(typed).desired_width(115.0)).hint(hint);
                        ui.end_row();
                    }
                });
            }
            let range = sheet.range();
            let bad_dates = t("song_report.bad_dates", "Enter valid dates in order.");
            if range.is_none() {
                ui.label(bad_dates);
            }
            closed |= ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(range.is_some(), egui::Button::new(t("song_report.export", "Save CSV…")))
                    .hint_or_greyed(
                        t(
                            "song_report.export.hint",
                            "Save how often each song was shown in these dates, as a CSV file for your licence report",
                        ),
                        range.is_none().then_some(bad_dates),
                    )
                    .clicked()
                {
                    save = range;
                }
                closed |= ui
                    .button(t("song_report.cancel", "Cancel"))
                    .hint(t("song_report.cancel.hint", "Close this window without saving a report"))
                    .clicked();
            });
        },
    );
    if closed || save.is_some() {
        state.song_report_sheet = None;
    }
    if save.is_some() {
        state.song_report_save = save;
    }
}
