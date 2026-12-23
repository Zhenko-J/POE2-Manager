//! Passive tree of the live character against the target build's.
//!
//! Pure functions over two [`PassiveTree`]s read from PoB2. The result lists what to
//! allocate (target only), what to refund (live only) and what is shared, by node id
//! for drawing and by name for reading, plus the nodes and links to draw. Positions are
//! PoB2's own; nothing here is game data or a game formula.

use std::collections::{BTreeSet, HashMap, HashSet};

use poe2_model::{Backdrop, NodeArt, NodeKind, PassiveTree, TreeNode, TreePicture};
use serde::Serialize;

/// A node to draw.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawNode {
    /// PoB2 node id.
    pub id: u32,
    /// Display name.
    pub name: String,
    /// `normal`, `notable`, `keystone`, `jewel_socket`, `class_start`,
    /// `ascendancy_start` or `mastery`.
    pub kind: &'static str,
    /// Ascendancy the node belongs to, if any.
    pub ascendancy: Option<String>,
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
    /// The node's stat lines, as PoB2 shows them (for the hover card).
    pub stats: Vec<String>,
    /// Its pictures.
    pub art: DrawArt,
}

/// [`NodeArt`] for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawArt {
    icon: Option<String>,
    icon_size: f64,
    frame_on: Option<String>,
    frame_off: Option<String>,
    frame_size: f64,
    glow: Option<String>,
    glow_size: f64,
}

impl From<&NodeArt> for DrawArt {
    fn from(art: &NodeArt) -> Self {
        Self {
            icon: art.icon.clone(),
            icon_size: art.icon_size,
            frame_on: art.frame_on.clone(),
            frame_off: art.frame_off.clone(),
            frame_size: art.frame_size,
            glow: art.glow.clone(),
            glow_size: art.glow_size,
        }
    }
}

/// A link to draw.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawLink {
    /// One end: the smaller node id.
    pub from: u32,
    /// The other end.
    pub to: u32,
    /// Centre of the circle it follows; `None`: a straight line.
    pub centre: Option<[f64; 2]>,
}

/// A [`Backdrop`] for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawBackdrop {
    picture: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    angle: f64,
    faint: bool,
}

impl From<&Backdrop> for DrawBackdrop {
    fn from(backdrop: &Backdrop) -> Self {
        Self {
            picture: backdrop.picture.clone(),
            x: backdrop.x,
            y: backdrop.y,
            width: backdrop.width,
            height: backdrop.height,
            angle: backdrop.angle,
            faint: backdrop.faint,
        }
    }
}

/// A [`TreePicture`] for the page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawPicture {
    /// Tree version whose folder holds the file.
    pub version: String,
    /// Name the nodes and backdrops use.
    pub name: String,
    file: String,
    layer: u32,
    width: u32,
    height: u32,
}

/// The pictures of both trees, each name once. The target's own backdrops are only its
/// ascendancy's: the middle of the tree shows the live character.
fn art(live: &PassiveTree, target: &PassiveTree) -> (Vec<DrawBackdrop>, Vec<DrawPicture>) {
    let mut names = HashSet::new();
    let pictures = [live, target]
        .into_iter()
        .flat_map(|tree| tree.pictures.iter().map(move |picture| (tree, picture)))
        .filter(|(_, picture)| names.insert(picture.name.as_str()))
        .map(|(tree, picture): (_, &TreePicture)| DrawPicture {
            version: tree.version.clone(),
            name: picture.name.clone(),
            file: picture.file.clone(),
            layer: picture.layer,
            width: picture.width,
            height: picture.height,
        })
        .collect();
    let centre = |b: &Backdrop| (b.x, b.y);
    let known: Vec<_> = live.backdrops.iter().map(centre).collect();
    let backdrops = live
        .backdrops
        .iter()
        .chain(
            target
                .backdrops
                .iter()
                .filter(|b| !known.contains(&centre(b))),
        )
        .map(DrawBackdrop::from)
        .collect();
    (backdrops, pictures)
}

/// What one side of the diff changes, by name and count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct NodeChanges {
    /// Notables outside the ascendancy, by name.
    pub notables: Vec<String>,
    /// Keystones, by name.
    pub keystones: Vec<String>,
    /// Ascendancy nodes (any kind but the free start), by name.
    pub ascendancy: Vec<String>,
    /// Small passives outside the ascendancy.
    pub small: u32,
    /// Passive points this side changes, outside the ascendancy.
    pub points: u32,
    /// Ascendancy points this side changes.
    pub ascendancy_points: u32,
}

/// The tree comparison, ready for the page.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct TreeComparison {
    /// Tree version of the live character.
    pub version_live: String,
    /// Tree version of the target.
    pub version_target: String,
    /// The versions differ: node ids may mean different nodes, so the diff is unreliable.
    pub version_mismatch: bool,
    /// Ascendancy of the live character.
    pub ascendancy_live: Option<String>,
    /// Ascendancy of the target.
    pub ascendancy_target: Option<String>,
    /// Passive points spent by the live character (PoB2's count).
    pub points_live: u32,
    /// Passive points spent by the target.
    pub points_target: u32,
    /// Ascendancy points spent by the live character.
    pub ascendancy_points_live: u32,
    /// Ascendancy points spent by the target.
    pub ascendancy_points_target: u32,
    /// Node ids allocated by the target only.
    pub to_allocate: Vec<u32>,
    /// Node ids allocated by the live character only.
    pub to_refund: Vec<u32>,
    /// Node ids allocated by both.
    pub shared: Vec<u32>,
    /// What allocating `to_allocate` adds.
    pub allocate: NodeChanges,
    /// What refunding `to_refund` frees.
    pub refund: NodeChanges,
    /// Nodes to draw: those of both trees.
    pub nodes: Vec<DrawNode>,
    /// Links to draw.
    pub edges: Vec<DrawLink>,
    /// Pictures behind the nodes, the furthest back first.
    pub backdrops: Vec<DrawBackdrop>,
    /// Where to find every picture named above; empty: draw plain shapes.
    pub pictures: Vec<DrawPicture>,
}

fn kind_label(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Normal => "normal",
        NodeKind::Notable => "notable",
        NodeKind::Keystone => "keystone",
        NodeKind::JewelSocket => "jewel_socket",
        NodeKind::ClassStart => "class_start",
        NodeKind::AscendancyStart => "ascendancy_start",
        NodeKind::Mastery => "mastery",
    }
}

/// The free start nodes: no point is spent on them, so they are never listed or counted.
fn is_start(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::ClassStart | NodeKind::AscendancyStart)
}

/// What `ids` change, read through `nodes`. An id missing from `nodes` (a tree of another
/// version) is counted as a small passive: its kind is unknown.
fn changes(ids: &[u32], nodes: &HashMap<u32, &TreeNode>) -> NodeChanges {
    let mut out = NodeChanges::default();
    for id in ids {
        let Some(node) = nodes.get(id) else {
            out.small += 1;
            out.points += 1;
            continue;
        };
        if is_start(node.kind) {
            continue;
        }
        if node.ascendancy.is_some() {
            out.ascendancy.push(node.name.clone());
            out.ascendancy_points += 1;
            continue;
        }
        out.points += 1;
        match node.kind {
            NodeKind::Notable => out.notables.push(node.name.clone()),
            NodeKind::Keystone => out.keystones.push(node.name.clone()),
            _ => out.small += 1,
        }
    }
    for names in [&mut out.notables, &mut out.keystones, &mut out.ascendancy] {
        names.sort_unstable();
    }
    out
}

/// Links worth drawing: both ends known, same ascendancy (or both in the main tree), and
/// no link from a class start (PoB2 does not draw those either). Each link once, whichever
/// end lists it.
fn edges(nodes: &HashMap<u32, &TreeNode>, order: &[u32]) -> Vec<DrawLink> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in order {
        let node = nodes[id];
        for link in &node.links {
            let Some(other) = nodes.get(link) else {
                continue;
            };
            let drawn = node.id != other.id
                && node.ascendancy == other.ascendancy
                && node.kind != NodeKind::ClassStart
                && other.kind != NodeKind::ClassStart;
            let pair = [node.id.min(other.id), node.id.max(other.id)];
            if drawn && seen.insert(pair) {
                // Only the end that declares the link knows its curve.
                let curve = |from: &TreeNode, to: &TreeNode| {
                    from.curves
                        .iter()
                        .find(|curve| curve.to == to.id)
                        .map(|curve| [curve.x, curve.y])
                };
                out.push(DrawLink {
                    from: pair[0],
                    to: pair[1],
                    centre: curve(node, other).or_else(|| curve(other, node)),
                });
            }
        }
    }
    out
}

/// A single tree drawn like a comparison with itself: nothing to allocate or refund, every
/// allocated node `shared`. The page draws a character's tree with the comparison's code.
#[must_use]
pub fn single_tree(tree: &PassiveTree) -> TreeComparison {
    compare_trees(tree, tree)
}

/// Compares the trees of the live character and the target build.
#[must_use]
pub fn compare_trees(live: &PassiveTree, target: &PassiveTree) -> TreeComparison {
    let live_ids: BTreeSet<u32> = live.allocated.iter().copied().collect();
    let target_ids: BTreeSet<u32> = target.allocated.iter().copied().collect();
    let ids = |set: &BTreeSet<u32>| set.iter().copied().collect::<Vec<u32>>();
    let to_allocate = ids(&target_ids.difference(&live_ids).copied().collect());
    let to_refund = ids(&live_ids.difference(&target_ids).copied().collect());
    let shared = ids(&live_ids.intersection(&target_ids).copied().collect());

    // Live nodes first: for a node both trees know, the live copy is the one drawn.
    let mut order = Vec::new();
    let mut by_id: HashMap<u32, &TreeNode> = HashMap::new();
    for node in live.nodes.iter().chain(&target.nodes) {
        if let std::collections::hash_map::Entry::Vacant(slot) = by_id.entry(node.id) {
            slot.insert(node);
            order.push(node.id);
        }
    }

    let (backdrops, pictures) = art(live, target);
    TreeComparison {
        backdrops,
        pictures,
        version_live: live.version.clone(),
        version_target: target.version.clone(),
        version_mismatch: live.version != target.version,
        ascendancy_live: live.ascendancy.clone(),
        ascendancy_target: target.ascendancy.clone(),
        points_live: live.points_used,
        points_target: target.points_used,
        ascendancy_points_live: live.ascendancy_points_used,
        ascendancy_points_target: target.ascendancy_points_used,
        allocate: changes(&to_allocate, &by_id),
        refund: changes(&to_refund, &by_id),
        edges: edges(&by_id, &order),
        nodes: order
            .iter()
            .map(|id| {
                let node = by_id[id];
                DrawNode {
                    id: node.id,
                    name: node.name.clone(),
                    kind: kind_label(node.kind),
                    ascendancy: node.ascendancy.clone(),
                    x: node.x,
                    y: node.y,
                    stats: node.stats.clone(),
                    art: DrawArt::from(&node.art),
                }
            })
            .collect(),
        to_allocate,
        to_refund,
        shared,
    }
}

#[cfg(test)]
mod tests {
    use poe2_model::LinkCurve;

    use super::*;

    fn node(
        id: u32,
        name: &str,
        kind: NodeKind,
        ascendancy: Option<&str>,
        links: &[u32],
    ) -> TreeNode {
        TreeNode {
            id,
            name: name.to_owned(),
            kind,
            ascendancy: ascendancy.map(str::to_owned),
            x: f64::from(id) * 10.0,
            y: -f64::from(id),
            links: links.to_vec(),
            stats: vec![format!("stat of {name}")],
            curves: Vec::new(),
            art: NodeArt::default(),
        }
    }

    /// A small tree: start 1 - 2 - 3 (notable) - 4 (keystone) - 5, 6 small; ascendancy
    /// start 7 - 8 (ascendancy notable) - 9 (ascendancy small).
    fn nodes() -> Vec<TreeNode> {
        vec![
            node(1, "Witch Start", NodeKind::ClassStart, None, &[2]),
            node(2, "Mana", NodeKind::Normal, None, &[1, 3]),
            node(3, "Spark of Genius", NodeKind::Notable, None, &[2, 4]),
            node(4, "Chaos Inoculation", NodeKind::Keystone, None, &[3, 5, 6]),
            node(5, "Life", NodeKind::Normal, None, &[4]),
            node(6, "Fire", NodeKind::Normal, None, &[4]),
            node(
                7,
                "Infernalist Start",
                NodeKind::AscendancyStart,
                Some("Infernalist"),
                &[8, 2],
            ),
            node(
                8,
                "Flame Wall",
                NodeKind::Notable,
                Some("Infernalist"),
                &[7, 9],
            ),
            node(9, "Heat", NodeKind::Normal, Some("Infernalist"), &[8]),
        ]
    }

    fn tree(allocated: &[u32], points: u32, ascendancy_points: u32) -> PassiveTree {
        PassiveTree {
            version: "1_0".to_owned(),
            class_name: "Witch".to_owned(),
            ascendancy: Some("Infernalist".to_owned()),
            allocated: allocated.to_vec(),
            points_used: points,
            ascendancy_points_used: ascendancy_points,
            nodes: nodes(),
            backdrops: Vec::new(),
            pictures: Vec::new(),
        }
    }

    #[test]
    fn a_single_tree_has_every_allocated_node_shared_and_nothing_to_change() {
        let only = tree(&[1, 2, 3, 5], 3, 0);

        let drawn = single_tree(&only);

        assert_eq!(drawn.shared, only.allocated);
        assert!(drawn.to_allocate.is_empty() && drawn.to_refund.is_empty());
        assert_eq!(drawn.nodes.len(), only.nodes.len());
        assert_eq!((drawn.points_live, drawn.points_target), (3, 3));
    }

    #[test]
    fn splits_the_allocated_ids_into_to_allocate_to_refund_and_shared() {
        let live = tree(&[1, 2, 3, 5], 3, 0);
        let target = tree(&[1, 2, 3, 4, 6], 4, 0);

        let diff = compare_trees(&live, &target);

        assert_eq!(diff.shared, [1, 2, 3]);
        assert_eq!(diff.to_allocate, [4, 6]);
        assert_eq!(diff.to_refund, [5]);
    }

    #[test]
    fn names_notables_keystones_and_ascendancy_nodes_apart_and_counts_points() {
        let live = tree(&[1, 2, 5], 2, 0);
        let target = tree(&[1, 2, 3, 4, 6, 7, 8, 9], 5, 2);

        let diff = compare_trees(&live, &target);

        assert_eq!(diff.allocate.notables, ["Spark of Genius"]);
        assert_eq!(diff.allocate.keystones, ["Chaos Inoculation"]);
        assert_eq!(diff.allocate.ascendancy, ["Flame Wall", "Heat"]);
        assert_eq!(
            diff.allocate.small, 1,
            "Fire only: not the ascendancy small node"
        );
        assert_eq!(diff.allocate.points, 3, "notable, keystone, small");
        assert_eq!(diff.allocate.ascendancy_points, 2, "the start node is free");
        assert_eq!(diff.refund.small, 1);
        assert_eq!(diff.refund.points, 1);
        assert!(diff.refund.notables.is_empty() && diff.refund.ascendancy.is_empty());
    }

    #[test]
    fn reports_the_points_spent_on_each_side_and_the_ascendancies() {
        let live = tree(&[1, 2], 10, 2);
        let mut target = tree(&[1, 2], 12, 4);
        target.ascendancy = Some("Lich".to_owned());

        let diff = compare_trees(&live, &target);

        assert_eq!((diff.points_live, diff.points_target), (10, 12));
        assert_eq!(
            (diff.ascendancy_points_live, diff.ascendancy_points_target),
            (2, 4)
        );
        assert_eq!(diff.ascendancy_live.as_deref(), Some("Infernalist"));
        assert_eq!(diff.ascendancy_target.as_deref(), Some("Lich"));
        assert!(!diff.version_mismatch);
    }

    #[test]
    fn flags_trees_of_different_versions() {
        let live = tree(&[1], 0, 0);
        let mut target = tree(&[1], 0, 0);
        target.version = "0_4".to_owned();

        let diff = compare_trees(&live, &target);

        assert!(diff.version_mismatch);
        assert_eq!(
            (diff.version_live.as_str(), diff.version_target.as_str()),
            ("1_0", "0_4")
        );
    }

    #[test]
    fn draws_each_link_once_and_skips_class_start_and_cross_ascendancy_links() {
        let diff = compare_trees(&tree(&[1], 0, 0), &tree(&[1], 0, 0));

        assert_eq!(
            ends(&diff),
            [[2, 3], [3, 4], [4, 5], [4, 6], [7, 8], [8, 9]],
            "1-2 starts at the class start, 2-7 crosses into the ascendancy"
        );
    }

    fn ends(diff: &TreeComparison) -> Vec<[u32; 2]> {
        diff.edges.iter().map(|link| [link.from, link.to]).collect()
    }

    #[test]
    fn a_curved_link_keeps_its_centre_whichever_end_declares_it() {
        let mut live = tree(&[1], 0, 0);
        live.nodes[3].curves.push(LinkCurve {
            to: 3,
            x: 1.0,
            y: 2.0,
        });

        let diff = compare_trees(&live, &live);

        let centre = |from, to| {
            let link = diff.edges.iter().find(|l| (l.from, l.to) == (from, to));
            link.expect("link").centre
        };
        assert_eq!(centre(3, 4), Some([1.0, 2.0]));
        assert_eq!(centre(4, 5), None);
    }

    #[test]
    fn the_pictures_of_both_trees_are_listed_once_with_their_version() {
        let picture = |name: &str| TreePicture {
            name: name.to_owned(),
            file: "a.dds.zst".to_owned(),
            layer: 1,
            width: 0,
            height: 0,
        };
        let backdrop = |name: &str, x| Backdrop {
            picture: name.to_owned(),
            x,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            angle: 0.0,
            faint: false,
        };
        let mut live = tree(&[1], 0, 0);
        live.pictures = vec![picture("Witch"), picture("Ring")];
        live.backdrops = vec![backdrop("Witch", 0.0)];
        let mut target = tree(&[1], 0, 0);
        target.version = "2_0".to_owned();
        target.pictures = vec![picture("Ring"), picture("Lich")];
        target.backdrops = vec![backdrop("Lich", 0.0), backdrop("Lich", 9.0)];

        let diff = compare_trees(&live, &target);

        let names: Vec<_> = diff
            .pictures
            .iter()
            .map(|p| (p.name.as_str(), p.version.as_str()))
            .collect();
        assert_eq!(names, [("Witch", "1_0"), ("Ring", "1_0"), ("Lich", "2_0")]);
        let places: Vec<_> = diff.backdrops.iter().map(|b| b.x).collect();
        assert_eq!(places, [0.0, 9.0], "the middle shows the live character");
    }

    #[test]
    fn draws_the_nodes_of_both_trees_once_with_their_kind_labels() {
        let live = tree(&[1], 0, 0);
        let mut target = tree(&[1], 0, 0);
        target.nodes.push(node(
            10,
            "Only In Target",
            NodeKind::JewelSocket,
            None,
            &[2],
        ));

        let diff = compare_trees(&live, &target);

        assert_eq!(diff.nodes.len(), 10);
        let socket = diff.nodes.iter().find(|n| n.id == 10).expect("socket");
        assert_eq!(socket.kind, "jewel_socket");
        assert!(ends(&diff).contains(&[2, 10]));
        let flame = diff.nodes.iter().find(|n| n.id == 8).expect("flame");
        assert_eq!(flame.ascendancy.as_deref(), Some("Infernalist"));
    }

    #[test]
    fn counts_an_id_unknown_to_both_trees_as_a_small_passive() {
        let live = tree(&[1], 0, 0);
        let target = tree(&[1, 999], 0, 0);

        let diff = compare_trees(&live, &target);

        assert_eq!(diff.to_allocate, [999]);
        assert_eq!(diff.allocate.small, 1);
    }

    #[test]
    fn serialises_for_the_page() {
        let json = serde_json::to_value(compare_trees(&tree(&[1], 0, 0), &tree(&[1, 3], 1, 0)))
            .expect("json");

        assert_eq!(json["to_allocate"][0], 3);
        assert_eq!(json["allocate"]["notables"][0], "Spark of Genius");
        assert_eq!(json["nodes"][0]["kind"], "class_start");
    }

    #[test]
    fn drawn_nodes_carry_their_stat_lines_for_the_hover_card() {
        let live = tree(&[1, 2, 3], 2, 0);
        let target = tree(&[1, 2, 3], 2, 0);

        let comparison = compare_trees(&live, &target);

        let notable = comparison
            .nodes
            .iter()
            .find(|node| node.name == "Spark of Genius")
            .expect("notable");
        assert_eq!(notable.stats, ["stat of Spark of Genius"]);
    }
}
