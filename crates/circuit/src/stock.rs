//! The factory schematics: drawn the way an engineer would, and each one
//! doing its job across the whole travel of its pots.

mod drive;
pub mod draw;
mod drums;
mod dynamics;
mod filter;
mod modulation;
mod passive;
mod valve;

use crate::model::Circuit;

/// A factory circuit.
#[derive(Clone, Debug)]
pub struct StockCircuit {
    /// Stable, saved in files.
    pub key: &'static str,
    pub title: &'static str,
    /// `"Passive" | "Drive" | "Filter" | "Valve" | "Modulation" |
    /// "Dynamics" | "Drum"`.
    pub category: &'static str,
    pub circuit: Circuit,
}

type Entry = (&'static str, &'static str, fn() -> Circuit);

const LIBRARY: [(&str, &[Entry]); 7] = [
    ("Passive", passive::LIST),
    ("Drive", drive::LIST),
    ("Filter", filter::LIST),
    ("Valve", valve::LIST),
    ("Modulation", modulation::LIST),
    ("Dynamics", dynamics::LIST),
    ("Drum", drums::LIST),
];

fn make(category: &'static str, &(key, title, draw): &Entry) -> StockCircuit {
    let mut circuit = draw();
    circuit.name = title.to_string();
    StockCircuit {
        key,
        title,
        category,
        circuit,
    }
}

/// Every factory circuit, grouped by category.
pub fn all() -> Vec<StockCircuit> {
    LIBRARY
        .iter()
        .flat_map(|(category, list)| list.iter().map(|e| make(category, e)))
        .collect()
}

/// One factory circuit by its key.
pub fn by_key(key: &str) -> Option<StockCircuit> {
    LIBRARY.iter().find_map(|(category, list)| {
        list.iter().find(|e| e.0 == key).map(|e| make(category, e))
    })
}
