//! Checking recognised text against the scan: word boxes, click to find, reading one area,
//! and searchable PDFs that contain the corrected text.

use std::path::{Path, PathBuf};

use eframe::egui;
use egui::text::{CCursor, CCursorRange};
use ocrcraft_core::page_text::{PageText, SourcePage};
use ocrcraft_core::text_check::WordState;
use ocrcraft_core::CommandResult;

use crate::i18n::Catalog;
use crate::scan_desk::PageCard;
use crate::theme::{skin_card, warn_color, SkinPalette};
use crate::{open_worker_engine, table_layout, BgResult, OcrCraftApp};

/// Longest side of the picture used for checking; the page cards only hold a small one.
const VIEW_MAX: usize = 2600;
/// Shorter drags (in points) are slips of the mouse.
const MIN_DRAG: f32 = 6.0;

/// A scan at reading quality.
pub(crate) struct ScanPicture {
    texture: egui::TextureHandle,
    /// Size of the image file, which the word boxes refer to.
    size: egui::Vec2,
}

pub(crate) enum CheckMsg {
    Picture(PathBuf, Option<ScanPicture>),
    Area(AreaRead),
}

pub(crate) struct AreaRead {
    page_id: u64,
    path: String,
    engine: String,
    res: Result<PageText, String>,
}

pub(crate) struct TextCheck {
    show_boxes: bool,
    zoom: f32,
    /// The file that was asked for last, and its picture once it is loaded.
    file: Option<PathBuf>,
    picture: Option<ScanPicture>,
    /// Page and word the text cursor is on.
    current: Option<(u64, usize)>,
    /// Scroll the scan to the current word.
    reveal: bool,
    pub(crate) reading_area: bool,
    /// Text of an area that waits for a decision, because its page already has text.
    pub(crate) area: Option<(u64, String, PageText)>,
}

impl Default for TextCheck {
    fn default() -> Self {
        Self {
            show_boxes: true,
            zoom: 1.0,
            file: None,
            picture: None,
            current: None,
            reveal: false,
            reading_area: false,
            area: None,
        }
    }
}

enum AreaChoice {
    UseOnly,
    Add,
    Close,
}

fn load_picture(ctx: &egui::Context, path: &Path) -> Option<ScanPicture> {
    let img = image::open(path).ok()?;
    let size = egui::vec2(img.width() as f32, img.height() as f32);
    let max = ctx.input(|i| i.max_texture_side).min(VIEW_MAX) as u32;
    let img = if img.width().max(img.height()) > max {
        img.thumbnail(max, max)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let pixels = [rgba.width() as usize, rgba.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(pixels, rgba.as_raw());
    Some(ScanPicture {
        texture: ctx.load_texture("check_page", color, egui::TextureOptions::LINEAR),
        size,
    })
}

/// The smallest word box around a point of the image.
fn word_under(page: &PageCard, pos: egui::Pos2) -> Option<usize> {
    let boxes = page.checked.words().iter().map(|w| word_rect(w.bbox));
    boxes
        .enumerate()
        .filter(|(_, r)| r.expand(2.0).contains(pos))
        .min_by(|a, b| a.1.area().total_cmp(&b.1.area()))
        .map(|(i, _)| i)
}

fn word_rect(bbox: [f32; 4]) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(bbox[0], bbox[1]), egui::pos2(bbox[2], bbox[3]))
}

impl OcrCraftApp {
    pub(crate) fn draw_text_check(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let Some(page) = self.piles[self.desk.index()].active_mut() else {
            return;
        };
        let file = page.texture.as_ref().and(page.file_path.clone());
        if self.check.file != file {
            self.check.file.clone_from(&file);
            self.check.picture = None;
            if let Some(path) = file {
                let (ctx, tx) = (ui.ctx().clone(), self.bg_tx.clone());
                std::thread::spawn(move || {
                    let picture = load_picture(&ctx, &path);
                    let _ = tx.send(BgResult::Check(CheckMsg::Picture(path, picture)));
                    ctx.request_repaint();
                });
            }
        }

        let has_places = !page.checked.words().is_empty();
        skin_card(ui, palette, |ui| {
            ui.horizontal_wrapped(|ui| {
                let boxes = self.catalog.tr("ui.check.show_boxes");
                ui.add_enabled(
                    has_places,
                    egui::Checkbox::new(&mut self.check.show_boxes, boxes),
                )
                .on_hover_text(self.catalog.tr("ui.check.legend"));
                ui.label(self.catalog.tr("ui.check.zoom"));
                ui.add(egui::Slider::new(&mut self.check.zoom, 1.0..=5.0).show_value(false));
                let hint = if has_places || page.ocr_text.is_empty() {
                    "ui.check.hint"
                } else {
                    "ui.check.no_places"
                };
                ui.label(self.catalog.tr(hint));
                if self.check.reading_area {
                    ui.spinner();
                }
            });
        });
        if !page.notes.is_empty() {
            skin_card(ui, palette, |ui| {
                for note in &page.notes {
                    ui.colored_label(warn_color(palette), note);
                }
            });
        }
        ui.add_space(8.0);

        let mut picked = (None, None);
        let mut choice = None;
        ui.columns(2, |cols| {
            picked = draw_scan(&mut cols[0], palette, &self.catalog, &mut self.check, page);
            let area = self.check.area.as_ref();
            if let Some((_, _, read)) = area.filter(|(id, ..)| *id == page.id) {
                choice = draw_area(&mut cols[1], palette, &self.catalog, &read.text);
            }
            draw_text(&mut cols[1], &mut self.check, page, picked.0);
        });

        if let Some(choice) = choice {
            if let Some((_, engine, read)) = self.check.area.take() {
                match choice {
                    AreaChoice::UseOnly => page.set_text(read.text, read.words, engine),
                    AreaChoice::Add => page.add_text(&read.text, read.words, engine),
                    AreaChoice::Close => {}
                }
            }
        }
        if let Some(area) = picked.1 {
            if !self.check.reading_area {
                self.spawn_read_area(area);
            }
        }
    }

    /// Read one area of the active page in the background.
    pub(crate) fn spawn_read_area(&mut self, area: [f32; 4]) {
        let Some(page) = self.pile().active() else {
            return;
        };
        let (page_id, path) = (page.id, page.path_or_label());
        let engine = self.selected_engine.clone();
        let language = self.ocr_language();
        self.check.reading_area = true;
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut e| {
                e.read_area(&path, area, &engine, language.as_deref())
                    .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::Check(CheckMsg::Area(AreaRead {
                page_id,
                path,
                engine,
                res,
            })));
        });
    }

    pub(crate) fn finish_check(&mut self, msg: CheckMsg) {
        let read = match msg {
            CheckMsg::Picture(path, picture) => {
                if self.check.file.as_ref() == Some(&path) {
                    self.check.picture = picture;
                }
                return;
            }
            CheckMsg::Area(read) => read,
        };
        self.check.reading_area = false;
        let mut text = match read.res {
            Ok(text) => text,
            Err(err) => {
                self.last_status.clone_from(&err);
                return self.push_log("ERR", err);
            }
        };
        let mut pages = self.piles.iter_mut().flat_map(|p| p.pages.iter_mut());
        let Some(page) = pages.find(|p| p.id == read.page_id) else {
            return;
        };
        if page.path_or_label() != read.path {
            // The page was turned meanwhile, so the places no longer fit.
            text.words.clear();
        }
        if page.ocr_text.trim().is_empty() {
            page.set_text(text.text, text.words, read.engine);
        } else {
            self.check.area = Some((read.page_id, read.engine, text));
        }
    }

    /// Ask for a file name and write the active page, or all chosen pages, as a searchable PDF.
    pub(crate) fn export_searchable_pdf(&mut self, combined: bool) {
        let pile = self.pile();
        let cards = if combined {
            pile.selected_or_all()
        } else {
            pile.active().into_iter().collect()
        };
        let pages: Vec<SourcePage> = cards
            .iter()
            .filter(|p| p.file_path.is_some())
            .map(|p| p.source_page())
            .collect();
        let Some(first) = pages.first() else {
            self.last_status = "No file-backed pages to export".to_string();
            return;
        };
        let name = Path::new(&first.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("document");
        let ending = if combined {
            "_combined_searchable.pdf"
        } else {
            ".searchable.pdf"
        };
        let Some(chosen) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_file_name(format!("{name}{ending}"))
            .save_file()
        else {
            return;
        };
        self.spawn_searchable_pdf(pages, chosen.to_string_lossy().into_owned());
    }

    pub(crate) fn spawn_searchable_pdf(&mut self, pages: Vec<SourcePage>, output: String) {
        let engine = self.selected_engine.clone();
        let language = self.ocr_language();
        let count = pages.len();
        self.busy_label = Some(format!("Building {count}-page searchable PDF..."));
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let res = open_worker_engine().and_then(|mut eng| {
                eng.searchable_pdf(&pages, &output, &engine, language.as_deref())
                    .map(CommandResult::SearchablePdf)
                    .map_err(|e| e.to_string())
            });
            let _ = tx.send(BgResult::MultiPdfDone(res));
        });
    }
}

/// The scan with its word boxes. Returns the clicked word and the area that was dragged
/// (left, top, right, bottom from 0 to 1).
fn draw_scan(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    catalog: &Catalog,
    check: &mut TextCheck,
    page: &PageCard,
) -> (Option<usize>, Option<[f32; 4]>) {
    let Some(thumb) = &page.texture else {
        return (None, None);
    };
    let texture = check.picture.as_ref().map_or(thumb, |p| &p.texture);
    let shape = texture.size_vec2();
    let bar = ui.spacing().scroll.allocated_width();
    let width = (ui.available_width() - bar).max(50.0) * check.zoom;
    let size = egui::vec2(width, width * shape.y / shape.x.max(1.0));
    let mut result = (None, None);
    egui::ScrollArea::both()
        .id_salt(("scan_scroll", page.id))
        .auto_shrink(false)
        .show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), rect, uv, egui::Color32::WHITE);
            if let Some(picture) = &check.picture {
                let scale = rect.size() / picture.size;
                let on_screen = |bbox| {
                    let r: egui::Rect = word_rect(bbox);
                    egui::Rect::from_min_max(
                        rect.min + r.min.to_vec2() * scale,
                        rect.min + r.max.to_vec2() * scale,
                    )
                    .expand(1.5)
                };
                let current = check.current.filter(|(id, _)| *id == page.id);
                let current = current.map(|(_, word)| word);
                let states = page.checked.states();
                let boxes = page.checked.words().iter().zip(&states).enumerate();
                for (i, (word, state)) in boxes {
                    let color = match state {
                        WordState::AsRead => palette.accent_a,
                        WordState::Corrected => egui::Color32::from_rgb(20, 140, 60),
                        WordState::Removed => egui::Color32::from_rgb(206, 48, 58),
                    };
                    let place = on_screen(word.bbox);
                    if current == Some(i) {
                        let fill = palette.accent_a.gamma_multiply(0.3);
                        ui.painter().rect_filled(place, 2.0, fill);
                        if std::mem::take(&mut check.reveal) && !ui.clip_rect().contains_rect(place)
                        {
                            ui.scroll_to_rect(place, Some(egui::Align::Center));
                        }
                    } else if !check.show_boxes {
                        continue;
                    }
                    let line = if *state == WordState::AsRead && current != Some(i) {
                        egui::Stroke::new(1.0, color.gamma_multiply(0.7))
                    } else {
                        egui::Stroke::new(2.0, color)
                    };
                    ui.painter()
                        .rect_stroke(place, 2.0, line, egui::StrokeKind::Outside);
                }

                let on_image = |pos: egui::Pos2| ((pos - rect.min) / scale).to_pos2();
                let hovered = response
                    .hover_pos()
                    .and_then(|p| word_under(page, on_image(p)));
                if let Some(word) = hovered.filter(|w| states[*w] != WordState::AsRead) {
                    let read_as = catalog.tr("ui.check.read_as");
                    let text = format!("{read_as}: {}", page.checked.words()[word].text);
                    response.clone().on_hover_text_at_pointer(text);
                }
                if response.clicked() {
                    result.0 = response
                        .interact_pointer_pos()
                        .and_then(|p| word_under(page, on_image(p)));
                }
            }
            result.1 = drag_area(ui, &response, rect, palette);
        });
    result
}

fn drag_area(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
    palette: &SkinPalette,
) -> Option<[f32; 4]> {
    let drag_id = response.id.with("start");
    if response.drag_started() {
        if let Some(start) = ui.input(|i| i.pointer.press_origin()) {
            // Kept relative to the picture, as the wheel may scroll it during the drag.
            ui.data_mut(|d| d.insert_temp(drag_id, start - rect.min));
        }
    }
    let start: Option<egui::Vec2> = ui.data(|d| d.get_temp(drag_id));
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<egui::Vec2>(drag_id));
    }
    let end = response.interact_pointer_pos()?;
    let area = egui::Rect::from_two_pos(rect.min + start?, end).intersect(rect);
    if response.dragged() {
        let fill = palette.accent_a.gamma_multiply(0.2);
        let line = egui::Stroke::new(2.0, palette.accent_a);
        let painter = ui.painter();
        painter.rect(area, 0.0, fill, line, egui::StrokeKind::Outside);
    }
    if !response.drag_stopped() || area.width() < MIN_DRAG || area.height() < MIN_DRAG {
        return None;
    }
    let (min, max) = (
        (area.min - rect.min) / rect.size(),
        (area.max - rect.min) / rect.size(),
    );
    Some([min.x, min.y, max.x, max.y])
}

/// Text of an area and what to do with it.
fn draw_area(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    catalog: &Catalog,
    text: &str,
) -> Option<AreaChoice> {
    let mut choice = None;
    skin_card(ui, palette, |ui| {
        ui.strong(catalog.tr("ui.check.area_title"));
        let empty = text.trim().is_empty();
        if empty {
            ui.label(catalog.tr("ui.check.area_empty"));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("area_text")
                .max_height(140.0)
                .show(ui, |ui| ui.label(text));
        }
        ui.horizontal_wrapped(|ui| {
            if !empty {
                if ui.button(catalog.tr("ui.check.area_copy")).clicked() {
                    ui.ctx().copy_text(text.to_string());
                }
                if ui.button(catalog.tr("ui.check.area_add")).clicked() {
                    choice = Some(AreaChoice::Add);
                }
                if ui.button(catalog.tr("ui.check.area_only")).clicked() {
                    choice = Some(AreaChoice::UseOnly);
                }
            }
            if ui.button(catalog.tr("ui.check.area_close")).clicked() {
                choice = Some(AreaChoice::Close);
            }
        });
    });
    ui.add_space(4.0);
    choice
}

/// The text field. `find` is a word on the scan to select in the text.
fn draw_text(ui: &mut egui::Ui, check: &mut TextCheck, page: &mut PageCard, find: Option<usize>) {
    let id = egui::Id::unique(("page_text", page.id));
    let range = find.and_then(|word| page.checked.range_of(&page.ocr_text, word));
    let has_table = page.ocr_text.contains('\t');
    let mut width = ui.available_width() - ui.spacing().scroll.allocated_width();
    if has_table {
        // Wide tables scroll sideways, as wrapped rows cannot be read. 24: margins and frame.
        width = width.max(table_layout::table_width(ui, &page.ocr_text) + 24.0);
    }
    egui::ScrollArea::both()
        .id_salt(("text_scroll", page.id))
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut lined_up = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
                table_layout::layout(ui, text.as_str(), wrap_width)
            };
            let mut field = egui::TextEdit::multiline(&mut page.ocr_text)
                .id(id)
                .desired_width(width)
                // The desired width alone never exceeds what is visible.
                .min_size(egui::vec2(width, 0.0))
                .desired_rows(20);
            if has_table {
                field = field.layouter(&mut lined_up);
            }
            let output = field.show(ui);
            if output.response.changed() {
                page.text_changed();
            }
            if let Some(range) = &range {
                let place = output.galley.pos_from_cursor(CCursor::new(range.start));
                let place = place.translate(output.galley_pos.to_vec2());
                ui.scroll_to_rect(place, Some(egui::Align::Center));
                // Only now, as the click on the scan has just taken the focus from the text.
                let ends = (CCursor::new(range.start), CCursor::new(range.end));
                let mut state = output.state;
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::two(ends.0, ends.1)));
                state.store(ui.ctx(), id);
                ui.memory_mut(|m| m.request_focus(id));
                check.current = find.map(|word| (page.id, word));
            } else if let Some(cursor) = output.cursor_range {
                let start = cursor.as_sorted_char_range().start.0;
                let word = page.checked.word_at(&page.ocr_text, start);
                let current = word.map(|w| (page.id, w));
                if check.current != current {
                    check.current = current;
                    check.reveal = true;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppPrefs;
    use crate::scan_desk::ScanDesk;
    use ocrcraft_core::ocr_winrt::OcrWordBox;
    use ocrcraft_core::pdf::inspect_pdf;
    use ocrcraft_core::OcrCraftEngine;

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

    /// One wide page with the words "Dear Srnith" in the upper left and lower right corner.
    fn open_sample(
        name: &str,
        ctx: &egui::Context,
    ) -> Result<(OcrCraftApp, PathBuf), ocrcraft_core::CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_tc_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let file = dir.join("scan.png");
        let img = image::RgbImage::from_pixel(1000, 500, image::Rgb([255; 3]));
        assert!(img.save(&file).is_ok());
        let mut app = OcrCraftApp::with_state(OcrCraftEngine::new()?, AppPrefs::default());
        app.selected_engine = "demo".to_string();
        app.add_page_from_path(ctx, ScanDesk::Doc, file);
        let word = |text: &str, bbox| OcrWordBox {
            text: text.to_string(),
            bbox,
        };
        let words = vec![
            word("Dear", [0.0, 0.0, 200.0, 100.0]),
            word("Srnith", [800.0, 400.0, 1000.0, 500.0]),
        ];
        if let Some(page) = app.pile_mut().active_mut() {
            page.set_text("Dear Srnith".to_string(), words, "winrt".to_string());
        }
        Ok((app, dir))
    }

    /// Draw the check view once.
    fn frame(app: &mut OcrCraftApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let size = egui::vec2(1200.0, 800.0);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let palette = app.skin.palette();
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| app.draw_text_check(ui, &palette));
        });
        output.textures_delta.clear();
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn text(app: &OcrCraftApp) -> String {
        app.pile()
            .active()
            .map(|p| p.ocr_text.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_clicked_word_is_corrected_by_typing_and_reaches_the_pdf(
    ) -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("click", &ctx)?;
        frame(&mut app, &ctx, vec![]);
        wait(&mut app, &ctx, |a| a.check.picture.is_some());
        frame(&mut app, &ctx, vec![]);

        // The scan fills the left half at half its width: look for the lower right word.
        let mut hit = false;
        for y in (40..400).step_by(20) {
            let pos = egui::pos2(540.0, y as f32);
            frame(&mut app, &ctx, vec![egui::Event::PointerMoved(pos)]);
            frame(&mut app, &ctx, vec![button(pos, true)]);
            frame(&mut app, &ctx, vec![button(pos, false)]);
            hit = matches!(app.check.current, Some((_, 1)));
            if hit {
                break;
            }
        }
        assert!(hit, "no click found the word");
        let typed = vec![egui::Event::Text("Smith".to_string())];
        frame(&mut app, &ctx, typed);
        assert_eq!(text(&app), "Dear Smith");

        let out = dir.join("out.pdf").to_string_lossy().into_owned();
        let pages: Vec<SourcePage> = app
            .pile()
            .active()
            .map(|p| p.source_page())
            .into_iter()
            .collect();
        app.spawn_searchable_pdf(pages, out.clone());
        wait(&mut app, &ctx, |a| a.busy_label.is_none());
        let rep = inspect_pdf(&out)?;
        assert!(rep.pages[0].text_preview.contains("Dear Smith"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_dragged_area_is_read_and_waits_for_a_decision() -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("area", &ctx)?;
        frame(&mut app, &ctx, vec![]);
        let (from, to) = (egui::pos2(100.0, 100.0), egui::pos2(300.0, 200.0));
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(from)]);
        frame(&mut app, &ctx, vec![button(from, true)]);
        frame(&mut app, &ctx, vec![egui::Event::PointerMoved(to)]);
        frame(&mut app, &ctx, vec![button(to, false)]);
        assert!(app.check.reading_area);
        wait(&mut app, &ctx, |a| !a.check.reading_area);
        assert!(app.check.area.is_some());
        assert_eq!(text(&app), "Dear Srnith");

        // On a page without text the area becomes the text at once.
        app.check.area = None;
        if let Some(page) = app.pile_mut().active_mut() {
            page.set_text(String::new(), Vec::new(), String::new());
        }
        app.spawn_read_area([0.0, 0.0, 0.5, 0.5]);
        wait(&mut app, &ctx, |a| !a.check.reading_area);
        assert!(app.check.area.is_none() && text(&app).contains("demo OCR"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn rows_of_a_wide_table_are_not_wrapped() -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("wide", &ctx)?;
        let table = "Table with folding legs\t1\t1.000.249,90\t249,90\nShipping\t1\t23,50\t23,50";
        if let Some(page) = app.pile_mut().active_mut() {
            page.set_text(table.to_string(), Vec::new(), "winrt".to_string());
        }
        let palette = app.skin.palette();
        for _ in 0..3 {
            let size = egui::vec2(400.0, 600.0);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.draw_text_check(ui, &palette));
            });
            output.textures_delta.clear();
            let rows = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == table => Some(t.galley.rows.len()),
                _ => None,
            });
            assert_eq!(rows, Some(2));
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn places_are_dropped_when_the_page_is_turned() -> Result<(), ocrcraft_core::CoreError> {
        let ctx = egui::Context::default();
        let (mut app, dir) = open_sample("turn", &ctx)?;
        app.edit_active_image(&ctx, |path| ocrcraft_core::Command::ImageRotate {
            path,
            degrees: 90,
        });
        let page = app.pile().active();
        assert!(page.is_some_and(|p| p.checked.words().is_empty() && p.ocr_text == "Dear Srnith"));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
