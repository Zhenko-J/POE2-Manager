//! Passive tree comparison on the real PoB2 engine: the Witch Infernalist fixture against
//! a copy missing one allocated node.
//!
//! Separate file: one PoB2 engine per process.

use std::{collections::HashSet, path::PathBuf};

use poe2_assistant::{ItemEvaluator, tree_diff::compare_trees};
use poe2_model::{NodeKind, PassiveTree};

const FIXTURE: &str = "../poe2-pob/tests/fixtures/witch-infernalist-lvl80.xml";

/// An allocated notable or small passive outside the ascendancy with exactly one
/// allocated neighbour: removing it leaves every other node connected.
fn removable_leaf(tree: &PassiveTree) -> u32 {
    let allocated: HashSet<u32> = tree.allocated.iter().copied().collect();
    tree.nodes
        .iter()
        .filter(|node| allocated.contains(&node.id))
        .filter(|node| matches!(node.kind, NodeKind::Normal | NodeKind::Notable))
        .filter(|node| node.ascendancy.is_none())
        .find(|node| {
            node.links
                .iter()
                .filter(|id| allocated.contains(id))
                .count()
                == 1
        })
        .map(|node| node.id)
        .expect("the fixture has an allocated leaf")
}

fn without_node(xml: &str, id: u32) -> String {
    let start = xml.find(" nodes=\"").expect("nodes attribute") + " nodes=\"".len();
    let end = start + xml[start..].find('"').expect("closing quote");
    let kept: Vec<&str> = xml[start..end]
        .split(',')
        .filter(|candidate| *candidate != id.to_string())
        .collect();
    format!("{}{}{}", &xml[..start], kept.join(","), &xml[end..])
}

#[test]
#[ignore = "needs POB2_SRC (PoB2's src folder)"]
fn the_tree_diff_finds_exactly_the_removed_node() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let live_xml = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(FIXTURE))
        .expect("fixture");
    let mut evaluator = ItemEvaluator::start(&src, &live_xml).expect("start PoB2");
    let live = evaluator.passive_tree().expect("live tree");
    let leaf = removable_leaf(&live);
    let target_xml = without_node(&live_xml, leaf);

    let target = evaluator
        .with_other_build(&target_xml, &live_xml, |engine| engine.passive_tree())
        .expect("target tree");
    let diff = compare_trees(&live, &target);

    assert_eq!(
        evaluator.passive_tree().expect("live again"),
        live,
        "back on the live build"
    );
    assert_eq!(diff.to_refund, [leaf]);
    assert!(diff.to_allocate.is_empty());
    assert_eq!(diff.shared.len(), live.allocated.len() - 1);
    assert_eq!(diff.points_live, diff.points_target + 1);
    assert_eq!(diff.refund.points, 1);
    assert_eq!(diff.allocate.points, 0);
    assert!(!diff.version_mismatch);
    assert!(diff.nodes.len() > 1000 && !diff.edges.is_empty());
}
