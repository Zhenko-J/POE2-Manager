//! Reads a real filter: `cargo run -p poe2-filter --example summary -- <file.filter>`.
//! Says how many rules are found, and whether the file is written back byte for byte.

use std::{collections::BTreeMap, env, fs};

use poe2_filter::{Edit, Filter};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args().nth(1).ok_or("usage: summary <file.filter>")?;
    let text = fs::read_to_string(path)?;
    let filter = Filter::parse(&text);
    let hidden = filter.rules().iter().filter(|rule| rule.hidden).count();
    println!("{} rules, {hidden} hidden", filter.rules().len());
    println!("same bytes: {}", filter.edited(&BTreeMap::new()) == text);
    // The same looks written again: only the order of the lines may change.
    let edits: BTreeMap<String, Edit> = filter
        .rules()
        .iter()
        .map(|rule| {
            let look = Some(rule.look.clone());
            (rule.key.clone(), Edit { hidden: None, look })
        })
        .collect();
    let again = Filter::parse(&filter.edited(&edits));
    let same = filter.rules().iter().zip(again.rules());
    let same = same
        .filter(|(a, b)| a.look == b.look && a.conditions == b.conditions)
        .count();
    println!("same looks after writing them all: {same}");
    Ok(())
}
