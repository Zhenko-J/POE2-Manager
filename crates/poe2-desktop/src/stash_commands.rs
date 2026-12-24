//! Commands of the Stash tab.

use std::sync::{Arc, mpsc};

use poe2_advisor::{parse_item_header, stack_size};
use poe2_assistant::{
    market::{PriceState, has_reference_price},
    price_check::NOTHING_TO_SEARCH,
    trade::similar_search,
    upgrade::with_budget,
};

use crate::{
    Shared, ask_engine,
    engine::Request,
    price_commands::prices,
    prices::PriceRequest,
    settings::SettingsStore,
    slot::Slot,
    stash::{StashItem, StashStore},
    stash_tabs::{Spot, StashTab},
    tab_layouts::{Share, Slot as TabSlot},
    win,
};

const GONE: &str = "This item is no longer in the list";
const PRICES_STOPPED: &str = "The price search stopped: restart the app";

/// An item as the page shows it.
#[derive(serde::Serialize)]
pub struct ShownItem {
    #[serde(flatten)]
    item: StashItem,
    /// Its price is being searched: the mouse rests on it in the game.
    waiting: bool,
}

/// A tab as the page draws it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ShownTab {
    id: String,
    name: String,
    color: [u8; 3],
    /// Cells in a row; 0: the tab has a drawing of its own.
    columns: usize,
    rows: usize,
    /// Unix time it was last seen, in seconds.
    read: u64,
    /// Places that hold something the app does not know.
    unknown: Vec<ShownPlace>,
    /// Width of such a drawing for a height of 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    ratio: Option<f32>,
    /// Its places for items, when the app knows this tab.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slots: Vec<TabSlot>,
    /// Its parts, when the game shows one at a time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pages: Vec<ShownPage>,
}

/// Cells of a grid, or a place of another drawing.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(untagged)]
enum ShownPlace {
    Cells(Spot),
    Area(Share),
}

/// A part of a tab.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
struct ShownPage {
    id: String,
    name: String,
    /// Unix time an item was last seen there; 0: never.
    read: u64,
}

impl ShownTab {
    fn new(tab: StashTab, items: &[StashItem]) -> Self {
        let layout = tab.layout();
        let last = |page: &str| {
            let there = items.iter().filter(|item| {
                let place = item.place.as_ref().filter(|place| place.tab == tab.id);
                place.is_some_and(|place| place.page.as_deref() == Some(page))
            });
            there.map(|item| item.seen).max().unwrap_or(0)
        };
        let pages = layout.iter().flat_map(|layout| &layout.pages);
        let unknown = tab.unknown.iter().map(|spot| {
            let area = tab.area(*spot).map(ShownPlace::Area);
            area.unwrap_or(ShownPlace::Cells(*spot))
        });
        Self {
            pages: pages
                .map(|page| ShownPage {
                    id: page.id.clone(),
                    name: page.name.clone(),
                    read: last(&page.id),
                })
                .collect(),
            unknown: unknown.collect(),
            ratio: layout.map(|layout| layout.ratio),
            // Those of one part would be taken for those of all of them.
            slots: layout
                .filter(|layout| layout.pages.is_empty())
                .map(|layout| layout.slots.clone())
                .unwrap_or_default(),
            id: tab.id,
            name: tab.name,
            color: tab.color,
            columns: tab.columns,
            rows: tab.rows,
            read: tab.read,
        }
    }
}

/// The list as the page shows it.
#[derive(serde::Serialize)]
pub struct StashView {
    /// The items, the last added first.
    items: Vec<ShownItem>,
    /// The tabs seen in the game, the first seen first.
    tabs: Vec<ShownTab>,
    /// Whether checked items are added.
    saving: bool,
}

/// The saved items. Does not wait for the engine, which can be busy for seconds.
#[tauri::command]
pub fn get_stash(
    store: tauri::State<'_, Arc<SettingsStore>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> StashView {
    let searched = stash.searched();
    let shown = |mut item: StashItem| {
        // Before what its comparison says: it is about what could be read.
        item.notes.splice(0..0, item.warning());
        ShownItem {
            waiting: searched.as_ref() == Some(&item.id),
            item,
        }
    };
    let items = stash.items();
    let tabs = stash.tabs().into_iter();
    StashView {
        tabs: tabs.map(|tab| ShownTab::new(tab, &items)).collect(),
        items: items.into_iter().map(shown).collect(),
        saving: store.save_items(),
    }
}

/// The live character: an item compared with another one must be compared again.
#[tauri::command]
pub async fn get_build_id(slot: tauri::State<'_, Slot<Arc<Shared>>>) -> Result<String, String> {
    ask_engine(slot.inner().clone(), Request::BuildId).await
}

/// Turns the saving of checked items on or off.
#[tauri::command]
pub fn set_stash_saving(
    on: bool,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    store
        .set_save_items(on)
        .map_err(|error| format!("{error:#}"))
}

/// Forgets a tab the player no longer has, and its items.
#[tauri::command]
pub fn remove_stash_tab(
    id: String,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    stash.remove_tab(&id).map_err(|error| format!("{error:#}"))
}

/// Removes one item, or everything (`id` absent), the tabs too.
#[tauri::command]
pub fn remove_from_stash(
    id: Option<String>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    stash
        .remove(id.as_deref())
        .map_err(|error| format!("{error:#}"))
}

/// Compares one item again with the live character.
#[tauri::command]
pub async fn recheck_stash_item(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let (message, build) = ask_engine(slot.inner().clone(), move |reply| Request::Recheck {
        text,
        reply,
    })
    .await?;
    stash
        .set_verdict(&id, &message, &build)
        .map_err(|error| format!("{error:#}"))
}

/// Reads the price of one item again on poe.ninja. Returns whether poe.ninja has one:
/// magic and rare items are priced only by the player being on them in the game (ADR-0005, ADR-0022).
#[tauri::command]
pub async fn reprice_stash_item(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<bool, String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let header = parse_item_header(&text).map_err(|error| error.to_string())?;
    if !has_reference_price(&header) {
        return Ok(false);
    }
    let (slot, stash) = (slot.inner().clone(), Arc::clone(stash.inner()));
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Reference(header, stack_size(&text), reply))
            .map_err(|_| PRICES_STOPPED.to_owned())?;
        let line = answer.recv().map_err(|_| PRICES_STOPPED.to_owned())??;
        stash
            .set_price(&id, &line)
            .map(|()| line.state == PriceState::Known)
            .map_err(|error| format!("{error:#}"))
    })
    .await
    .map_err(|error| format!("price request failed: {error}"))?
}

/// Opens the search of similar items in the player's browser.
#[tauri::command]
pub async fn open_stash_search(
    id: String,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
    stash: tauri::State<'_, Arc<StashStore>>,
) -> Result<(), String> {
    let text = stash.text(&id).ok_or(GONE)?;
    let item = ask_engine(slot.inner().clone(), move |reply| Request::TradeItem {
        text,
        reply,
    })
    .await?;
    let search = similar_search(&item).ok_or(NOTHING_TO_SEARCH)?;
    open_search(slot.inner().clone(), search.query, None).await
}

/// Opens `query` on the trade site, in the player's browser and league. The app itself
/// sends nothing there; the link can only lead to the trade site.
pub async fn open_search(
    slot: Slot<Arc<Shared>>,
    query: serde_json::Value,
    max_exalted: Option<f64>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, answer) = mpsc::channel();
        prices(&slot)?
            .send(PriceRequest::Link(with_budget(query, max_exalted), reply))
            .map_err(|_| PRICES_STOPPED.to_owned())?;
        let url = answer.recv().map_err(|_| PRICES_STOPPED.to_owned())??;
        win::open_trade_search(&url)
    })
    .await
    .map_err(|error| format!("search request failed: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stash_tabs::ItemPlace;

    fn tab(layout: Option<&str>, unknown: usize) -> StashTab {
        StashTab {
            id: "t1".to_owned(),
            name: "Mine".to_owned(),
            read: 7,
            unknown: vec![Spot {
                column: unknown,
                row: 0,
                width: 1,
                height: 1,
            }],
            layout: layout.map(str::to_owned),
            ..StashTab::default()
        }
    }

    #[test]
    fn the_page_gets_what_it_needs_to_draw_a_tab() {
        let grid = StashTab {
            columns: 12,
            rows: 12,
            ..tab(None, 3)
        };
        let grid = serde_json::to_value(ShownTab::new(grid, &[])).expect("written");
        assert_eq!(grid["unknown"][0]["column"], 3);
        assert!(grid.get("slots").is_none() && grid.get("ratio").is_none());

        let currency = ShownTab::new(tab(Some("currency"), 40), &[]);
        let currency = serde_json::to_value(currency).expect("written");
        assert_eq!(
            (&currency["columns"], &currency["ratio"]),
            (&0.into(), &1.0.into())
        );
        let slots = currency["slots"].as_array().expect("its slots");
        assert_eq!((slots.len(), &slots[12]["item"]), (52, &"Chaos Orb".into()));
        assert_eq!(currency["unknown"][0]["x"], slots[40]["x"]);
        assert!(currency["unknown"][0].get("column").is_none());

        let waystone = StashItem {
            seen: 5,
            place: Some(ItemPlace {
                tab: "t1".to_owned(),
                page: Some("15".to_owned()),
                ..ItemPlace::default()
            }),
            ..StashItem::default()
        };
        let mut map = tab(Some("map"), 0);
        map.unknown.clear();
        let map = serde_json::to_value(ShownTab::new(map, &[waystone])).expect("written");
        assert!(
            map.get("slots").is_none(),
            "nothing says which part they are of"
        );
        assert_eq!(
            (&map["pages"][14]["name"], &map["pages"][14]["read"]),
            (&"XV".into(), &5.into())
        );
        assert_eq!(map["pages"][0]["read"], 0, "never opened");
    }
}
