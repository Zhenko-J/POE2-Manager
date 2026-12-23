//! Passive tree read from the loaded PoB2 build. Fixture: the Witch/Infernalist level 80
//! build, checked against its own XML (`<Spec nodes="...">`).
//!
//! Separate file: only one PoB2 engine per process.

use std::{collections::HashSet, path::PathBuf};

use poe2_model::{NodeKind, TreeNode};
use poe2_pob::PobEngine;

/// Node ids of the active spec, as saved in the fixture's XML.
fn xml_node_ids(xml: &str) -> Vec<u32> {
    let start = xml.find(" nodes=\"").expect("nodes attribute") + " nodes=\"".len();
    let end = start + xml[start..].find('"').expect("closing quote");
    xml[start..end]
        .split(',')
        .map(|id| id.parse().expect("node id"))
        .collect()
}

#[test]
#[ignore = "needs POB2_SRC (PoB2 src folder)"]
fn reads_the_allocated_nodes_and_the_drawable_tree_of_the_loaded_build() {
    let src = PathBuf::from(std::env::var("POB2_SRC").expect("POB2_SRC must be set"));
    let xml = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/witch-infernalist-lvl80.xml"),
    )
    .expect("fixture");
    let engine = PobEngine::start(&src).expect("PoB2 start");
    engine.load_build_xml(&xml, "tree").expect("build");

    let tree = engine.passive_tree().expect("tree");

    assert_eq!(tree.version, "1_0");
    assert_eq!(tree.class_name, "Witch");
    assert_eq!(tree.ascendancy.as_deref(), Some("Infernalist"));
    // Everything the XML allocates is allocated, ids ascending.
    let allocated: HashSet<u32> = tree.allocated.iter().copied().collect();
    for id in xml_node_ids(&xml) {
        assert!(allocated.contains(&id), "XML node {id} not allocated");
    }
    assert!(tree.allocated.windows(2).all(|pair| pair[0] < pair[1]));
    // The drawing holds the whole tree: thousands of nodes, all allocated ones among them.
    assert!(tree.nodes.len() > 1000, "{} nodes", tree.nodes.len());
    let by_id: std::collections::HashMap<u32, &poe2_model::TreeNode> =
        tree.nodes.iter().map(|node| (node.id, node)).collect();
    assert_eq!(by_id.len(), tree.nodes.len(), "node ids are unique");
    for id in &tree.allocated {
        assert!(
            by_id.contains_key(id),
            "allocated node {id} cannot be drawn"
        );
    }
    // Every picture a node or backdrop names is listed, once.
    let pictures: HashSet<&str> = tree.pictures.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(pictures.len(), tree.pictures.len());
    let mut with_icon = 0;
    for node in &tree.nodes {
        let art = &node.art;
        with_icon += usize::from(art.icon.is_some());
        for name in [&art.icon, &art.frame_on, &art.frame_off, &art.glow]
            .into_iter()
            .flatten()
        {
            assert!(pictures.contains(name.as_str()), "{name}");
        }
    }
    assert!(with_icon > 1000, "{with_icon} icons");
    assert!(tree.backdrops.iter().any(|b| b.picture == "BGTree"));
    assert!(
        tree.backdrops
            .iter()
            .any(|b| b.picture == "ClassesInfernalist")
    );
    // An arc is as far from both of its ends.
    let mut arcs = 0;
    for node in &tree.nodes {
        for curve in &node.curves {
            let distance = |n: &TreeNode| (n.x - curve.x).hypot(n.y - curve.y);
            let (a, b) = (distance(node), distance(by_id[&curve.to]));
            assert!((a - b).abs() < 1.0, "{}: {a} and {b}", node.name);
            arcs += 1;
        }
    }
    assert!(arcs > 500, "{arcs} arcs");
    // Links point to drawn nodes and are listed from both ends.
    for node in &tree.nodes {
        assert!(node.x.is_finite() && node.y.is_finite(), "{}", node.name);
        for link in &node.links {
            let other = by_id
                .get(link)
                .unwrap_or_else(|| panic!("{} links to a missing node", node.name));
            assert!(
                other.links.contains(&node.id),
                "{} -> {} is one way",
                node.name,
                other.name
            );
        }
    }
    // Only the spec's own ascendancy is drawn.
    assert!(
        tree.nodes
            .iter()
            .filter_map(|node| node.ascendancy.as_deref())
            .all(|name| name == "Infernalist")
    );
    assert!(tree.nodes.iter().any(|node| node.ascendancy.is_some()));
    // Kinds: the build has notables, a class start, and its ascendancy start.
    let kinds: HashSet<NodeKind> = tree.allocated.iter().map(|id| by_id[id].kind).collect();
    assert!(kinds.contains(&NodeKind::Notable));
    assert!(kinds.contains(&NodeKind::ClassStart));
    assert!(kinds.contains(&NodeKind::AscendancyStart));
    // Stat lines (`node.sd`): allocated notables say what they do, every line is text.
    let notable_stats: Vec<&TreeNode> = tree
        .allocated
        .iter()
        .map(|id| by_id[id])
        .filter(|node| node.kind == NodeKind::Notable && node.ascendancy.is_none())
        .collect();
    assert!(!notable_stats.is_empty());
    assert!(
        notable_stats.iter().all(|node| !node.stats.is_empty()),
        "a notable without stat lines: {:?}",
        notable_stats
            .iter()
            .find(|node| node.stats.is_empty())
            .map(|node| &node.name)
    );
    assert!(
        notable_stats
            .iter()
            .flat_map(|node| &node.stats)
            .all(|line| !line.trim().is_empty() && !line.contains('\n'))
    );
    // Points: PoB2's own counter excludes the free start nodes.
    let spent = u32::try_from(
        tree.allocated
            .iter()
            .filter(|id| {
                !matches!(
                    by_id[id].kind,
                    NodeKind::ClassStart | NodeKind::AscendancyStart
                )
            })
            .count(),
    )
    .expect("count");
    assert!(
        tree.points_used + tree.ascendancy_points_used <= spent && tree.points_used > 50,
        "{} + {} vs {spent}",
        tree.points_used,
        tree.ascendancy_points_used
    );
}
