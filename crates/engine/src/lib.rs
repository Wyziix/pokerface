//! Движок No-Limit Hold'em: карты, оценка комбинаций, правила раздачи.
//! Наружу раздача отдаёт только `PlayerView` и `PublicEvent`: чужих карт и колоды там нет.

pub mod cards;
pub mod eval;
pub mod hand;
pub mod rng;

pub use cards::{card, parse_cards, Card};
pub use eval::{category, evaluate, Category};
pub use hand::{
    build_pots, Action, ActionRec, Hand, HandConfig, HandResult, Legal, PlayerView, Pot,
    PublicEvent, SeatView, Street,
};
pub use rng::Rng;

/// Максимум мест за столом.
pub const SEATS: usize = 6;
/// Фишки. i64, чтобы разности стеков не требовали приведения типов.
pub type Chips = i64;
