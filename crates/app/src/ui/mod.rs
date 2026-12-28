//! Окна программы.

pub mod history;
pub mod kit;
pub mod overlay;
pub mod scene;
pub mod stats;
pub mod table;

use crate::{
    advisor::OverlayMsg,
    game::{Game, TABLES},
    money,
    store::{data_dir, Mode, Store},
};
use ai::BrainConfig;
use eframe::egui::{self, pos2, vec2, Align2, Pos2};
use kit::*;
use std::sync::{mpsc::channel, Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Table,
    History,
    Stats,
}

pub struct App {
    game: Game,
    tab: Tab,
    table: table::TableView,
    history: history::HistoryView,
    stats: stats::StatsView,
    overlay: Arc<Mutex<overlay::Overlay>>,
    /// Пользователь спрятал оверлей крестиком.
    hidden: bool,
    overlay_at: Option<Pos2>,
    /// Пересесть, когда закончится раздача.
    next_table: Option<usize>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_fonts(&cc.egui_ctx);
        let (tx, rx) = channel::<OverlayMsg>();
        let ctx = cc.egui_ctx.clone();
        let wake = move || {
            ctx.request_repaint();
            ctx.request_repaint_of(overlay::viewport_id());
        };
        App {
            game: Game::new(Store::new(data_dir()), BrainConfig::table(), tx, wake),
            tab: Tab::Table,
            table: Default::default(),
            history: Default::default(),
            stats: Default::default(),
            overlay: Arc::new(Mutex::new(overlay::Overlay::new(rx))),
            hidden: false,
            overlay_at: None,
            next_table: None,
        }
    }

    fn overlay_on(&self) -> bool {
        self.game.mode != Mode::Solo && !self.hidden
    }

    fn top_bar(&mut self, cv: &Cv) {
        cv.fill(rect(0.0, 0.0, 1920.0, 64.0), 0.0, PANEL);
        cv.line(pos2(0.0, 64.0), pos2(1920.0, 64.0), 1.0, LINE);
        cv.suit(pos2(38.0, 32.0), 14.0, 3, GOLD);
        cv.text(pos2(64.0, 32.0), Align2::LEFT_CENTER, "Pokerface", 23.0, TEXT, true);
        let tabs = ["Стол", "История", "Статистика"].map(|t| (t.to_string(), true));
        if let Some(i) = cv.segments(rect(212.0, 10.0, 390.0, 44.0), &tabs, self.tab as usize, 18.0) {
            self.tab = [Tab::Table, Tab::History, Tab::Stats][i];
        }
        // Столы: рост ставок
        let items: Vec<(String, bool)> = TABLES
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let open = i == self.game.table || self.game.can_sit(i);
                let mut s = format!("{}/{}", money(t.sb), money(t.bb));
                if !open {
                    s = format!("{s} от {}", money(t.entry));
                } else if self.next_table == Some(i) {
                    s += " далее";
                }
                (s, open)
            })
            .collect();
        if let Some(i) = cv.segments(rect(622.0, 10.0, 700.0, 44.0), &items, self.game.table, 16.0) {
            self.next_table = (i != self.game.table).then_some(i);
        }
        let modes = Mode::ALL.map(|m| (m.ru().to_string(), true));
        if let Some(i) = cv.segments(rect(1342.0, 10.0, 420.0, 44.0), &modes, self.game.mode as usize, 16.0) {
            self.game.mode = Mode::ALL[i];
            self.hidden = false;
            self.game.save();
        }
        if self.game.mode != Mode::Solo {
            let label = if self.hidden { "Подсказка" } else { "Скрыть" };
            if cv.button(rect(1780.0, 10.0, 122.0, 44.0), label, 16.0, PLAIN, true) {
                self.hidden = !self.hidden;
            }
        }
    }
}

impl eframe::App for App {
    /// Прозрачный фон нужен оверлею; главное окно закрашивает себя само.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if let Some(t) = self.next_table {
            if !self.game.in_hand() {
                self.game.sit(t);
                self.next_table = None;
            }
        }
        if let Some(d) = self.game.tick() {
            ctx.request_repaint_after(d);
        }
        // Оверлей
        let mut o = self.overlay.lock().unwrap();
        o.receive();
        if std::mem::take(&mut o.closed) {
            self.hidden = true;
        }
        drop(o);
        if self.overlay_at.is_none() {
            // Первый показ: нижний правый угол главного окна.
            self.overlay_at = ctx.input(|i| i.viewport().inner_rect).map(|r| r.max - vec2(overlay::W + 8.0, overlay::H + 8.0));
        }
        if self.overlay_on() && self.overlay_at.is_some() {
            let shared = self.overlay.clone();
            ctx.show_viewport_deferred(overlay::viewport_id(), overlay::builder(self.overlay_at), move |ui, _| {
                shared.lock().unwrap().ui(ui);
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, BG);
        let mut cv = Cv::fit(ui, area, vec2(1920.0, 1080.0));
        // Если пропорции окна не 16:9, панели продолжаются до его краёв.
        let edge = |a: Pos2, b: Pos2| {
            cv.ui.painter().rect_filled(egui::Rect::from_min_max(a, b), 0.0, PANEL);
        };
        edge(area.min, pos2(area.max.x, cv.o.y + 64.0 * cv.s));
        match self.tab {
            Tab::Table => edge(pos2(cv.o.x + 1519.0 * cv.s, area.min.y), area.max),
            Tab::History => edge(area.min, pos2(cv.o.x + 560.0 * cv.s, area.max.y)),
            Tab::Stats => {}
        }
        self.top_bar(&cv);
        match self.tab {
            Tab::Table => {
                let on = self.overlay_on();
                let mut opacity = self.overlay.lock().unwrap().opacity;
                let before = opacity;
                self.table.ui(&mut cv, &mut self.game, on, &mut opacity);
                if before != opacity {
                    self.overlay.lock().unwrap().opacity = opacity;
                    cv.ui.ctx().request_repaint_of(overlay::viewport_id());
                }
            }
            Tab::History => self.history.ui(&mut cv, &self.game.history),
            Tab::Stats => {
                if let Some(stats::Go::Replay(id)) = self.stats.ui(&mut cv, &mut self.game) {
                    self.history.open(id);
                    self.tab = Tab::History;
                }
            }
        }
        // Нажатие могло продвинуть игру: сразу запланировать следующий шаг.
        cv.ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if !self.game.in_hand() {
            self.game.save();
        }
    }
}
