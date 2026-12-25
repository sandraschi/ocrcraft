//! Photo Scan extras: background repairs, the before/after view and folder repair.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;
use ocrcraft_core::{Command, CommandResult};

use crate::photo_repair::{repair_folder, Negative, RepairReport, RepairSteps};
use crate::scan_desk::{PhotoKind, ScanDesk};
use crate::{open_worker_engine, BgResult, OcrCraftApp};

pub struct PhotoState {
    /// A single repair is running.
    pub busy: bool,
    /// Divider position of the before/after view, 0 to 1.
    pub split: f32,
    pub steps: RepairSteps,
    pub folder_progress: Option<(usize, usize, String)>,
    pub cancel: Arc<AtomicBool>,
    pub last_output: Option<PathBuf>,
}

impl Default for PhotoState {
    fn default() -> Self {
        Self {
            busy: false,
            split: 0.5,
            steps: RepairSteps {
                negative: None,
                fading: true,
                dust: false,
                grain: false,
            },
            folder_progress: None,
            cancel: Arc::default(),
            last_output: None,
        }
    }
}

impl OcrCraftApp {
    /// Repair the active photo in the background. The result becomes a new page.
    pub(crate) fn add_photo_version(&mut self, make: impl FnOnce(String) -> Command) {
        let Some(page) = self.pile().active() else {
            return;
        };
        if self.photo.busy {
            return;
        }
        let page_id = page.id;
        let command = make(page.path_or_label());
        self.photo.busy = true;
        self.busy_label = Some("Repairing photo...".to_string());
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine()
                .and_then(|mut eng| eng.dispatch(command).map_err(|e| e.to_string()));
            let _ = tx.send(BgResult::PhotoDone { page_id, res });
        });
    }

    pub(crate) fn photo_done(
        &mut self,
        ctx: &egui::Context,
        page_id: u64,
        res: Result<CommandResult, String>,
    ) {
        self.photo.busy = false;
        self.busy_label = None;
        match res {
            Ok(CommandResult::PhotoProcess(rep)) => {
                let index = ScanDesk::Photo.index();
                // Compare with the picture as it was opened, also after several repairs.
                let before = self.piles[index]
                    .pages
                    .iter()
                    .find(|p| p.id == page_id)
                    .and_then(|p| p.before.clone().or_else(|| p.texture.clone()));
                let mut card = self.new_card(ctx, PathBuf::from(&rep.output_path));
                card.before = before;
                self.piles[index].push(card);
                self.photo.split = 0.5;
                self.push_log("INFO", format!("{} -> {}", rep.operation, rep.output_path));
            }
            Ok(_) => {}
            Err(err) => self.push_log("ERR", err),
        }
    }

    pub(crate) fn draw_folder_repair(&mut self, ui: &mut egui::Ui) {
        if let Some((done, total, name)) = &self.photo.folder_progress {
            let fraction = *done as f32 / (*total).max(1) as f32;
            ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_width(320.0)
                    .text(format!("{done} / {total}  {name}")),
            );
            if ui.button(self.catalog.tr("ui.photo.folder_stop")).clicked() {
                self.photo.cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
        egui::CollapsingHeader::new(self.catalog.tr("ui.photo.folder_title"))
            .id_salt("folder_repair")
            .show(ui, |ui| {
                ui.label(self.catalog.tr("ui.photo.folder_hint"));
                if self.photo_kind == PhotoKind::Film {
                    ui.horizontal_wrapped(|ui| {
                        for (value, key) in [
                            (None, "ui.photo.slides"),
                            (Some(Negative::Colour), "ui.photo.colour_negatives"),
                            (Some(Negative::BlackWhite), "ui.photo.bw_negatives"),
                        ] {
                            let label = self.catalog.tr(key);
                            ui.radio_value(&mut self.photo.steps.negative, value, label);
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    let steps = &mut self.photo.steps;
                    for (on, key) in [
                        (&mut steps.fading, "ui.action.restore_fading"),
                        (&mut steps.dust, "ui.action.despeckle"),
                        (&mut steps.grain, "ui.action.reduce_grain"),
                    ] {
                        ui.checkbox(on, self.catalog.tr(key));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let start = egui::Button::new(self.catalog.tr("ui.photo.folder_start"));
                    let can_start = !self.folder_steps().is_empty();
                    if ui.add_enabled(can_start, start).clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.start_folder_repair(folder);
                        }
                    }
                    if let Some(dir) = &self.photo.last_output {
                        if ui.button(self.catalog.tr("ui.photo.folder_show")).clicked() {
                            #[cfg(target_os = "windows")]
                            let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                            #[cfg(not(target_os = "windows"))]
                            let _ = dir;
                        }
                    }
                });
            });
    }

    /// The chosen steps; the negative choice only counts where it is shown.
    fn folder_steps(&self) -> RepairSteps {
        let mut steps = self.photo.steps;
        if self.photo_kind == PhotoKind::Prints {
            steps.negative = None;
        }
        steps
    }

    pub(crate) fn start_folder_repair(&mut self, folder: PathBuf) {
        if self.photo.folder_progress.is_some() {
            return;
        }
        let steps = self.folder_steps();
        self.photo.folder_progress = Some((0, 1, String::new()));
        self.photo.last_output = None;
        self.photo.cancel = Arc::default();
        let cancel = self.photo.cancel.clone();
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut engine| {
                repair_folder(&mut engine, &folder, steps, &cancel, |done, total, name| {
                    let _ = tx.send(BgResult::FolderProgress(done, total, name.to_string()));
                })
            });
            let _ = tx.send(BgResult::FolderDone(res));
        });
    }

    pub(crate) fn folder_done(&mut self, res: Result<RepairReport, String>) {
        self.photo.folder_progress = None;
        let report = match res {
            Ok(report) => report,
            Err(err) => return self.push_log("ERR", err),
        };
        for failure in &report.failed {
            self.push_log("ERR", failure.clone());
        }
        self.push_log(
            "INFO",
            format!(
                "Folder repair{}: {} repaired, {} already done, {} failed -> {}",
                if report.stopped { " stopped" } else { "" },
                report.repaired,
                report.skipped,
                report.failed.len(),
                report.output_dir.display()
            ),
        );
        if report.repaired + report.skipped > 0 {
            self.photo.last_output = Some(report.output_dir);
        }
    }
}

/// Space for the picture: what is left of the visible page, but never too little to see it.
pub(crate) fn photo_room(ui: &egui::Ui) -> egui::Vec2 {
    let below = ui.clip_rect().bottom() - ui.cursor().top();
    egui::vec2(ui.available_width(), below.max(300.0))
}

/// Both pictures on top of each other with a divider to drag: before on the left, after on the right.
pub(crate) fn draw_compare(
    ui: &mut egui::Ui,
    before: &egui::TextureHandle,
    after: &egui::TextureHandle,
    split: &mut f32,
    labels: [&str; 2],
) {
    let size = after.size_vec2();
    let room = photo_room(ui);
    let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
    let (rect, response) = ui.allocate_exact_size(size * scale, egui::Sense::click_and_drag());
    if let Some(pos) = response.interact_pointer_pos() {
        *split = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let divider = rect.left() + rect.width() * *split;
    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let sides = [
        (
            before,
            egui::Rect::from_min_max(rect.min, egui::pos2(divider, rect.bottom())),
            egui::Align2::LEFT_TOP,
            rect.left_top() + egui::vec2(10.0, 8.0),
        ),
        (
            after,
            egui::Rect::from_min_max(egui::pos2(divider, rect.top()), rect.max),
            egui::Align2::RIGHT_TOP,
            rect.right_top() + egui::vec2(-10.0, 8.0),
        ),
    ];
    for ((texture, clip, align, pos), label) in sides.into_iter().zip(labels) {
        let painter = ui.painter_at(clip);
        painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
        let font = egui::FontId::proportional(14.0);
        let text = painter.layout_no_wrap(label.to_string(), font, egui::Color32::WHITE);
        let text_rect = align.anchor_size(pos, text.size());
        painter.rect_filled(
            text_rect.expand(4.0),
            4.0,
            egui::Color32::from_black_alpha(190),
        );
        painter.galley(text_rect.min, text, egui::Color32::WHITE);
    }
    for (width, color) in [(5.0, egui::Color32::BLACK), (2.0, egui::Color32::WHITE)] {
        ui.painter()
            .vline(divider, rect.y_range(), egui::Stroke::new(width, color));
    }
    drop(response);
}
