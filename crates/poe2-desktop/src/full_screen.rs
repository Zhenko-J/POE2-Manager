//! A game in exclusive full screen hides every other window: a key of the app then seems dead. The
//! main window says what to change, where it can be read.

use tauri::{AppHandle, Emitter as _, Manager as _, UserAttentionType};

/// Event the main window shows the advice on.
const TOLD: &str = "game-in-full-screen";

/// A key was pressed over a game that hides the app: tells the main window, and makes its button
/// blink in the task bar.
pub fn tell(app: &AppHandle) {
    eprintln!("the game is in exclusive full screen: nothing can be shown over it");
    if let Err(error) = app.emit_to(crate::MAIN_WINDOW_LABEL, TOLD, ()) {
        eprintln!("cannot notify the main window: {error}");
    }
    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW_LABEL)
        && let Err(error) = window.request_user_attention(Some(UserAttentionType::Informational))
    {
        eprintln!("cannot call the player: {error}");
    }
}
