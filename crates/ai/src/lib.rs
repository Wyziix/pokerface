//! Мозг подсказчика и боты. Крейт видит только `PlayerView` (свои карты и публичные данные)
//! и `PublicEvent`. Чужие карты и колода сюда не передаются.

pub mod bots;
pub mod brain;
pub mod combos;
pub mod dossier;
pub mod preflop;
pub mod range;

pub use bots::{bot_decide, Style, STYLES};
pub use brain::{Advice, Brain, BrainConfig, Option_};
pub use dossier::{Dossier, Read, Stats};
