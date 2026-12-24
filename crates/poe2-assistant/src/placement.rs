//! Choice of the most advantageous slot for an item.
//!
//! PoB2 replaces a single slot at a time: for a ring (2 slots) or a
//! flask (5), the verdict depends on which one is replaced. Each is evaluated and the
//! best gain is kept.

use poe2_advisor::{Weights, score};
use poe2_model::Stats;
use poe2_pob::{PobEngine, PobError};

/// Result of the slot choice.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Chosen slot ("Ring 2"…).
    pub slot: String,
    /// Stats of the build to compare with: those of the character, with the flask or the
    /// charm of this slot switched on when PoB2 had it off.
    pub base: Stats,
    /// Stats of the build with the item in this slot.
    pub stats: Stats,
    /// Whether the item was given the runes or the anoint of the one it replaces.
    pub borrowed: bool,
    /// Score gain in the chosen slot.
    pub gain: f64,
    /// Gain in the other valid slots, in PoB2 order.
    pub alternatives: Vec<(String, f64)>,
}

/// Evaluates `raw_item` in each valid slot of `xml` and returns the best.
///
/// **Contract**: the engine is already on `xml` at the call (one load saved per
/// attempt); it is on it again on return, **success or failure**. At equal gain, the first
/// slot (PoB2 order) wins; a non-finite gain (NaN) never wins and
/// is not listed among the alternatives.
///
/// # Errors
///
/// [`PobError::NoCompatibleSlot`] if no slot fits, or any PoB2 error.
/// If the final reload fails when an attempt had already failed, the attempt's error
/// is returned; if only the reload fails, its error is (including
/// [`PobError::EngineCorrupted`]: unusable engine).
pub fn best_placement(
    engine: &PobEngine,
    xml: &str,
    raw_item: &str,
    base: &Stats,
    weights: &Weights,
) -> Result<Placement, PobError> {
    let tried = try_slots(engine, xml, raw_item, base, weights);
    let restored = engine.load_build_xml(xml, "base");
    let mut tried = tried?;
    restored?;
    let best = pick_best(&tried).ok_or(PobError::NoCompatibleSlot)?;
    let mut placement = tried.remove(best);
    placement.alternatives = tried
        .into_iter()
        .filter(|other| other.gain.is_finite())
        .map(|other| (other.slot, other.gain))
        .collect();
    Ok(placement)
}

/// Evaluates `raw_item` in `slot` only, under the contract of [`best_placement`].
///
/// # Errors
///
/// Any PoB2 error: the item is unknown or does not go in this slot, or the build cannot be put
/// back.
pub fn placement_in(
    engine: &PobEngine,
    xml: &str,
    raw_item: &str,
    slot: &str,
    base: &Stats,
    weights: &Weights,
) -> Result<Placement, PobError> {
    let tried = try_slot(engine, raw_item, slot, base, weights);
    engine.load_build_xml(xml, "base")?;
    tried
}

/// One attempt, on the engine as it is.
fn try_slot(
    engine: &PobEngine,
    raw_item: &str,
    slot: &str,
    base: &Stats,
    weights: &Weights,
) -> Result<Placement, PobError> {
    let base = if engine.switch_on(slot)? {
        engine.stats()?
    } else {
        *base
    };
    let borrowed = engine.equip_item_in(raw_item, slot)?;
    let stats = engine.stats()?;
    Ok(Placement {
        gain: score(&stats, &base, weights) - score(&base, &base, weights),
        slot: slot.to_owned(),
        base,
        stats,
        borrowed,
        alternatives: Vec::new(),
    })
}

/// One attempt per valid slot; the build is reloaded between two attempts (the first
/// starts from the engine already on `xml`).
fn try_slots(
    engine: &PobEngine,
    xml: &str,
    raw_item: &str,
    base: &Stats,
    weights: &Weights,
) -> Result<Vec<Placement>, PobError> {
    let mut tried = Vec::new();
    for (index, slot) in engine.item_slots(raw_item)?.into_iter().enumerate() {
        if index > 0 {
            engine.load_build_xml(xml, "base")?;
        }
        tried.push(try_slot(engine, raw_item, &slot, base, weights)?);
    }
    Ok(tried)
}

/// Index of the best finite gain; the first in case of a tie.
fn pick_best(tried: &[Placement]) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (index, one) in tried.iter().enumerate() {
        if one.gain.is_finite() && best.is_none_or(|b| one.gain > tried[b].gain) {
            best = Some(index);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tried(gains: &[f64]) -> Vec<Placement> {
        gains
            .iter()
            .enumerate()
            .map(|(i, gain)| Placement {
                slot: format!("Ring {}", i + 1),
                base: Stats::default(),
                stats: Stats::default(),
                gain: *gain,
                borrowed: false,
                alternatives: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn keeps_the_best_gain() {
        assert_eq!(pick_best(&tried(&[-0.2, 0.3, 0.1])), Some(1));
    }

    #[test]
    fn on_equal_gains_the_first_slot_wins() {
        assert_eq!(pick_best(&tried(&[0.1, 0.1])), Some(0));
    }

    #[test]
    fn a_non_finite_gain_never_wins() {
        assert_eq!(pick_best(&tried(&[f64::NAN, -1.0])), Some(1));
        assert_eq!(pick_best(&tried(&[f64::NAN])), None);
        assert_eq!(pick_best(&tried(&[])), None);
    }
}
