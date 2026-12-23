//! Conversion of the plain Lua table returned by `poe2_passive_tree` (see `helpers.lua`)
//! into the typed [`PassiveTree`] of `poe2-model`.

use mlua::Table;
use poe2_model::{Backdrop, LinkCurve, NodeArt, NodeKind, PassiveTree, TreeNode, TreePicture};

use crate::PobError;

fn kind_from_label(label: &str) -> Result<NodeKind, PobError> {
    Ok(match label {
        "normal" => NodeKind::Normal,
        "notable" => NodeKind::Notable,
        "keystone" => NodeKind::Keystone,
        "jewel_socket" => NodeKind::JewelSocket,
        "class_start" => NodeKind::ClassStart,
        "ascendancy_start" => NodeKind::AscendancyStart,
        "mastery" => NodeKind::Mastery,
        other => {
            return Err(PobError::Lua(mlua::Error::runtime(format!(
                "unknown passive node kind `{other}` (PoB2 version not supported?)"
            ))));
        }
    })
}

/// Converts every entry of the list `name`; a missing list is empty.
fn list<T>(
    table: &Table,
    name: &str,
    convert: impl Fn(&Table) -> mlua::Result<T>,
) -> Result<Vec<T>, PobError> {
    let Some(entries) = table.get::<Option<Table>>(name)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .sequence_values::<Table>()
        .map(|entry| convert(&entry?))
        .collect::<Result<_, _>>()?)
}

fn art(entry: &Table) -> mlua::Result<NodeArt> {
    let size = |name: &str| Ok::<_, mlua::Error>(entry.get::<Option<f64>>(name)?.unwrap_or(0.0));
    Ok(NodeArt {
        icon: entry.get("icon")?,
        icon_size: size("icon_size")?,
        frame_on: entry.get("frame_on")?,
        frame_off: entry.get("frame_off")?,
        frame_size: size("frame_size")?,
        glow: entry.get("glow")?,
        glow_size: size("glow_size")?,
    })
}

fn ids(table: &Table) -> Result<Vec<u32>, PobError> {
    Ok(table.sequence_values::<u32>().collect::<Result<_, _>>()?)
}

/// Converts the table of `poe2_passive_tree`.
///
/// # Errors
///
/// [`PobError::Lua`] if a field has an unexpected type or a node kind is unknown.
pub(crate) fn tree_from_table(table: &Table) -> Result<PassiveTree, PobError> {
    let nodes_table: Table = table.get("nodes")?;
    let nodes = nodes_table
        .sequence_values::<Table>()
        .map(|entry| {
            let entry = entry?;
            let kind: String = entry.get("kind")?;
            Ok(TreeNode {
                id: entry.get("id")?,
                name: entry.get("name")?,
                kind: kind_from_label(&kind)?,
                ascendancy: entry.get("ascendancy")?,
                x: entry.get("x")?,
                y: entry.get("y")?,
                links: ids(&entry.get("links")?)?,
                stats: entry
                    .get::<Table>("stats")?
                    .sequence_values::<String>()
                    .collect::<Result<_, _>>()?,
                curves: list(&entry, "curves", |curve| {
                    Ok(LinkCurve {
                        to: curve.get("to")?,
                        x: curve.get("x")?,
                        y: curve.get("y")?,
                    })
                })?,
                art: art(&entry)?,
            })
        })
        .collect::<Result<Vec<_>, PobError>>()?;
    Ok(PassiveTree {
        version: table.get("version")?,
        class_name: table.get("class_name")?,
        ascendancy: table.get("ascendancy")?,
        allocated: ids(&table.get("allocated")?)?,
        points_used: table.get("points_used")?,
        ascendancy_points_used: table.get("ascendancy_points_used")?,
        nodes,
        backdrops: list(table, "backdrops", |entry| {
            Ok(Backdrop {
                picture: entry.get("picture")?,
                x: entry.get("x")?,
                y: entry.get("y")?,
                width: entry.get("width")?,
                height: entry.get("height")?,
                angle: entry.get("angle")?,
                faint: entry.get("faint")?,
            })
        })?,
        pictures: list(table, "pictures", |entry| {
            Ok(TreePicture {
                name: entry.get("name")?,
                file: entry.get("file")?,
                layer: entry.get("layer")?,
                width: entry.get("width")?,
                height: entry.get("height")?,
            })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use mlua::Lua;

    use super::*;

    fn eval(lua: &Lua, code: &str) -> Table {
        lua.load(code).eval().expect("test table")
    }

    #[test]
    fn converts_a_tree_with_an_ascendancy_node_and_links() {
        let lua = Lua::new();
        let table = eval(
            &lua,
            r#"return {
                version = "1_0", class_name = "Witch", ascendancy = "Infernalist",
                allocated = { 5, 9 }, points_used = 1, ascendancy_points_used = 0,
                nodes = {
                    { id = 5, name = "Start", kind = "class_start", x = 0.5, y = -2, links = { 9 },
                      stats = {} },
                    { id = 9, name = "Flame", kind = "notable", ascendancy = "Infernalist",
                      x = 10, y = 20, links = { 5 },
                      stats = { "+10 to Strength", "Burning" } },
                } }"#,
        );

        let tree = tree_from_table(&table).expect("tree");

        assert_eq!(tree.version, "1_0");
        assert_eq!(tree.ascendancy.as_deref(), Some("Infernalist"));
        assert_eq!(tree.allocated, [5, 9]);
        assert_eq!(tree.nodes[0].kind, NodeKind::ClassStart);
        assert_eq!(tree.nodes[0].ascendancy, None);
        assert_eq!(tree.nodes[1].kind, NodeKind::Notable);
        assert_eq!(tree.nodes[1].ascendancy.as_deref(), Some("Infernalist"));
        assert_eq!(tree.nodes[1].links, [5]);
        assert_eq!(tree.nodes[1].stats, ["+10 to Strength", "Burning"]);
        assert!(tree.nodes[0].stats.is_empty());
        assert!((tree.nodes[0].x - 0.5).abs() < f64::EPSILON);
    }

    #[test]
    fn rejects_an_unknown_node_kind_and_names_it() {
        let lua = Lua::new();
        let table = eval(
            &lua,
            r#"return { version = "1_0", class_name = "Witch", allocated = {}, points_used = 0,
                ascendancy_points_used = 0,
                nodes = { { id = 1, name = "X", kind = "wormhole", x = 0, y = 0, links = {}, stats = {} } } }"#,
        );

        let error = tree_from_table(&table).expect_err("unknown kind");

        assert!(error.to_string().contains("wormhole"), "{error}");
    }
}
