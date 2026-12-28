//! Сохранение: профиль (стек, досье) и история раздач. Всё лежит в папке pokerface_data рядом с программой.

use ai::Dossier;
use engine::{Action, ActionRec, Card, Chips, Hand, HandConfig, HandResult, SEATS};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Solo,
    Hints,
    Auto,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Solo, Mode::Hints, Mode::Auto];
    pub fn ru(self) -> &'static str {
        match self {
            Mode::Solo => "Играю сам",
            Mode::Hints => "С подсказками",
            Mode::Auto => "ИИ играет сам",
        }
    }
}

/// Совет ИИ на одном моём ходу и то, что я сделал.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdviceRec {
    /// Номер хода в `actions`.
    pub index: usize,
    pub advice: Action,
    pub label: String,
    pub taken: Action,
    pub followed: bool,
    pub win: f32,
    pub pot_odds: Option<f32>,
    /// EV совета и EV моего хода (если такой вариант считался), в фишках.
    pub ev_advice: f32,
    pub ev_taken: Option<f32>,
    pub bluff_prob: Option<f32>,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeatRec {
    pub name: String,
    pub stack: Chips,
    pub cards: Option<[Card; 2]>,
    /// Карты были открыты на вскрытии.
    pub shown: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandRecord {
    pub id: u64,
    /// Секунды с 1970 года, UTC.
    pub time: u64,
    pub table: String,
    pub mode: Mode,
    pub sb: Chips,
    pub bb: Chips,
    pub button: usize,
    pub seats: Vec<SeatRec>,
    /// Весь борд, даже если раздача закончилась раньше.
    pub board: [Card; 5],
    /// Сколько карт борда реально открыли.
    pub board_seen: usize,
    pub actions: Vec<ActionRec>,
    pub advice: Vec<AdviceRec>,
    pub result: HandResult,
    /// Мой результат в раздаче.
    pub my_net: Chips,
    /// Результат на той же колоде, если бы все мои решения принимал ИИ.
    pub ai_net: Chips,
}

impl HandRecord {
    pub fn followed(&self) -> bool {
        self.advice.iter().all(|a| a.followed)
    }
    /// Восстанавливает раздачу движком после первых `n` ходов.
    pub fn replay(&self, n: usize) -> Hand {
        let mut deck = Vec::with_capacity(52);
        let known: Vec<Card> =
            self.seats.iter().filter_map(|s| s.cards).flatten().chain(self.board).collect();
        let mut rest = (0..52).map(Card).filter(|c| !known.contains(c));
        for s in &self.seats {
            match s.cards {
                Some(c) => deck.extend(c),
                None => deck.extend([rest.next().unwrap(), rest.next().unwrap()]),
            }
        }
        deck.extend(self.board);
        let cfg = HandConfig { stacks: self.stacks(), button: self.button, sb: self.sb, bb: self.bb };
        let mut h = Hand::with_deck(&cfg, &deck);
        for a in self.actions.iter().take(n) {
            // Испорченная запись не должна ронять программу.
            if h.apply(a.action).is_err() {
                break;
            }
        }
        h
    }
    pub fn stacks(&self) -> [Chips; SEATS] {
        std::array::from_fn(|i| self.seats[i].stack)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub stack: Chips,
    pub table: usize,
    pub mode: Mode,
    pub hands: u64,
    pub rebuys: u32,
    pub dossier: Dossier,
}

/// Где хранить данные: рядом с exe, а если туда нельзя писать — в домашней папке.
pub fn data_dir() -> PathBuf {
    let writable = |dir: &Path| {
        fs::create_dir_all(dir).is_ok() && {
            let probe = dir.join(".probe");
            let ok = fs::write(&probe, b"").is_ok();
            let _ = fs::remove_file(probe);
            ok
        }
    };
    if let Some(d) = std::env::var_os("POKERFACE_DATA") {
        return d.into();
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("pokerface_data"))) {
        if writable(&d) {
            return d;
        }
    }
    let home = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME")).map_or(".".into(), PathBuf::from);
    let d = home.join("pokerface_data");
    let _ = fs::create_dir_all(&d);
    d
}

pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        Store { dir }
    }

    pub fn load_profile(&self) -> Option<Profile> {
        serde_json::from_slice(&fs::read(self.dir.join("profile.json")).ok()?).ok()
    }

    pub fn save_profile(&self, p: &Profile) -> Result<(), String> {
        // Через временный файл: обрыв записи не испортит профиль.
        let tmp = self.dir.join("profile.tmp");
        let bytes = serde_json::to_vec(p).map_err(|e| e.to_string())?;
        fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, self.dir.join("profile.json"))).map_err(|e| e.to_string())
    }

    pub fn load_history(&self) -> Vec<HandRecord> {
        let text = fs::read_to_string(self.dir.join("history.jsonl")).unwrap_or_default();
        text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    pub fn append(&self, r: &HandRecord) -> Result<(), String> {
        let mut line = serde_json::to_string(r).map_err(|e| e.to_string())?;
        line.push('\n');
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("history.jsonl"))
            .and_then(|mut f| f.write_all(line.as_bytes()))
            .map_err(|e| e.to_string())
    }

    /// Экспорт всей истории в hands.json. Возвращает полный путь.
    pub fn export(&self, hands: &[HandRecord]) -> Result<PathBuf, String> {
        #[derive(Serialize)]
        struct Export<'a> {
            hands: &'a [HandRecord],
            count: usize,
            my_total: Chips,
            ai_total: Chips,
        }
        let e = Export {
            hands,
            count: hands.len(),
            my_total: hands.iter().map(|h| h.my_net).sum(),
            ai_total: hands.iter().map(|h| h.ai_net).sum(),
        };
        let path = self.dir.join("hands.json");
        fs::write(&path, serde_json::to_vec_pretty(&e).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Начать заново. Старые файлы не удаляются, а получают суффикс с временем.
    pub fn archive(&self) -> Result<(), String> {
        let stamp = now();
        for f in ["profile.json", "history.jsonl"] {
            let p = self.dir.join(f);
            if p.exists() {
                fs::rename(&p, self.dir.join(format!("{stamp}_{f}"))).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
