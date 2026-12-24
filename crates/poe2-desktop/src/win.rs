//! Windows implementation of [`Platform`]: `SendInput` and the Win32 clipboard.
//!
//! The only module of the crate that contains `unsafe`. Each block states its invariants.
//! No reading of the game's process or files here (ADR-0003): one copy sent, the clipboard read,
//! the title and the edges of the window in front, a picture of what that window shows
//! (ADR-0015), one written command (ADR-0014).

#![allow(
    unsafe_code,
    reason = "Win32 calls (SendInput, clipboard, window in front); invariants documented in each block"
)]

use std::{os::windows::io::IntoRawHandle as _, path::Path, thread, time::Duration};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LocalFree, POINT, RECT},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap,
        CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HBITMAP, HDC,
        ReleaseDC, SRCCOPY, SelectObject,
    },
    Security::{
        Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    },
    System::{
        Console::{STD_ERROR_HANDLE, SetStdHandle},
        DataExchange::{
            CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
        },
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC, MAPVK_VSC_TO_VK, MapVirtualKeyW,
        SendInput, VK_C, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_LEFT, VK_LSHIFT, VK_LWIN, VK_MENU,
        VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_RSHIFT, VK_RWIN, VK_SHIFT, VkKeyScanW,
    },
    UI::{
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState, ShellExecuteW},
        WindowsAndMessaging::{
            FindWindowW, GWL_EXSTYLE, GetClassNameW, GetClientRect, GetForegroundWindow,
            GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
            HWND_TOPMOST, MB_ICONERROR, MB_OK, MessageBoxW, SW_HIDE, SW_SHOWNORMAL, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
            WS_EX_TRANSPARENT,
        },
    },
};

use poe2_assistant::MAX_ITEM_BYTES;
use poe2_screen::Picture;

use crate::{capture::Platform, hotkey::Held};

/// Windows did not send the keys to the game.
const BLOCKED: &str = "Windows blocked the key: press again";

/// Clipboard format "UTF-16 text" (`CF_UNICODETEXT`).
const CF_UNICODETEXT: u32 = 13;

/// Windows clipboard and keyboard.
pub struct WinPlatform {
    /// What is held with the hotkey: Shift is released virtually before sending Ctrl+C.
    pub held: Held,
}

/// `text` as Windows reads it.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn key_event(vk: u16, flags: u32) -> INPUT {
    // A game can read the place of the key instead of its number: give both, as a keyboard does.
    // SAFETY: no pointer argument.
    let place = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: u16::try_from(place).unwrap_or(0),
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Events (key, release?) of the "copy": only "C" when Ctrl is held
/// (`shift_to_release` = `None`); otherwise releases the held Shifts (left and/or right, with their
/// own code), then a full Ctrl+C. They are not pressed again: nothing says that they are still under
/// the player's finger, and a Shift that stays down changes what every click does. The next press
/// of the same key comes without them (`Keys::expect_again`).
fn copy_events(shift_to_release: Option<&[u16]>) -> Vec<(u16, bool)> {
    let Some(shifts) = shift_to_release else {
        return vec![(VK_C, false), (VK_C, true)];
    };
    let mut events: Vec<(u16, bool)> = shifts.iter().map(|vk| (*vk, true)).collect();
    events.extend([
        (VK_CONTROL, false),
        (VK_C, false),
        (VK_C, true),
        (VK_CONTROL, true),
    ]);
    events
}

/// After a partial `SendInput`: releases C and Ctrl so that no key is left stuck.
fn release_injected_keys(size: i32) {
    let inputs = [
        key_event(VK_C, KEYEVENTF_KEYUP),
        key_event(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: `inputs` is an initialised array of 2 valid `INPUT`s, alive during the call;
    // the count (2) and the element size match the array. Result ignored: this is a
    // best-effort cleanup, the original error is already returned to the caller.
    let _ = unsafe { SendInput(2, inputs.as_ptr(), size) };
}

/// Whether the key of this number is held.
#[must_use]
pub fn is_key_down(number: u32) -> bool {
    u16::try_from(number).is_ok_and(is_down)
}

/// State of a key (high bit).
fn is_down(vk: u16) -> bool {
    // SAFETY: keyboard state read, no pointer argument.
    let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
    state < 0
}

impl Platform for WinPlatform {
    fn clipboard_sequence(&self) -> u32 {
        // SAFETY: function without argument or shared state; returns 0 if the window
        // station is not accessible.
        unsafe { GetClipboardSequenceNumber() }
    }

    fn send_copy(&self) -> Result<(), String> {
        // Ctrl+<key> hotkey: Ctrl is held, only "C" is sent. Shift+<key> hotkey:
        // Shift is released virtually, then Ctrl+C (the game must not see Ctrl+Shift+C).
        let shifts: Vec<u16> = [VK_LSHIFT, VK_RSHIFT]
            .into_iter()
            .filter(|vk| is_down(*vk))
            .collect();
        let inputs: Vec<INPUT> =
            copy_events((self.held != Held::Ctrl).then_some(shifts.as_slice()))
                .into_iter()
                .map(|(vk, up)| key_event(vk, if up { KEYEVENTF_KEYUP } else { 0 }))
                .collect();
        let count = u32::try_from(inputs.len()).map_err(|_| "too many input events".to_owned())?;
        let size = i32::try_from(std::mem::size_of::<INPUT>())
            .map_err(|_| "invalid INPUT size".to_owned())?;
        // Looked at last. Without Ctrl, a lone "C" would open a panel of the game: nothing is sent.
        // Shift can be gone already, the copy is then the same.
        if self.held == Held::Ctrl && !is_down(VK_CONTROL) {
            return Err("Released too soon: hold Ctrl a little longer".to_owned());
        }
        // SAFETY: `inputs` is an initialised vector of `count` valid `INPUT`s, alive during
        // the call; the count and the element size match the vector.
        let sent = unsafe { SendInput(count, inputs.as_ptr(), size) };
        if sent == count {
            Ok(())
        } else {
            if sent > 0 {
                release_injected_keys(size);
            }
            eprintln!("Windows took {sent} of {count} key events");
            Err(BLOCKED.to_owned())
        }
    }

    fn read_text(&self) -> Result<Option<String>, String> {
        /// A clipboard manager or the game itself can hold it for an instant after a copy.
        const TRIES: usize = 10;
        const PAUSE: Duration = Duration::from_millis(20);
        let mut open = false;
        for _ in 0..TRIES {
            // SAFETY: OpenClipboard(null) associates the clipboard with the current task;
            // every path below closes it (CloseClipboard) before returning.
            open = unsafe { OpenClipboard(std::ptr::null_mut()) } != 0;
            if open {
                break;
            }
            thread::sleep(PAUSE);
        }
        if !open {
            return Err("Another program holds the clipboard: press again".to_owned());
        }
        let result = read_unicode_text();
        // SAFETY: the clipboard was opened above by this thread.
        unsafe { CloseClipboard() };
        result
    }

    fn wait(&self, duration: Duration) {
        thread::sleep(duration);
    }
}

/// The clipboard holds something else than an item.
pub const NOT_READ: &str = "This is not an item the app can read";

/// Reads `CF_UNICODETEXT`. Called with the clipboard open. Read bounded to
/// `MAX_ITEM_BYTES` according to the real size of the memory block.
fn read_unicode_text() -> Result<Option<String>, String> {
    // SAFETY: clipboard opened by the caller; returns a handle owned by the
    // system (do not free) or null if the format is absent.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return Ok(None);
    }
    // SAFETY: `handle` is a valid memory handle provided by GetClipboardData.
    let bytes = unsafe { GlobalSize(handle) };
    let max_units = usize::try_from(MAX_ITEM_BYTES).unwrap_or(usize::MAX) / 2;
    if bytes == 0 {
        return Ok(None);
    }
    let available = bytes / 2;
    // SAFETY: same handle; GlobalLock returns a pointer valid until GlobalUnlock.
    let ptr = unsafe { GlobalLock(handle) }.cast::<u16>();
    if ptr.is_null() {
        return Err(NOT_READ.to_owned());
    }
    let limit = available.min(max_units + 1);
    // SAFETY: the locked block contains `available` u16 units (size given by
    // GlobalSize / 2); `limit <= available`; the slice does not outlive GlobalUnlock.
    let units = unsafe { std::slice::from_raw_parts(ptr, limit) };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    let text = String::from_utf16(&units[..end]);
    // SAFETY: unlocks the lock taken above; `units` is no longer used.
    unsafe { GlobalUnlock(handle) };
    match text {
        Err(_) => Err(NOT_READ.to_owned()),
        Ok(_) if end > max_units => Err(NOT_READ.to_owned()),
        Ok(text) => Ok(Some(text)),
    }
}

/// Opens a trade site search in the player's default browser.
///
/// # Errors
///
/// `url` is not a link built by [`poe2_market::trade_search_url`], or Windows could not
/// open it.
pub fn open_trade_search(url: &str) -> Result<(), String> {
    if !url.starts_with(poe2_market::TRADE_SEARCH_PREFIX) {
        return Err("not a trade site search".to_owned());
    }
    open_in_browser(url)
}

/// Opens OpenAI's sign-in page or the ChatGPT usage page in the player's browser.
///
/// # Errors
///
/// `url` is neither of them, or Windows could not open it.
pub fn open_chatgpt_page(url: &str) -> Result<(), String> {
    let sign_in = url
        .strip_prefix(poe2_ai::chatgpt::AUTHORIZE_URL)
        .is_some_and(|rest| rest.starts_with('?'));
    if !sign_in && url != poe2_ai::chatgpt::USAGE_URL {
        return Err("not a ChatGPT page".to_owned());
    }
    open_in_browser(url)
}

/// Opens the page Path of Building 2 is downloaded from.
///
/// # Errors
///
/// Windows could not open it.
pub fn open_pob_page() -> Result<(), String> {
    open_in_browser(
        "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases/latest",
    )
}

/// Private on purpose: each caller checks which addresses it accepts.
fn open_in_browser(url: &str) -> Result<(), String> {
    /// `ShellExecuteW` reports success with a value above 32.
    const LAST_ERROR_CODE: isize = 32;
    if BENCH_TITLE.is_some() {
        eprintln!("browser: {url}");
        return Ok(());
    }
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both buffers are NUL-terminated and alive during the call; the parent window,
    // parameters and folder may be null.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if code > LAST_ERROR_CODE {
        Ok(())
    } else {
        Err(format!("Windows could not open the browser (code {code})"))
    }
}

/// Encrypts `data` so that only this Windows account can read it back (DPAPI, what the Windows
/// credential store uses).
///
/// # Errors
///
/// Windows refused.
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, true)
}

/// Reads back what [`protect`] wrote.
///
/// # Errors
///
/// Another account wrote it, or it is damaged.
pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, false)
}

fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "too long to encrypt".to_owned())?,
        // The two functions only read their input, although the type is mutable.
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // SAFETY: `input` describes `data`, alive during the call; `output` is writable; every other
    // pointer may be null.
    let done = unsafe {
        if encrypt {
            CryptProtectData(
                &raw const input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        } else {
            CryptUnprotectData(
                &raw const input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &raw mut output,
            )
        }
    };
    if done == 0 || output.pbData.is_null() {
        return Err(format!(
            "Windows cannot {} the saved keys: {}",
            if encrypt { "encrypt" } else { "read" },
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: on success Windows gives a buffer of `cbData` bytes, freed once with `LocalFree`.
    unsafe {
        let copy = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

/// Edges of a window, in pixels of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Title of the made-up game, in a build for `tools/overlay-bench`: no other copy of the app takes
/// it for the real one, and no page opens in the browser of whoever runs the bench.
const BENCH_TITLE: Option<&str> = option_env!("POE2_BENCH_TITLE");
/// Title of the game's window, the same in every language.
const GAME_TITLE: &str = match BENCH_TITLE {
    Some(title) => title,
    None => "Path of Exile 2",
};

/// Whether the game runs, in front or not.
pub fn game_is_open() -> bool {
    let title = wide(GAME_TITLE);
    // SAFETY: the title is NUL-terminated and alive during the call; the class may be null.
    !unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) }.is_null()
}

/// Folder Path of Building 2 says it was installed in: the place its own launcher reads.
pub fn installed_pob() -> Option<std::path::PathBuf> {
    let key = wide(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Path of Building Community (PoE2)",
    );
    let name = wide("InstallLocation");
    let mut text = [0_u16; 1024];
    let mut size = u32::try_from(std::mem::size_of_val(&text)).ok()?;
    // SAFETY: the names are NUL-terminated and the buffer is given with its size in bytes; all are
    // alive during the call, and the kind of the value may be null.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    let end = text.iter().position(|unit| *unit == 0)?;
    let folder = String::from_utf16_lossy(&text[..end]);
    let folder = folder.trim().trim_matches('"');
    (status == 0 && !folder.is_empty()).then(|| std::path::PathBuf::from(folder))
}

/// The game's window, when it is the one in front.
fn game_window() -> Option<HWND> {
    let mut title = [0_u16; 64];
    // SAFETY: no pointer is kept; the title buffer is given with its own length. A window
    // closed meanwhile makes the call fail (0).
    let (window, written) = unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let length = i32::try_from(title.len()).unwrap_or(0);
        (window, GetWindowTextW(window, title.as_mut_ptr(), length))
    };
    let written = usize::try_from(written).unwrap_or(0);
    let named = String::from_utf16_lossy(&title[..written]).trim() == GAME_TITLE;
    (named && !is_folder(window)).then_some(window)
}

/// Whether `window` is one of the file explorer: it has the name of the folder it shows, and the
/// game's own can be open.
fn is_folder(window: HWND) -> bool {
    let mut class = [0_u16; 32];
    // SAFETY: the buffer is given with its own length, and no pointer is kept. A window closed
    // meanwhile makes the call fail (0).
    let written = unsafe {
        let length = i32::try_from(class.len()).unwrap_or(0);
        GetClassNameW(window, class.as_mut_ptr(), length)
    };
    let written = usize::try_from(written).unwrap_or(0);
    ["CabinetWClass", "ExploreWClass"]
        .contains(&String::from_utf16_lossy(&class[..written]).as_str())
}

/// The window of the game when it is the one in front.
#[must_use]
pub fn game_in_front() -> Option<Frame> {
    let window = game_window()?;
    let mut edges = RECT::default();
    // SAFETY: `edges` is a valid RECT alive during the call.
    let found = unsafe { GetWindowRect(window, &raw mut edges) != 0 };
    found.then_some(Frame {
        left: edges.left,
        top: edges.top,
        right: edges.right,
        bottom: edges.bottom,
    })
}

/// Whether the game runs as administrator and the app does not: Windows then drops, without a
/// word, every key the app sends to it. Only the rights of its process are asked.
#[must_use]
pub fn game_is_out_of_reach() -> bool {
    let Some(window) = game_window() else {
        return false;
    };
    let mut number = 0;
    // SAFETY: `number` is valid during the call. The process handle, null when refused, is
    // closed once. `GetCurrentProcess` gives a constant that is never closed.
    unsafe {
        GetWindowThreadProcessId(window, &raw mut number);
        let game = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, number);
        if game.is_null() {
            return false;
        }
        // A process with more rights than ours does not even let its rights be read.
        let above = is_elevated(game).unwrap_or(true);
        CloseHandle(game);
        above && is_elevated(GetCurrentProcess()) == Some(false)
    }
}

/// Whether `process` runs as administrator; `None`: Windows does not say.
fn is_elevated(process: HANDLE) -> Option<bool> {
    let mut token: HANDLE = std::ptr::null_mut();
    let mut answer = TOKEN_ELEVATION::default();
    let size = u32::try_from(std::mem::size_of::<TOKEN_ELEVATION>()).ok()?;
    let mut written = 0;
    // SAFETY: `process` is a live handle; the token is closed once; `answer` has the size given.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &raw mut token) == 0 {
            return None;
        }
        let read = GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut answer).cast(),
            size,
            &raw mut written,
        );
        CloseHandle(token);
        (read != 0).then_some(answer.TokenIsElevated != 0)
    }
}

/// Whether the program in front has the whole screen to itself: no window can stand over it.
#[must_use]
pub fn is_exclusive_full_screen() -> bool {
    let mut state = 0;
    // SAFETY: `state` is valid during the call.
    let failed = unsafe { SHQueryUserNotificationState(&raw mut state) } < 0;
    !failed && state == QUNS_RUNNING_D3D_FULL_SCREEN
}

/// Shows a window over the game and leaves the keyboard to the game: Tauri's own `show` asks for
/// the front.
pub fn show_over_game(window: HWND) {
    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
    // SAFETY: no pointer; a window closed meanwhile makes the call fail.
    if unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, flags) } == 0 {
        eprintln!("cannot show a window: {}", std::io::Error::last_os_error());
    }
}

/// Hides a window shown by [`show_over_game`].
pub fn hide_from_game(window: HWND) {
    // SAFETY: no pointer; the answer only tells whether it was visible.
    unsafe { ShowWindow(window, SW_HIDE) };
}

/// Lets the clicks on `window` go to the game under it, or not. The window is layered already:
/// `set_ignore_cursor_events` made it so.
pub fn let_clicks_through(window: HWND, through: bool) {
    let mark = WS_EX_TRANSPARENT as isize;
    // SAFETY: no pointer; only one flag of the style changes.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let wanted = if through { style | mark } else { style & !mark };
        if wanted != style {
            SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
        }
    }
}

/// Writes what the app reports to `file` from now on: the released app has no console, and
/// "it does not work" says nothing. Started again when it grows too long.
///
/// # Errors
///
/// The file cannot be written, or Windows refused.
pub fn report_to(file: &Path) -> std::io::Result<()> {
    const LONGEST: u64 = 256 * 1024;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let long = std::fs::metadata(file).is_ok_and(|about| about.len() > LONGEST);
    if long {
        std::fs::remove_file(file)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    // SAFETY: the handle is a file open for writing, never closed: it serves until the end.
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// `text` without the folder of the player's account, which holds their name: they may send the
/// report to somebody.
fn without_name(text: &str, home: Option<&str>) -> String {
    home.filter(|home| home.len() > 3).map_or_else(
        || text.to_owned(),
        |home| text.replace(home, "%USERPROFILE%"),
    )
}

/// Writes a line of the report ([`report_to`]).
pub fn report(text: &str) {
    let home = std::env::var("USERPROFILE").ok();
    std::eprintln!("{}", without_name(text, home.as_deref()));
}

/// Where the game draws, without its title bar, when it is in front.
#[must_use]
pub fn game_drawing() -> Option<Frame> {
    let window = game_window()?;
    let (mut edges, mut corner) = (RECT::default(), POINT::default());
    // SAFETY: both are valid and alive during the calls.
    let found = unsafe {
        GetClientRect(window, &raw mut edges) != 0 && ClientToScreen(window, &raw mut corner) != 0
    };
    (found && edges.right > 0 && edges.bottom > 0).then_some(Frame {
        left: corner.x,
        top: corner.y,
        right: corner.x + edges.right,
        bottom: corner.y + edges.bottom,
    })
}

/// Device contexts and bitmap of one picture of the screen, given back on drop.
struct Copying {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
}

impl Drop for Copying {
    fn drop(&mut self) {
        // SAFETY: each handle was obtained by `picture_of`, is given back once, and a null one
        // is accepted (the call then fails without effect).
        unsafe {
            DeleteObject(self.bitmap);
            DeleteDC(self.memory);
            ReleaseDC(std::ptr::null_mut(), self.screen);
        }
    }
}

/// One picture of what is on the screen inside `frame`. It stays in memory.
///
/// # Errors
///
/// Windows refused, or nothing is drawn there (a game in exclusive full screen).
pub fn picture_of(frame: Frame) -> Result<Picture, String> {
    const REFUSED: &str = "Windows did not give a picture of the game";
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let (Ok(columns), Ok(rows)) = (usize::try_from(width), usize::try_from(height)) else {
        return Err(REFUSED.to_owned());
    };
    let mut rgba = vec![0_u8; columns * rows * 4];
    let mut about = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: width,
            // Negative: the first row is the top one.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };
    // SAFETY: the handles come from the calls just above their use and are given back by
    // `Copying`, after the former bitmap is selected again. `rgba` holds `rows` lines of
    // `columns` pixels of 4 bytes, what the header describes (32 bits: no padding).
    let lines = unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let copying = Copying {
            screen,
            memory: CreateCompatibleDC(screen),
            bitmap: CreateCompatibleBitmap(screen, width, height),
        };
        if copying.memory.is_null() || copying.bitmap.is_null() {
            return Err(REFUSED.to_owned());
        }
        let former = SelectObject(copying.memory, copying.bitmap);
        let copied = BitBlt(
            copying.memory,
            0,
            0,
            width,
            height,
            screen,
            frame.left,
            frame.top,
            SRCCOPY,
        );
        SelectObject(copying.memory, former);
        if copied == 0 {
            return Err(REFUSED.to_owned());
        }
        GetDIBits(
            copying.memory,
            copying.bitmap,
            0,
            u32::try_from(height).unwrap_or(0),
            rgba.as_mut_ptr().cast(),
            &raw mut about,
            DIB_RGB_COLORS,
        )
    };
    if lines != height {
        return Err(REFUSED.to_owned());
    }
    if rgba.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]) {
        return Err(
            "The picture of the game is black: choose Windowed Fullscreen in the game's display options"
                .to_owned(),
        );
    }
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Picture::new(columns, rows, rgba).map_err(|error| error.to_string())
}

/// Places on every keyboard of the keys that walk (W, A, S, D on a US one) and of the inventory
/// (I): the panels close, or what is on them moves.
const WALK: [u32; 5] = [0x11, 0x1E, 0x1F, 0x20, 0x17];

/// What the player does from the moment something is shown.
pub struct Moves {
    /// Keys and buttons that were down at the start: they say nothing until they are released. One
    /// of them can be the very key that was pressed, or the click that brought the game back.
    held: Vec<u16>,
}

impl Moves {
    /// Starts to look: what was done before does not count.
    #[must_use]
    pub fn watch() -> Self {
        let held = Self::keys()
            .map(|(vk, _)| vk)
            .filter(|vk| Self::state(*vk) < 0)
            .collect();
        Self { held }
    }

    /// Whether the player clicked, walked, closed a panel or went to another stash tab with the
    /// arrows since the last call: a quick press can start and end between two looks.
    pub fn is_moving_on(&mut self) -> bool {
        // With Ctrl or Alt, it is a key of the app or of the game, not a step.
        let together = is_down(VK_CONTROL) || is_down(VK_MENU);
        // Every key is looked at: the call also forgets the presses it tells.
        Self::keys().fold(false, |moved, (vk, walks)| {
            let state = Self::state(vk);
            if let Some(place) = self.held.iter().position(|held| *held == vk) {
                if state >= 0 {
                    self.held.swap_remove(place);
                }
                return moved;
            }
            moved | (state != 0 && !(walks && together))
        })
    }

    /// The keys looked at, and whether each one walks.
    fn keys() -> impl Iterator<Item = (u16, bool)> {
        let others = [VK_LBUTTON, VK_RBUTTON, VK_ESCAPE, VK_LEFT, VK_RIGHT].map(|vk| (vk, false));
        let walk = WALK.into_iter().filter_map(|place| {
            // SAFETY: no pointer argument.
            let vk = unsafe { MapVirtualKeyW(place, MAPVK_VSC_TO_VK) };
            u16::try_from(vk).ok().map(|vk| (vk, true))
        });
        others.into_iter().chain(walk)
    }

    /// Negative: down now. Odd: pressed since the last call.
    fn state(vk: u16) -> i16 {
        // SAFETY: keyboard and mouse state read, no pointer argument.
        unsafe { GetAsyncKeyState(i32::from(vk)) }
    }
}

/// Windows' number of the key left of 1, which differs from one keyboard to the next.
#[must_use]
pub fn key_left_of_one() -> u32 {
    /// Its place is the same everywhere.
    const PLACE: u32 = 0x29;
    // SAFETY: no pointer argument.
    unsafe { MapVirtualKeyW(PLACE, MAPVK_VSC_TO_VK) }
}

/// Whether Shift and this key write a quotation mark, as on a Brazilian keyboard: the searches of
/// the game need it.
#[must_use]
pub fn writes_quote_with_shift(key: u32) -> bool {
    const SHIFT: u32 = 1 << 8;
    // SAFETY: no pointer argument.
    let typed = unsafe { VkKeyScanW(u16::from(b'"')) };
    u32::try_from(typed).is_ok_and(|typed| typed == (key | SHIFT))
}

/// The character printed on a key.
#[must_use]
pub fn printed_on_key(key: u32) -> Option<char> {
    /// The high bit marks an accent waiting for its letter.
    const ACCENT: u32 = 1 << 31;
    // SAFETY: no pointer argument.
    let character = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_CHAR) } & !ACCENT;
    char::from_u32(character).filter(|c| !c.is_control() && !c.is_whitespace())
}

/// The only thing the app ever writes in the game's chat (ADR-0014).
const HIDEOUT: &str = "/hideout";
/// How long the player has to release the keys.
const RELEASE: Duration = Duration::from_millis(1500);
/// The game opens and reads its chat line once per picture it draws.
const CHAT_PAUSE: Duration = Duration::from_millis(120);

fn send(inputs: &[INPUT]) -> Result<(), String> {
    let count = u32::try_from(inputs.len()).map_err(|_| "too many input events".to_owned())?;
    let size =
        i32::try_from(std::mem::size_of::<INPUT>()).map_err(|_| "invalid INPUT size".to_owned())?;
    // SAFETY: `inputs` is an initialised slice of `count` valid `INPUT`s, alive during the call.
    let sent = unsafe { SendInput(count, inputs.as_ptr(), size) };
    if sent == count {
        Ok(())
    } else {
        eprintln!("Windows took {sent} of {count} key events");
        Err(BLOCKED.to_owned())
    }
}

/// Events that write [`HIDEOUT`], character by character: the keyboard's layout does not matter.
fn hideout_events() -> Vec<INPUT> {
    HIDEOUT
        .encode_utf16()
        .flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP].map(|f| (unit, f))
        })
        .map(|(unit, flags)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        })
        .collect()
}

/// Writes `/hideout` in the chat of the game, once the keys are released: Ctrl, Shift, Alt, and
/// `key`, the one pressed with them, which would repeat its letter in the chat.
///
/// # Errors
///
/// The game is not in front, a key stays held, or Windows refused.
pub fn go_to_hideout(key: Option<u16>) -> Result<(), String> {
    const NOT_IN_FRONT: &str = "The game is not in front";
    let held: Vec<u16> = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .chain(key)
        .collect();
    let step = Duration::from_millis(20);
    let mut waited = Duration::ZERO;
    if game_window().is_none() {
        return Err(NOT_IN_FRONT.to_owned());
    }
    // Held, they would turn the letters into shortcuts of the game.
    while held.iter().copied().any(is_down) {
        if waited >= RELEASE {
            return Err("Release the keys to go to your hideout".to_owned());
        }
        thread::sleep(step);
        waited += step;
    }
    let enter = [
        key_event(VK_RETURN, 0),
        key_event(VK_RETURN, KEYEVENTF_KEYUP),
    ];
    for events in [enter.as_slice(), &hideout_events(), &enter] {
        // Looked at each time: nothing must be written in another program.
        if game_window().is_none() {
            return Err(NOT_IN_FRONT.to_owned());
        }
        send(events)?;
        thread::sleep(CHAT_PAUSE);
    }
    Ok(())
}

/// Native error dialog: in release there is no console, and a startup
/// failure (hotkey taken, invalid option) must not be silent.
pub fn show_error(title: &str, text: &str) {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both buffers are NUL-terminated and alive during the call; a null
    // parent window is allowed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_trade_search_link_can_be_opened() {
        for other in ["calc.exe", "https://example.com/", "file:///C:/x"] {
            assert!(open_trade_search(other).is_err(), "{other}");
        }
    }

    #[test]
    fn only_the_two_chatgpt_pages_can_be_opened() {
        for other in [
            "calc.exe",
            "https://auth.openai.com/api/accounts/authorize.evil.example/?a=b",
            "https://chatgpt.com/",
        ] {
            assert!(open_chatgpt_page(other).is_err(), "{other}");
        }
    }

    #[test]
    fn the_hideout_command_is_written_letter_by_letter() {
        let events = hideout_events();

        assert_eq!(events.len(), HIDEOUT.len() * 2);
        // SAFETY: every event is a keyboard one.
        let written: Vec<u16> = events
            .iter()
            .step_by(2)
            .map(|event| unsafe { event.Anonymous.ki.wScan })
            .collect();
        assert_eq!(String::from_utf16_lossy(&written), HIDEOUT);
    }

    #[test]
    fn a_picture_of_the_screen_has_the_size_asked() {
        let frame = Frame {
            left: 0,
            top: 0,
            right: 64,
            bottom: 32,
        };
        // A locked session shows nothing: only the size is checked.
        if let Ok(picture) = picture_of(frame) {
            assert_eq!((picture.width, picture.height), (64, 32));
        }
    }

    #[test]
    fn a_secret_comes_back_and_is_not_readable_in_between() {
        let secret = b"sk-very-secret-key";

        let stored = protect(secret).expect("encrypted");

        assert!(!stored.windows(secret.len()).any(|part| part == secret));
        assert_eq!(unprotect(&stored).as_deref(), Ok(secret.as_slice()));
        assert!(unprotect(b"damaged").is_err());
    }

    #[test]
    fn with_ctrl_held_only_c_is_sent() {
        assert_eq!(copy_events(None), vec![(VK_C, false), (VK_C, true)]);
    }

    #[test]
    fn a_key_is_sent_with_its_place_on_the_keyboard() {
        let event = key_event(VK_RSHIFT, 0);
        // SAFETY: a keyboard event.
        let place = unsafe { event.Anonymous.ki.wScan };
        assert_eq!(
            place, 0x36,
            "the place of the right Shift on every keyboard"
        );
    }

    #[test]
    fn the_report_does_not_tell_the_name_of_the_account() {
        let home = Some(r"C:\Users\Somebody");
        assert_eq!(
            without_name(r"cannot read C:\Users\Somebody\Documents\a.xml", home),
            r"cannot read %USERPROFILE%\Documents\a.xml"
        );
        assert_eq!(without_name("no item", None), "no item");
        assert_eq!(without_name("no item", Some("")), "no item");
    }

    #[test]
    fn with_shift_each_held_shift_is_released_then_a_full_ctrl_c_is_sent() {
        assert_eq!(
            copy_events(Some(&[VK_RSHIFT])),
            vec![
                (VK_RSHIFT, true),
                (VK_CONTROL, false),
                (VK_C, false),
                (VK_C, true),
                (VK_CONTROL, true),
            ],
            "Shift does not come back: nobody may be holding it any more"
        );
        let both = copy_events(Some(&[VK_LSHIFT, VK_RSHIFT]));
        assert_eq!(&both[..2], &[(VK_LSHIFT, true), (VK_RSHIFT, true)]);
        assert_eq!(both.len(), 6);
    }
}
