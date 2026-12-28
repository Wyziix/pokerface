//! Подсказчик в отдельном потоке. Общается с игрой только через каналы и получает
//! ровно то, что видит человек за столом: публичные события и свой `PlayerView`.

use ai::{Advice, Brain, BrainConfig, Dossier, Stats};
use engine::{Chips, Legal, PlayerView, PublicEvent, SEATS};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Игра -> подсказчик.
pub enum ToAdvisor {
    /// Начальное досье (из сохранения).
    Load(Box<Dossier>),
    Event(PublicEvent),
    /// Мой ход. `seed` делает расчёт повторяемым.
    Turn { id: u64, seed: u64, view: Box<PlayerView> },
    /// Ход завершён или ходит соперник.
    Wait { pot: Chips, live: [bool; SEATS] },
}

/// Подсказчик -> игра.
pub struct Reply {
    pub id: u64,
    pub advice: Advice,
}

/// Подсказчик -> оверлей.
#[derive(Clone, Debug)]
pub enum OverlayMsg {
    Thinking,
    Advice { advice: Box<Advice>, legal: Legal, focus: Option<Focus> },
    Wait { focus: Option<Focus> },
}

/// Досье соперника, на которого стоит смотреть.
#[derive(Clone, Debug)]
pub struct Focus {
    pub seat: usize,
    pub stats: Stats,
}

pub struct Advisor {
    pub tx: Sender<ToAdvisor>,
    pub rx: Receiver<Reply>,
}

/// Запускает поток. `wake` вызывается после каждого ответа, чтобы окна перерисовались.
pub fn spawn(cfg: BrainConfig, overlay: Sender<OverlayMsg>, wake: impl Fn() + Send + 'static) -> Advisor {
    let (tx, inbox) = channel();
    let (reply, rx) = channel();
    std::thread::Builder::new()
        .name("advisor".into())
        .spawn(move || run(cfg, inbox, reply, overlay, wake))
        .expect("не удалось запустить поток подсказчика");
    Advisor { tx, rx }
}

fn run(
    cfg: BrainConfig,
    inbox: Receiver<ToAdvisor>,
    reply: Sender<Reply>,
    overlay: Sender<OverlayMsg>,
    wake: impl Fn(),
) {
    let mut brain = Brain::new(cfg);
    let mut dossier = Dossier::default();
    let mut last_focus: Option<usize> = None;
    let focus = |d: &Dossier, s: Option<usize>| s.map(|seat| Focus { seat, stats: d.seats[seat] });
    // Канал закрывается вместе с игрой, тогда поток завершается сам.
    while let Ok(msg) = inbox.recv() {
        match msg {
            ToAdvisor::Load(d) => dossier = *d,
            ToAdvisor::Event(e) => {
                dossier.observe(&e);
                if let PublicEvent::Action(a) = &e {
                    if a.paid > 0 && a.seat != crate::game::HERO {
                        last_focus = Some(a.seat);
                    }
                }
            }
            ToAdvisor::Turn { id, seed, view } => {
                let _ = overlay.send(OverlayMsg::Thinking);
                let advice = brain.advise(&view, &dossier, seed);
                last_focus = advice.focus.or(last_focus);
                let _ = overlay.send(OverlayMsg::Advice {
                    advice: Box::new(advice.clone()),
                    legal: view.legal,
                    focus: focus(&dossier, advice.focus),
                });
                if reply.send(Reply { id, advice }).is_err() {
                    return;
                }
                wake();
            }
            ToAdvisor::Wait { live, .. } => {
                last_focus = last_focus.filter(|&s| live[s]).or_else(|| (0..SEATS).find(|&s| s != crate::game::HERO && live[s]));
                let _ = overlay.send(OverlayMsg::Wait { focus: focus(&dossier, last_focus) });
                wake();
            }
        }
    }
}
