//! Commands of the Ask AI tab and its settings (ADR-0008). Optional: nothing is sent to anyone
//! before the player chose a provider and asked a question.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use poe2_advisor::Focus;
use poe2_ai::{
    AiError, Answer, Credential, Prompt, UreqAiTransport,
    chatgpt::{SignIn, USAGE_URL},
};
use poe2_assistant::{
    briefing::{Exchange, Facts, INSTRUCTIONS, message},
    tree_diff::TreeComparison,
    upgrade::SlotReport,
};

use crate::{
    SETUP_WAIT, Shared, ask_engine,
    engine::{Message, Request, VerdictView},
    secrets::{SecretStore, Secrets},
    settings::{AiProvider, SettingsStore},
    slot::Slot,
    stash::StashItem,
    win,
};

/// Time left to sign in, in the browser.
const SIGN_IN_TIME: Duration = Duration::from_secs(300);
/// Longest question.
const MAX_QUESTION: usize = 2_000;
/// Earlier exchanges sent again with a question.
const MAX_EARLIER: usize = 4;
/// Stash items described, the most useful first.
const MAX_STASH: usize = 15;
/// Longest key accepted: a pasted page must not become a header.
const MAX_KEY: usize = 400;

/// State of the assistant.
pub struct Ai {
    secrets: SecretStore,
    /// Upgrades already measured, for the build they belong to.
    measured: Mutex<Option<(String, Arc<Vec<SlotReport>>)>>,
    /// Number of the last sign-in: starting another one, or cancelling, ends the previous.
    sign_in: AtomicU64,
    /// One token renewal at a time: a used refresh token is dead.
    renewing: Mutex<()>,
}

impl Ai {
    /// `secrets`: path of the encrypted file.
    #[must_use]
    pub fn new(secrets: PathBuf) -> Self {
        Self {
            secrets: SecretStore::new(secrets),
            measured: Mutex::default(),
            sign_in: AtomicU64::new(0),
            renewing: Mutex::default(),
        }
    }

    /// What to ask `provider` with; renews the ChatGPT session when it ends soon.
    fn credential(&self, provider: AiProvider) -> Result<Credential, String> {
        let missing = || "No key or sign-in for this provider: add it in Settings".to_owned();
        let secrets = self.secrets.read()?;
        let key = match provider {
            AiProvider::Claude => secrets.claude.map(Credential::ClaudeKey),
            AiProvider::OpenAi => secrets.openai.map(Credential::OpenAiKey),
            AiProvider::Gemini => secrets.gemini.map(Credential::GeminiKey),
            AiProvider::ChatGpt => {
                let _one = self.renewing.lock().unwrap_or_else(PoisonError::into_inner);
                // Read again: another question may just have renewed it.
                let mut session = self.secrets.read()?.chatgpt.ok_or_else(missing)?;
                if session.must_renew() {
                    session = session
                        .renew(&UreqAiTransport::default())
                        .map_err(|error| match error {
                            AiError::Refused(_) => {
                                "Your ChatGPT sign-in has ended: sign in again in Settings"
                                    .to_owned()
                            }
                            other => other.to_string(),
                        })?;
                    self.secrets
                        .change(|secrets| secrets.chatgpt = Some(session.clone()))?;
                }
                Some(Credential::ChatGptToken(session.access_token().to_owned()))
            }
        };
        key.ok_or_else(missing)
    }
}

/// What the page shows: never a key.
#[derive(serde::Serialize)]
pub struct AiSettings {
    provider: Option<AiProvider>,
    claude: bool,
    openai: bool,
    gemini: bool,
    /// Email of the signed-in ChatGPT account.
    chatgpt: Option<String>,
    /// Why the saved keys could not be read.
    warning: Option<String>,
}

/// The chosen provider and which credentials exist.
#[tauri::command]
pub fn get_ai_settings(
    ai: tauri::State<'_, Arc<Ai>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> AiSettings {
    let (secrets, warning) = match ai.secrets.read() {
        Ok(secrets) => (secrets, None),
        Err(error) => (Secrets::default(), Some(error)),
    };
    AiSettings {
        provider: store.ai_provider(),
        claude: secrets.claude.is_some(),
        openai: secrets.openai.is_some(),
        gemini: secrets.gemini.is_some(),
        chatgpt: secrets.chatgpt.map(|session| session.email),
        warning,
    }
}

/// Chooses who answers; `None` turns the assistant off (saved keys stay).
#[tauri::command]
pub fn set_ai_provider(
    provider: Option<AiProvider>,
    store: tauri::State<'_, Arc<SettingsStore>>,
) -> Result<(), String> {
    store
        .set_ai_provider(provider)
        .map_err(|error| format!("{error:#}"))
}

/// A key as pasted, without the spaces around; `None` when empty.
fn clean_key(key: &str) -> Result<Option<String>, String> {
    let key = key.trim();
    if key.len() > MAX_KEY || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err("This does not look like an API key".to_owned());
    }
    Ok((!key.is_empty()).then(|| key.to_owned()))
}

/// Saves (or, when empty, forgets) the API key of `provider`.
#[tauri::command]
pub fn set_ai_key(
    provider: AiProvider,
    key: String,
    ai: tauri::State<'_, Arc<Ai>>,
) -> Result<(), String> {
    let key = clean_key(&key)?;
    match provider {
        AiProvider::Claude => ai.secrets.change(|secrets| secrets.claude = key),
        AiProvider::OpenAi => ai.secrets.change(|secrets| secrets.openai = key),
        AiProvider::Gemini => ai.secrets.change(|secrets| secrets.gemini = key),
        AiProvider::ChatGpt => Err("ChatGPT uses a sign-in, not a key".to_owned()),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| format!("the request failed: {error}"))?
}

/// Opens OpenAI's page in the browser and waits for the player to come back. Returns the
/// account's email.
#[tauri::command]
pub async fn sign_in_chatgpt(ai: tauri::State<'_, Arc<Ai>>) -> Result<String, String> {
    let ai = Arc::clone(ai.inner());
    blocking(move || {
        let attempt = ai.sign_in.fetch_add(1, Ordering::SeqCst) + 1;
        let words = |error: AiError| error.to_string();
        let host = ai.secrets.host_id()?;
        // Secrets nobody can open any more do not stand in the way of a new sign-in.
        let client = ai.secrets.read().unwrap_or_default().chatgpt_client;
        let sign_in = SignIn::start(&host, client).map_err(words)?;
        win::open_chatgpt_page(sign_in.url())?;
        let session = sign_in
            .finish(&UreqAiTransport::default(), SIGN_IN_TIME, || {
                ai.sign_in.load(Ordering::SeqCst) != attempt
            })
            .map_err(words)?;
        let email = session.email.clone();
        ai.secrets.change(|secrets| {
            secrets.chatgpt_client = Some(session.client_id().to_owned());
            secrets.chatgpt = Some(session);
        })?;
        Ok(email)
    })
    .await
}

/// Stops waiting for the browser.
#[tauri::command]
pub fn cancel_chatgpt_sign_in(ai: tauri::State<'_, Arc<Ai>>) {
    ai.sign_in.fetch_add(1, Ordering::SeqCst);
}

/// Forgets the ChatGPT session here and at OpenAI. Returns a warning when OpenAI did not
/// confirm.
#[tauri::command]
pub async fn sign_out_chatgpt(ai: tauri::State<'_, Arc<Ai>>) -> Result<Option<String>, String> {
    let ai = Arc::clone(ai.inner());
    blocking(move || {
        // A question being asked must not bring the session back.
        let _one = ai.renewing.lock().unwrap_or_else(PoisonError::into_inner);
        let session = ai.secrets.read()?.chatgpt;
        ai.secrets.change(|secrets| secrets.chatgpt = None)?;
        let confirmed =
            session.is_none_or(|session| session.revoke(&UreqAiTransport::default()));
        Ok((!confirmed).then(|| {
            "Signed out here, but OpenAI did not confirm: you can also disconnect POE2 Manager in your ChatGPT settings".to_owned()
        }))
    })
    .await
}

/// Opens the page where ChatGPT shows and limits what the app uses.
#[tauri::command]
pub fn open_chatgpt_usage() -> Result<(), String> {
    win::open_chatgpt_page(USAGE_URL)
}

fn verdict_words(verdict: Option<&VerdictView>) -> String {
    let Some(verdict) = verdict else {
        return "not compared".to_owned();
    };
    let percent = |value: Option<f64>| {
        value.map_or_else(
            || "not measured".to_owned(),
            |value| format!("{value:+.1}%"),
        )
    };
    format!(
        "in {}: damage {}, survival {}",
        verdict.slot,
        percent(verdict.damage_percent),
        percent(verdict.survival_percent)
    )
}

/// The item text on one line.
fn one_line(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("---"))
        .collect();
    lines.join("; ")
}

fn checked_note(text: &str, shown: &Message) -> String {
    let price = shown
        .price
        .as_ref()
        .map(|price| format!(" Price: {}.", price.headline))
        .unwrap_or_default();
    format!(
        "Last item the player checked in the game ({}): {}.{price}",
        verdict_words(shown.verdict.as_ref()),
        one_line(text)
    )
}

/// The items of the stash list that help the most.
fn stash_note(mut items: Vec<StashItem>) -> Option<String> {
    let gain = |item: &StashItem| item.verdict.as_ref().map_or(f64::MIN, |v| v.gain);
    items.sort_by(|a, b| gain(b).total_cmp(&gain(a)));
    let lines: Vec<String> = items
        .iter()
        .take(MAX_STASH)
        .map(|item| {
            let price = item
                .price
                .as_ref()
                .map_or("price unknown", |price| price.headline.as_str());
            format!(
                "- {} ({}; {price})",
                one_line(&item.text),
                verdict_words(item.verdict.as_ref())
            )
        })
        .collect();
    (!lines.is_empty()).then(|| {
        format!(
            "Items in the player's stash list, best first ({} in all):\n{}",
            items.len(),
            lines.join("\n")
        )
    })
}

fn tree_note(tree: &TreeComparison) -> String {
    let nodes: Vec<String> = tree
        .nodes
        .iter()
        .filter(|node| tree.shared.contains(&node.id))
        .filter(|node| {
            matches!(node.kind, "notable" | "keystone")
                || (node.ascendancy.is_some() && node.kind == "normal")
        })
        .map(|node| format!("- {}: {}", node.name, node.stats.join("; ")))
        .collect();
    format!(
        "Allocated notables, keystones and ascendancy passives:\n{}",
        nodes.join("\n")
    )
}

/// Measures every slot once per build; a slot that cannot be measured is left out.
async fn upgrades(
    ai: &Ai,
    slot: &Slot<Arc<Shared>>,
    slots: &[&'static str],
) -> Result<Arc<Vec<SlotReport>>, String> {
    let build = ask_engine(slot.clone(), Request::BuildId).await?;
    let known = |measured: &Option<(String, Arc<Vec<SlotReport>>)>| {
        measured
            .as_ref()
            .filter(|(id, _)| *id == build)
            .map(|(_, reports)| Arc::clone(reports))
    };
    if let Some(reports) = known(&ai.measured.lock().unwrap_or_else(PoisonError::into_inner)) {
        return Ok(reports);
    }
    let mut reports = Vec::new();
    for name in slots {
        let name = (*name).to_owned();
        let answer = ask_engine(slot.clone(), move |reply| Request::Upgrades {
            slot: name,
            focus: Focus::Balanced,
            reply,
        })
        .await;
        match answer {
            Ok(report) => reports.push(report),
            Err(error) => eprintln!("slot left out of the AI's facts: {error}"),
        }
    }
    let reports = Arc::new(reports);
    *ai.measured.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((build, Arc::clone(&reports)));
    Ok(reports)
}

/// Everything the AI is told, with the question.
async fn prepare(
    ai: &Ai,
    slot: Slot<Arc<Shared>>,
    question: &str,
    earlier: &[Exchange],
) -> Result<Prompt, String> {
    let question = question.trim();
    if question.is_empty() {
        return Err("Write a question first".to_owned());
    }
    if question.chars().count() > MAX_QUESTION {
        return Err(format!("Keep the question under {MAX_QUESTION} characters"));
    }
    let sheet = ask_engine(slot.clone(), Request::Sheet).await?;
    let comparison = ask_engine(slot.clone(), Request::Compare).await?;
    let tree = ask_engine(slot.clone(), Request::LiveTree).await?;
    let upgrades = upgrades(ai, &slot, &sheet.grid_slots).await?;
    let shared = {
        let slot = slot.clone();
        blocking(move || {
            slot.wait(SETUP_WAIT)
                .ok_or_else(|| "The app is still starting: try again".to_owned())
        })
        .await?
    };
    let mut notes = vec![tree_note(&tree)];
    {
        let shown = shared.shown();
        if let Some(message) = &shown.message
            && !shown.item_text.is_empty()
        {
            notes.push(checked_note(&shown.item_text, message));
        }
    }
    notes.extend(stash_note(shared.stash.items()));
    let facts = Facts {
        sheet: &sheet,
        comparison: comparison.as_ref(),
        upgrades: &upgrades,
        notes: &notes,
    };
    let earlier = &earlier[earlier.len().saturating_sub(MAX_EARLIER)..];
    Ok(Prompt {
        instructions: INSTRUCTIONS.to_owned(),
        input: message(&facts, earlier, question),
    })
}

/// The answer, as the page shows it.
#[derive(serde::Serialize)]
pub struct AiAnswer {
    text: String,
    /// Who answered.
    model: String,
}

/// Sends one question to the chosen provider.
#[tauri::command]
pub async fn ask_ai(
    question: String,
    earlier: Vec<Exchange>,
    ai: tauri::State<'_, Arc<Ai>>,
    store: tauri::State<'_, Arc<SettingsStore>>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<AiAnswer, String> {
    let provider = store
        .ai_provider()
        .ok_or("Choose who answers in Settings first")?;
    let ai = Arc::clone(ai.inner());
    let prompt = prepare(&ai, slot.inner().clone(), &question, &earlier).await?;
    let Answer { text, model } = blocking(move || {
        let credential = ai.credential(provider)?;
        poe2_ai::ask(&UreqAiTransport::default(), &credential, &prompt)
            .map_err(|error| error.to_string())
    })
    .await?;
    Ok(AiAnswer { text, model })
}

/// The same message, to paste into the player's own AI app. Nothing is sent.
#[tauri::command]
pub async fn get_ai_message(
    question: String,
    ai: tauri::State<'_, Arc<Ai>>,
    slot: tauri::State<'_, Slot<Arc<Shared>>>,
) -> Result<String, String> {
    let prompt = prepare(ai.inner(), slot.inner().clone(), &question, &[]).await?;
    Ok(format!("{}\n\n{}", prompt.instructions, prompt.input))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_trimmed_and_anything_else_is_refused() {
        assert_eq!(clean_key(" sk-1 \n"), Ok(Some("sk-1".to_owned())));
        assert_eq!(clean_key("  "), Ok(None));
        assert!(clean_key("two words").is_err());
        assert!(clean_key("sk\r\nX-Header: 1").is_err());
        assert!(clean_key(&"a".repeat(MAX_KEY + 1)).is_err());
    }

    #[test]
    fn the_stash_note_puts_the_best_item_first() {
        let item = |text: &str, gain: f64| StashItem {
            id: text.to_owned(),
            text: format!("{text}\n--------\n+1 to Life"),
            title: text.to_owned(),
            base: None,
            rarity: "rare".to_owned(),
            verdict: Some(VerdictView {
                slot: "Belt".to_owned(),
                best_of_several: false,
                damage: 0.0,
                damage_percent: None,
                survival: 1.0,
                survival_percent: Some(gain),
                gain,
            }),
            kind: "upgrade".to_owned(),
            notes: Vec::new(),
            build: String::new(),
            price: None,
        };

        let note = stash_note(vec![item("Small", 1.0), item("Big", 9.0)]).expect("note");

        assert!(note.contains(
            "(2 in all):\n- Big; +1 to Life (in Belt: damage not measured, survival +9.0%; price unknown)\n- Small"
        ), "{note}");
        assert_eq!(stash_note(Vec::new()), None);
    }
}
