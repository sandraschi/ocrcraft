//! PDF Studio: put pages in order, turn, drop and black out, then save a new PDF.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;
use ocrcraft_core::pdf::render_pdf_pages;
use ocrcraft_core::pdf_edit::{save_edited_pdf, turn_rect, PageEdit, PageRect, PdfEditReport};

use crate::photo_ui::photo_room;
use crate::theme::{skin_card, SkinPalette};
use crate::{ActiveView, BgResult, OcrCraftApp};

const THUMB_DPI: f32 = 36.0;
const VIEW_DPI: f32 = 120.0;
/// Longest side of the large picture, so that posters do not fill the graphics memory.
const VIEW_MAX: u32 = 2400;
/// Smaller boxes are slips of the mouse, not redactions.
const MIN_BOX: f32 = 0.004;

pub enum PdfMsg {
    /// A small page picture: page index and page count.
    Thumb(usize, usize, egui::ColorImage),
    Loaded(Result<(), String>),
    View(usize, Result<egui::ColorImage, String>),
    Saved(Result<PdfEditReport, String>),
}

pub struct StudioPage {
    pub edit: PageEdit,
    pub dropped: bool,
    thumb: Option<egui::TextureHandle>,
}

#[derive(Default)]
pub struct PdfStudio {
    /// Counts opened files, so that late pictures of the previous file are ignored.
    file_no: u64,
    path: Option<PathBuf>,
    pub pages: Vec<StudioPage>,
    active: usize,
    /// Large picture and the index of its page in the opened file.
    view: Option<(usize, egui::TextureHandle)>,
    view_requested: Option<usize>,
    loading: bool,
    saving: bool,
    marking: bool,
    cancel: Arc<AtomicBool>,
    last_output: Option<PathBuf>,
}

impl PdfStudio {
    pub fn busy(&self) -> bool {
        self.loading || self.saving
    }

    /// Move a page to the place of another one; the page on screen stays the same.
    fn move_page(&mut self, from: usize, to: usize) {
        if from == to || from >= self.pages.len() || to >= self.pages.len() {
            return;
        }
        let shown = self.pages.get(self.active).map(|p| p.edit.index);
        let page = self.pages.remove(from);
        self.pages.insert(to, page);
        self.active = self
            .pages
            .iter()
            .position(|p| Some(p.edit.index) == shown)
            .unwrap_or(0);
    }

    /// The pages of the new file, in their new order.
    fn edits(&self) -> Vec<PageEdit> {
        self.pages
            .iter()
            .filter(|p| !p.dropped)
            .map(|p| p.edit.clone())
            .collect()
    }
}

impl StudioPage {
    /// Add a box drawn on the page as it is turned on screen.
    fn add_box(&mut self, a: egui::Vec2, b: egui::Vec2) {
        let (a, b) = (
            a.clamp(egui::Vec2::ZERO, egui::Vec2::splat(1.0)),
            b.clamp(egui::Vec2::ZERO, egui::Vec2::splat(1.0)),
        );
        let (min, max) = (a.min(b), a.max(b));
        if max.x - min.x >= MIN_BOX && max.y - min.y >= MIN_BOX {
            let rect = [min.x, min.y, max.x, max.y];
            self.edit
                .redactions
                .push(turn_rect(rect, -self.edit.rotation));
        }
    }

    /// Remove the newest box under the pointer.
    fn remove_box_at(&mut self, pos: egui::Vec2) {
        let hit = self.edit.redactions.iter().rposition(|rect| {
            let [x0, y0, x1, y1] = turn_rect(*rect, self.edit.rotation);
            (x0..=x1).contains(&pos.x) && (y0..=y1).contains(&pos.y)
        });
        if let Some(index) = hit {
            self.edit.redactions.remove(index);
        }
    }

    fn turn(&mut self, degrees: i64) {
        self.edit.rotation = (self.edit.rotation + degrees).rem_euclid(360);
    }
}

fn to_color_image(img: image::RgbaImage) -> egui::ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())
}

/// Size of a picture after turning it.
fn turned_size(texture: &egui::TextureHandle, rotation: i64) -> egui::Vec2 {
    let size = texture.size_vec2();
    if rotation % 180 == 0 {
        size
    } else {
        egui::vec2(size.y, size.x)
    }
}

fn part_of(rect: egui::Rect, [x0, y0, x1, y1]: PageRect) -> egui::Rect {
    egui::Rect::from_min_max(
        rect.lerp_inside(egui::vec2(x0, y0)),
        rect.lerp_inside(egui::vec2(x1, y1)),
    )
}

/// The page as it will be saved: turned, with its black boxes.
fn paint_page(
    painter: &egui::Painter,
    rect: egui::Rect,
    texture: &egui::TextureHandle,
    edit: &PageEdit,
    outline: egui::Color32,
) {
    let mut mesh = egui::Mesh::with_texture(texture.id());
    // Corners of the picture, clockwise from the top left. Turning moves them along.
    let uvs = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let skip = 4 - (edit.rotation.rem_euclid(360) / 90) as usize;
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for (i, pos) in corners.into_iter().enumerate() {
        let (u, v) = uvs[(i + skip) % 4];
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::pos2(u, v),
            color: egui::Color32::WHITE,
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    painter.add(mesh);
    for redaction in &edit.redactions {
        let area = part_of(rect, turn_rect(*redaction, edit.rotation));
        painter.rect_filled(area, 0.0, egui::Color32::BLACK);
        let stroke = egui::Stroke::new(1.0, outline);
        painter.rect_stroke(area, 0.0, stroke, egui::StrokeKind::Outside);
    }
}

/// Grey out a dropped page and cross it out.
fn paint_dropped(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(140));
    let stroke = egui::Stroke::new(3.0, color);
    painter.line_segment([rect.left_top(), rect.right_bottom()], stroke);
    painter.line_segment([rect.right_top(), rect.left_bottom()], stroke);
}

impl OcrCraftApp {
    pub(crate) fn pick_pdf(&mut self, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .pick_file();
        if let Some(path) = picked {
            self.open_pdf(ctx, path);
        }
    }

    pub(crate) fn open_pdf(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.pdf.saving {
            return;
        }
        self.show_view(ActiveView::PdfStudio);
        self.pdf.cancel.store(true, Ordering::Relaxed);
        let file_no = self.pdf.file_no + 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let source = path.to_string_lossy().into_owned();
        self.pdf = PdfStudio {
            file_no,
            path: Some(path),
            loading: true,
            cancel: cancel.clone(),
            ..PdfStudio::default()
        };
        let (tx, ctx) = (self.bg_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = render_pdf_pages(&source, THUMB_DPI, None, |index, count, img| {
                let msg = PdfMsg::Thumb(index, count, to_color_image(img));
                let _ = tx.send(BgResult::Pdf(file_no, msg));
                ctx.request_repaint();
                Ok(!cancel.load(Ordering::Relaxed))
            });
            let msg = PdfMsg::Loaded(res.map_err(|e| e.to_string()));
            let _ = tx.send(BgResult::Pdf(file_no, msg));
            ctx.request_repaint();
        });
    }

    /// Draw the page on screen in full size, one page at a time.
    fn request_pdf_view(&mut self, ctx: &egui::Context) {
        let studio = &mut self.pdf;
        let (Some(page), Some(path)) = (studio.pages.get(studio.active), &studio.path) else {
            return;
        };
        let index = page.edit.index;
        let shown = studio.view.as_ref().is_some_and(|(i, _)| *i == index);
        if shown || studio.view_requested.is_some() {
            return;
        }
        studio.view_requested = Some(index);
        let (file_no, source) = (studio.file_no, path.to_string_lossy().into_owned());
        let (tx, ctx) = (self.bg_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut picture = None;
            let res = render_pdf_pages(&source, VIEW_DPI, Some(index), |_, _, img| {
                picture = Some(if img.width().max(img.height()) > VIEW_MAX {
                    image::DynamicImage::ImageRgba8(img)
                        .thumbnail(VIEW_MAX, VIEW_MAX)
                        .to_rgba8()
                } else {
                    img
                });
                Ok(false)
            });
            let res = res.map_err(|e| e.to_string()).and_then(|()| {
                picture
                    .map(to_color_image)
                    .ok_or_else(|| "page could not be drawn".to_string())
            });
            let _ = tx.send(BgResult::Pdf(file_no, PdfMsg::View(index, res)));
            ctx.request_repaint();
        });
    }

    pub(crate) fn pdf_message(&mut self, ctx: &egui::Context, file_no: u64, msg: PdfMsg) {
        if file_no != self.pdf.file_no {
            return;
        }
        let texture = |name: String, img| ctx.load_texture(name, img, egui::TextureOptions::LINEAR);
        match msg {
            PdfMsg::Thumb(index, count, img) => {
                if self.pdf.pages.is_empty() {
                    self.pdf.pages = (0..count)
                        .map(|index| StudioPage {
                            edit: PageEdit {
                                index,
                                rotation: 0,
                                redactions: Vec::new(),
                            },
                            dropped: false,
                            thumb: None,
                        })
                        .collect();
                }
                let page = self.pdf.pages.iter_mut().find(|p| p.edit.index == index);
                if let Some(page) = page {
                    page.thumb = Some(texture(format!("pdf_{file_no}_{index}"), img));
                }
            }
            PdfMsg::Loaded(res) => {
                self.pdf.loading = false;
                if let Err(err) = res {
                    self.pdf.path = None;
                    self.pdf.pages.clear();
                    self.push_log("ERR", format!("PDF could not be opened: {err}"));
                } else {
                    let count = self.pdf.pages.len();
                    self.push_log("INFO", format!("PDF Studio: opened {count} page(s)"));
                }
            }
            PdfMsg::View(index, res) => {
                self.pdf.view_requested = None;
                match res {
                    Ok(img) => {
                        self.pdf.view = Some((index, texture("pdf_view".to_string(), img)));
                    }
                    Err(err) => {
                        // Keep the small picture instead of trying again on every frame.
                        let small = self.pdf.pages.iter().find(|p| p.edit.index == index);
                        self.pdf.view = small
                            .and_then(|p| p.thumb.clone())
                            .map(|thumb| (index, thumb));
                        self.push_log("ERR", err);
                    }
                }
            }
            PdfMsg::Saved(res) => {
                self.pdf.saving = false;
                self.busy_label = None;
                match res {
                    Ok(rep) => {
                        self.push_log(
                            "INFO",
                            format!(
                                "PDF saved: {} page(s), {} blacked out area(s) -> {}",
                                rep.pages, rep.redactions, rep.output_path
                            ),
                        );
                        self.pdf.last_output = Some(PathBuf::from(rep.output_path));
                    }
                    Err(err) => self.push_log("ERR", format!("PDF not saved: {err}")),
                }
            }
        }
    }

    fn pick_pdf_target(&mut self, ctx: &egui::Context) {
        let Some(path) = &self.pdf.path else {
            return;
        };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut dialog = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name(format!("{stem}_edited.pdf"));
        if let Some(folder) = path.parent() {
            dialog = dialog.set_directory(folder);
        }
        if let Some(target) = dialog.save_file() {
            self.save_pdf(ctx, target);
        }
    }

    fn save_pdf(&mut self, ctx: &egui::Context, target: PathBuf) {
        let edits = self.pdf.edits();
        let Some(path) = &self.pdf.path else {
            return;
        };
        if self.pdf.busy() || edits.is_empty() {
            return;
        }
        let source = path.to_string_lossy().into_owned();
        let (file_no, count) = (self.pdf.file_no, self.pdf.pages.len());
        self.pdf.saving = true;
        self.pdf.last_output = None;
        self.busy_label = Some("Saving PDF...".to_string());
        let (tx, ctx) = (self.bg_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let res = save_edited_pdf(&source, &target.to_string_lossy(), count, &edits)
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::Pdf(file_no, PdfMsg::Saved(res)));
            ctx.request_repaint();
        });
    }

    /// The page list on the left: click to show a page, drag to move it.
    pub(crate) fn render_pdf_rail(&mut self, ui: &mut egui::Ui) {
        if self.pdf.pages.is_empty() {
            return;
        }
        let palette = self.skin.palette();
        egui::Panel::left("pdf_rail")
            .resizable(false)
            .default_size(180.0)
            .show(ui, |ui| {
                ui.heading(self.catalog.tr("ui.pages.header"));
                ui.small(self.catalog.tr("ui.pages.drag_hint"));
                ui.separator();
                let mut moved = None;
                egui::ScrollArea::vertical()
                    .id_salt("pdf_rail_scroll")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for pos in 0..self.pdf.pages.len() {
                            let response = self.draw_pdf_thumb(ui, &palette, pos);
                            if response.clicked() {
                                self.pdf.active = pos;
                            }
                            response.dnd_set_drag_payload(pos);
                            if response.dnd_hover_payload::<usize>().is_some() {
                                let stroke = egui::Stroke::new(3.0, palette.accent_warn);
                                let line = response.rect.x_range();
                                ui.painter().hline(line, response.rect.top(), stroke);
                            }
                            if let Some(from) = response.dnd_release_payload::<usize>() {
                                moved = Some((*from, pos));
                            }
                        }
                    });
                if let Some((from, to)) = moved {
                    self.pdf.move_page(from, to);
                }
            });
    }

    fn draw_pdf_thumb(
        &self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        pos: usize,
    ) -> egui::Response {
        let page = &self.pdf.pages[pos];
        let size = page.thumb.as_ref().map_or(egui::vec2(85.0, 120.0), |t| {
            let size = turned_size(t, page.edit.rotation);
            size * (120.0 / size.x).min(130.0 / size.y)
        });
        let cell = egui::vec2(ui.available_width(), size.y + 28.0);
        let (rect, response) = ui.allocate_exact_size(cell, egui::Sense::click_and_drag());
        let active = pos == self.pdf.active;
        response.widget_info(|| {
            let name = format!("p.{}", pos + 1);
            egui::WidgetInfo::selected(egui::Role::Button, true, active, name)
        });
        if active || response.hovered() {
            let stroke = egui::Stroke::new(if active { 2.0 } else { 1.0 }, palette.accent_a);
            ui.painter()
                .rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
        }
        let top = rect.center_top() + egui::vec2(0.0, 6.0);
        let picture = egui::Rect::from_min_size(top - egui::vec2(size.x / 2.0, 0.0), size);
        if let Some(thumb) = &page.thumb {
            paint_page(
                ui.painter(),
                picture,
                thumb,
                &page.edit,
                palette.accent_warn,
            );
        } else {
            ui.painter().rect_filled(picture, 2.0, palette.card_fill);
        }
        if page.dropped {
            paint_dropped(ui.painter(), picture, palette.accent_warn);
        }
        ui.painter().text(
            rect.center_bottom() - egui::vec2(0.0, 4.0),
            egui::Align2::CENTER_BOTTOM,
            (pos + 1).to_string(),
            egui::FontId::proportional(13.0),
            palette.text_primary,
        );
        response
    }

    pub(crate) fn draw_pdf_studio(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let ctx = ui.ctx().clone();
        skin_card(ui, palette, |ui| {
            self.draw_pdf_file_row(ui, &ctx);
            if !self.pdf.pages.is_empty() {
                self.draw_pdf_page_tools(ui);
            }
        });
        ui.add_space(8.0);
        if self.pdf.pages.is_empty() {
            if !self.pdf.loading {
                skin_card(ui, palette, |ui| {
                    ui.add_space(16.0);
                    ui.label(egui::RichText::new(self.catalog.tr("ui.pdf.hint")).size(14.0));
                    ui.add_space(16.0);
                });
            }
            return;
        }
        self.request_pdf_view(&ctx);
        egui::ScrollArea::vertical()
            .id_salt("pdf_page_scroll")
            .show(ui, |ui| self.draw_pdf_page(ui, palette));
    }

    fn draw_pdf_file_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            let open = egui::Button::new(self.catalog.tr("ui.pdf.open"));
            if ui.add_enabled(!self.pdf.saving, open).clicked() {
                self.pick_pdf(ctx);
            }
            if self.pdf.path.is_some() {
                let save = egui::Button::new(self.catalog.tr("ui.pdf.save"));
                let ready = !self.pdf.busy() && self.pdf.pages.iter().any(|p| !p.dropped);
                if ui.add_enabled(ready, save).clicked() {
                    self.pick_pdf_target(ctx);
                }
            }
            if let Some(file) = &self.pdf.last_output {
                if ui.button(self.catalog.tr("ui.pdf.show_saved")).clicked() {
                    #[cfg(target_os = "windows")]
                    if let Some(folder) = file.parent() {
                        let _ = std::process::Command::new("explorer.exe")
                            .arg(folder)
                            .spawn();
                    }
                    #[cfg(not(target_os = "windows"))]
                    let _ = file;
                }
            }
            if self.pdf.busy() {
                ui.spinner();
            }
            if let Some(name) = self.pdf.path.as_ref().and_then(|p| p.file_name()) {
                ui.label(name.to_string_lossy());
            }
        });
    }

    fn draw_pdf_page_tools(&mut self, ui: &mut egui::Ui) {
        let (pos, last) = (self.pdf.active, self.pdf.pages.len() - 1);
        ui.horizontal_wrapped(|ui| {
            let up = egui::Button::new(self.catalog.tr("ui.pdf.earlier"));
            if ui.add_enabled(pos > 0, up).clicked() {
                self.pdf.move_page(pos, pos - 1);
            }
            let down = egui::Button::new(self.catalog.tr("ui.pdf.later"));
            if ui.add_enabled(pos < last, down).clicked() {
                self.pdf.move_page(pos, pos + 1);
            }
            let page = &mut self.pdf.pages[self.pdf.active];
            for (key, degrees) in [("ui.pdf.turn_left", -90), ("ui.pdf.turn_right", 90)] {
                if ui.button(self.catalog.tr(key)).clicked() {
                    page.turn(degrees);
                }
            }
            let key = if page.dropped {
                "ui.pdf.restore"
            } else {
                "ui.pdf.drop"
            };
            if ui.button(self.catalog.tr(key)).clicked() {
                page.dropped = !page.dropped;
            }
            let mark = egui::Button::new(self.catalog.tr("ui.pdf.mark"));
            if ui.add(mark.selected(self.pdf.marking)).clicked() {
                self.pdf.marking = !self.pdf.marking;
            }
        });
        if self.pdf.marking {
            ui.label(self.catalog.tr("ui.pdf.mark_hint"));
        }
        // Shown before the first box, so that the page does not jump while drawing.
        if self.pdf.marking || self.pdf.edits().iter().any(|e| !e.redactions.is_empty()) {
            let warning = egui::RichText::new(self.catalog.tr("ui.pdf.mark_warning")).strong();
            ui.label(warning);
        }
    }

    fn draw_pdf_page(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let studio = &mut self.pdf;
        let page = &mut studio.pages[studio.active];
        let view = studio.view.as_ref();
        let texture = view
            .filter(|(index, _)| *index == page.edit.index)
            .map(|(_, texture)| texture)
            .or(page.thumb.as_ref());
        let Some(texture) = texture else {
            ui.spinner();
            return;
        };
        let size = turned_size(texture, page.edit.rotation);
        let room = photo_room(ui);
        let scale = (room.x / size.x).min(room.y / size.y);
        let sense = if studio.marking && !page.dropped {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(size * scale, sense);
        paint_page(ui.painter(), rect, texture, &page.edit, palette.accent_warn);
        if page.dropped {
            paint_dropped(ui.painter(), rect, palette.accent_warn);
        }
        if !studio.marking || page.dropped {
            return;
        }

        let on_page = |pos: egui::Pos2| (pos - rect.min) / rect.size();
        let response = response.on_hover_cursor(egui::CursorIcon::Crosshair);
        if response.clicked() {
            if let Some(pos) = response.interact_pointer_pos() {
                page.remove_box_at(on_page(pos));
            }
        }
        let start = ui.input(|i| i.pointer.press_origin());
        let drag_id = response.id.with("start");
        if response.drag_started() {
            if let Some(start) = start {
                ui.data_mut(|d| d.insert_temp(drag_id, start));
            }
        }
        let start: Option<egui::Pos2> = ui.data(|d| d.get_temp(drag_id));
        if let (Some(start), Some(end)) = (start, response.interact_pointer_pos()) {
            if response.dragged() {
                let area = egui::Rect::from_two_pos(start, end).intersect(rect);
                ui.painter()
                    .rect_filled(area, 0.0, egui::Color32::from_black_alpha(170));
                let stroke = egui::Stroke::new(2.0, palette.accent_warn);
                ui.painter()
                    .rect_stroke(area, 0.0, stroke, egui::StrokeKind::Outside);
            }
            if response.drag_stopped() {
                page.add_box(on_page(start), on_page(end));
            }
        }
        if response.drag_stopped() {
            ui.data_mut(|d| d.remove::<egui::Pos2>(drag_id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppPrefs;
    use ocrcraft_core::{Command, OcrCraftEngine};

    fn wait(app: &mut OcrCraftApp, ctx: &egui::Context, done: impl Fn(&OcrCraftApp) -> bool) {
        for _ in 0..400 {
            app.poll_background(ctx);
            if done(app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(done(app), "timed out: {}", app.last_status);
    }

    /// Open a PDF of three plain pages: red, green and blue.
    fn open_sample(
        name: &str,
        ctx: &egui::Context,
    ) -> Result<(OcrCraftApp, PathBuf), ocrcraft_core::CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_ps_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let mut image_paths = Vec::new();
        for i in 0..3 {
            let mut colour = [0; 3];
            colour[i] = 255;
            let file = dir.join(format!("{i}.png"));
            let img = image::RgbImage::from_pixel(200, 300, image::Rgb(colour));
            assert!(img.save(&file).is_ok());
            image_paths.push(file.to_string_lossy().into_owned());
        }
        let pdf = dir.join("in.pdf");
        let mut app = OcrCraftApp::with_state(OcrCraftEngine::new()?, AppPrefs::default());
        app.engine.dispatch(Command::PdfCreateSearchableBatch {
            image_paths,
            output_path: pdf.to_string_lossy().into_owned(),
            engine: "demo".to_string(),
            language: None,
            overwrite: false,
        })?;
        app.open_pdf(ctx, pdf);
        wait(&mut app, ctx, |a| !a.pdf.loading);
        assert_eq!(app.pdf.pages.len(), 3);
        assert!(app.active_view == ActiveView::PdfStudio);
        Ok((app, dir))
    }

    fn order(app: &OcrCraftApp) -> Vec<usize> {
        app.pdf.edits().iter().map(|e| e.index).collect()
    }

    #[test]
    fn pages_are_moved_turned_dropped_and_blacked_out_in_the_new_file(
    ) -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("save", &ctx)?;
        app.pdf.move_page(2, 0);
        assert_eq!((order(&app), app.pdf.active), (vec![2, 0, 1], 1));
        app.pdf.pages[1].dropped = true;
        app.pdf.pages[2].turn(90);
        // The left half of the turned page.
        app.pdf.pages[2].add_box(egui::vec2(0.5, 1.2), egui::vec2(-0.3, 0.0));
        app.pdf.pages[2].add_box(egui::vec2(0.7, 0.7), egui::vec2(0.7, 0.7));
        assert_eq!(app.pdf.pages[2].edit.redactions.len(), 1);

        let out = dir.join("out.pdf");
        app.save_pdf(&ctx, out.clone());
        wait(&mut app, &ctx, |a| !a.pdf.saving);
        assert_eq!(app.pdf.last_output, Some(out.clone()));
        let mut pages = Vec::new();
        render_pdf_pages(&out.to_string_lossy(), 72.0, None, |_, _, img| {
            pages.push(img);
            Ok(true)
        })?;
        assert_eq!(pages.len(), 2);
        let near = |p: &image::Rgba<u8>, want: [u8; 3]| (0..3).all(|c| p[c].abs_diff(want[c]) < 6);
        let (w, h) = pages[0].dimensions();
        assert!(near(pages[0].get_pixel(w / 2, h / 2), [0, 0, 255]));
        let (w, h) = pages[1].dimensions();
        assert!(w > h, "page was not turned");
        assert!(near(pages[1].get_pixel(w / 4, h / 2), [0, 0, 0]));
        assert!(near(pages[1].get_pixel(w * 3 / 4, h / 2), [0, 255, 0]));

        // The opened file itself is refused as a target.
        app.save_pdf(&ctx, dir.join("in.pdf"));
        wait(&mut app, &ctx, |a| !a.pdf.saving);
        assert!(app.pdf.last_output.is_none());
        assert!(app.last_status.contains("never overwritten"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_box_is_removed_where_it_is_seen() {
        let mut page = StudioPage {
            edit: PageEdit {
                index: 0,
                rotation: 0,
                redactions: Vec::new(),
            },
            dropped: false,
            thumb: None,
        };
        page.add_box(egui::vec2(0.0, 0.0), egui::vec2(0.2, 0.2));
        page.turn(90);
        page.remove_box_at(egui::vec2(0.1, 0.1));
        assert_eq!(page.edit.redactions.len(), 1);
        page.remove_box_at(egui::vec2(0.9, 0.1));
        assert!(page.edit.redactions.is_empty());
    }

    #[test]
    fn a_file_that_is_no_pdf_is_reported() -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("bad", &ctx)?;
        let bad = dir.join("bad.pdf");
        assert!(std::fs::write(&bad, b"not a pdf").is_ok());
        app.open_pdf(&ctx, bad);
        wait(&mut app, &ctx, |a| !a.pdf.loading);
        assert!(app.pdf.pages.is_empty() && app.pdf.path.is_none());
        assert!(app.last_status.contains("could not be opened"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// Draw the whole page area once with the given input.
    fn frame(app: &mut OcrCraftApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let palette = app.skin.palette();
        let mut output = ctx.run_ui(input, |ui| {
            app.render_pdf_rail(ui);
            egui::CentralPanel::default().show(ui, |ui| app.draw_pdf_studio(ui, &palette));
        });
        output.textures_delta.clear();
    }

    #[test]
    fn dragging_with_the_mouse_draws_a_box() -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("mouse", &ctx)?;
        app.pdf.marking = true;
        frame(&mut app, &ctx, vec![]);
        wait(&mut app, &ctx, |a| a.pdf.view.is_some());
        frame(&mut app, &ctx, vec![]);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let (from, to) = (egui::pos2(300.0, 300.0), egui::pos2(400.0, 420.0));
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(from)]);
        frame(&mut app, &ctx, vec![button(from, true)]);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
        frame(&mut app, &ctx, vec![button(to, false)]);
        assert_eq!(app.pdf.pages[0].edit.redactions.len(), 1);
        // A click on the box takes it away again.
        let middle = egui::pos2(350.0, 350.0);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(middle)]);
        frame(&mut app, &ctx, vec![button(middle, true)]);
        frame(&mut app, &ctx, vec![button(middle, false)]);
        assert!(app.pdf.pages[0].edit.redactions.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
