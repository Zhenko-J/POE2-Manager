//! The passive skill tree of a build: which nodes are allocated, and the nodes
//! themselves (position, kind, links) so a caller can draw it. Plain values read
//! from PoB2; no logic.

/// What a tree node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// A small passive.
    Normal,
    /// A notable passive.
    Notable,
    /// A keystone.
    Keystone,
    /// A jewel socket.
    JewelSocket,
    /// The starting node of a class (free, never a point spent).
    ClassStart,
    /// The starting node of an ascendancy (free).
    AscendancyStart,
    /// A mastery node.
    Mastery,
}

/// A node of the tree, positioned in PoB2's tree coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeNode {
    /// PoB2's node id.
    pub id: u32,
    /// Display name.
    pub name: String,
    /// What kind of node it is.
    pub kind: NodeKind,
    /// Ascendancy the node belongs to (`Infernalist`), if it is an ascendancy node.
    /// The kind of such a node is still `Normal`, `Notable`… or `AscendancyStart`.
    pub ascendancy: Option<String>,
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
    /// Ids of the nodes this one is linked to (both directions are listed).
    pub links: Vec<u32>,
    /// The node's stat lines as PoB2 shows them (`node.sd`), empty for plain starts.
    pub stats: Vec<String>,
    /// Links drawn as an arc, among those this node declares.
    pub curves: Vec<LinkCurve>,
    /// How PoB2 draws it.
    pub art: NodeArt,
}

/// A link that follows a circle instead of a straight line.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkCurve {
    /// Node at the other end.
    pub to: u32,
    /// Centre of the circle, horizontally.
    pub x: f64,
    /// Centre of the circle, vertically.
    pub y: f64,
}

/// The pictures of a node, by name (see [`PassiveTree::pictures`]), with the size PoB2 gives
/// them: half their width, in tree coordinates.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeArt {
    /// Icon; for a jewel socket, nothing but the frame.
    pub icon: Option<String>,
    /// Half width of the icon.
    pub icon_size: f64,
    /// Frame once allocated.
    pub frame_on: Option<String>,
    /// Frame before.
    pub frame_off: Option<String>,
    /// Half width of the frame.
    pub frame_size: f64,
    /// Pattern behind notables and keystones, bright once allocated.
    pub glow: Option<String>,
    /// Half width of the pattern.
    pub glow_size: f64,
}

/// A picture behind the nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    /// Name of the picture.
    pub picture: String,
    /// Horizontal position of its centre.
    pub x: f64,
    /// Vertical position of its centre.
    pub y: f64,
    /// Half its width.
    pub width: f64,
    /// Half its height.
    pub height: f64,
    /// Rotation, in radians.
    pub angle: f64,
    /// Barely visible (the patterns in the middle of the groups).
    pub faint: bool,
}

/// Where PoB2 keeps a picture: a layer of a file of its tree folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreePicture {
    /// Name the nodes and backdrops use.
    pub name: String,
    /// File name.
    pub file: String,
    /// Layer, from 1.
    pub layer: u32,
    /// Part of the layer in use; 0: all of it.
    pub width: u32,
    /// See `width`.
    pub height: u32,
}

/// The passive tree of the active spec of a build.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PassiveTree {
    /// Tree version (`1_0`): node ids and positions only mean something within one
    /// version.
    pub version: String,
    /// Base class of the spec.
    pub class_name: String,
    /// Ascendancy of the spec, once chosen.
    pub ascendancy: Option<String>,
    /// Ids of the allocated nodes, ascending. Includes the free start nodes.
    pub allocated: Vec<u32>,
    /// Passive points spent outside the ascendancy (PoB2's own count: start nodes and
    /// granted passives excluded).
    pub points_used: u32,
    /// Ascendancy points spent (PoB2's own count).
    pub ascendancy_points_used: u32,
    /// Every node PoB2 draws for this spec: the main tree plus the spec's own
    /// ascendancy nodes.
    pub nodes: Vec<TreeNode>,
    /// Pictures behind the nodes, the furthest back first.
    pub backdrops: Vec<Backdrop>,
    /// Every picture the nodes and backdrops name. Empty when PoB2 has none for this version.
    pub pictures: Vec<TreePicture>,
}
