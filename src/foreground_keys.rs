//! Single-chord foreground input. No focus takeover, shell commands or implicit replay.
//! SendInput is global. Fresh checks narrow the race but cannot make it HWND-targeted.
use crate::{
    engine::Cancel,
    semantic::Window,
    windows_edit::{hwnd, process},
};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    mem::size_of,
    time::{Duration, Instant},
};

type H = *mut c_void;
#[repr(C)]
struct Gui {
    size: u32,
    flags: u32,
    active: H,
    focus: H,
    capture: H,
    menu: H,
    moving: H,
    caret: H,
    rect: [i32; 4],
}
#[repr(C)]
#[derive(Copy, Clone)]
struct Keyboard {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
union Payload {
    key: Keyboard,
    mouse: [u32; if cfg!(target_pointer_width = "64") {
        8
    } else {
        6
    }],
}
#[repr(C)]
struct Input {
    kind: u32,
    data: Payload,
}
#[link(name = "user32")]
extern "system" {
    fn GetGUIThreadInfo(thread: u32, info: *mut c_void) -> i32;
    fn GetForegroundWindow() -> H;
    fn GetAncestor(h: H, flags: u32) -> H;
    fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    fn GetDlgCtrlID(h: H) -> i32;
    fn GetClassNameW(h: H, buf: *mut u16, max: i32) -> i32;
    fn IsWindowEnabled(h: H) -> i32;
    fn IsWindowVisible(h: H) -> i32;
    fn GetWindowLongPtrW(h: H, index: i32) -> isize;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn SendInput(count: u32, data: *const c_void, size: i32) -> u32;
    fn SendMessageTimeoutW(
        h: H,
        msg: u32,
        w: usize,
        l: isize,
        flags: u32,
        ms: u32,
        out: *mut usize,
    ) -> isize;
    fn GetClipboardSequenceNumber() -> u32;
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    window: Window,
    process_created: u64,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Control {
    handle: u64,
    thread: u32,
    class: String,
    id: i32,
}
#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Focus {
    control: Control,
    in_menu: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Expect {
    Focus { control: Control },
    Menu { open: bool },
    Edit { text: String, selection: [u16; 2] },
    Label { control: Control, text: String },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stroke {
    scope: Scope,
    before: Focus,
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unicode: Option<String>,
    #[serde(default)]
    modifiers: Vec<String>,
    #[serde(default)]
    paste_sequence: Option<u32>,
    expect: Expect,
}
fn identity(scope: &Scope, h: H) -> Result<Control> {
    let root = hwnd(scope.window.handle)?;
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(h, &mut pid) };
    ensure!(
        thread != 0
            && pid == scope.window.pid
            && unsafe {
                GetAncestor(h, 2) == root && IsWindowVisible(h) != 0 && IsWindowEnabled(h) != 0
            },
        "control scope changed"
    );
    let mut buf = [0; 256];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 256) };
    ensure!((1..255).contains(&n), "class unavailable");
    let class = String::from_utf16(&buf[..n as usize])?;
    if class.to_ascii_lowercase().contains("edit") {
        ensure!(
            unsafe { GetWindowLongPtrW(h, -16) } & 0x20 == 0,
            "password edit refused"
        );
    }
    Ok(Control {
        handle: h as usize as u64,
        thread,
        class,
        id: unsafe { GetDlgCtrlID(h) },
    })
}
fn focus(s: &Scope) -> Result<Focus> {
    crate::windows_discovery::mutation_ready(&s.window)?;
    let root = hwnd(s.window.handle)?;
    let mut g: Gui = unsafe { std::mem::zeroed() };
    g.size = size_of::<Gui>() as u32;
    ensure!(
        unsafe {
            GetGUIThreadInfo(0, (&mut g as *mut Gui).cast()) != 0 && GetForegroundWindow() == root
        } && g.active == root
            && g.flags & 2 == 0,
        "foreground changed or moving"
    );
    let in_menu = g.flags & 0x1c != 0;
    ensure!(
        g.flags & 8 == 0
            && (if in_menu {
                g.menu == root
            } else {
                g.capture.is_null()
            }),
        "system menu, foreign menu or capture active"
    );
    Ok(Focus {
        control: identity(s, g.focus)?,
        in_menu,
    })
}
fn read(h: H, msg: u32, w: usize, l: isize) -> Result<usize> {
    let mut result = 0;
    ensure!(
        unsafe { SendMessageTimeoutW(h, msg, w, l, 3, 100, &mut result) } != 0,
        "keyboard witness timeout"
    );
    Ok(result)
}
fn text(h: H) -> Result<String> {
    let mut b = [0u16; 2050];
    let n = read(h, 13, b.len(), b.as_mut_ptr() as isize)?;
    ensure!(n <= 2048 && n == read(h, 14, 0, 0)?, "inconsistent witness");
    Ok(String::from_utf16(&b[..n])?)
}
fn matches(r: &Stroke, current: &Focus) -> Result<bool> {
    match &r.expect {
        Expect::Focus { control } => {
            ensure!(
                identity(&r.scope, hwnd(control.handle)?)? == *control,
                "stale next focus"
            );
            Ok(!current.in_menu && current.control == *control)
        }
        Expect::Menu { open } => Ok(current.in_menu == *open),
        Expect::Edit {
            text: expected,
            selection,
        } => {
            ensure!(
                current == &r.before
                    && !current.in_menu
                    && current.control.class.eq_ignore_ascii_case("edit"),
                "classic edit focus required"
            );
            let h = hwnd(current.control.handle)?;
            let v = text(h)?;
            let sel = read(h, 0xb0, 0, 0)?;
            Ok(v == *expected && *selection == [sel as u16, (sel >> 16) as u16])
        }
        Expect::Label {
            control,
            text: expected,
        } => {
            let h = hwnd(control.handle)?;
            ensure!(
                !expected.trim().is_empty()
                    && control.class.eq_ignore_ascii_case("static")
                    && identity(&r.scope, h)? == *control,
                "invalid static witness"
            );
            Ok(text(h)? == *expected)
        }
    }
}
fn chord(key: &str, mods: &[String], paste: Option<u32>) -> Result<Vec<u16>> {
    let ctrl = mods.iter().any(|s| s == "ctrl");
    let shift = mods.iter().any(|s| s == "shift");
    let alt = mods.iter().any(|s| s == "alt");
    ensure!(
        mods.len() == ctrl as usize + shift as usize + alt as usize && !(ctrl && alt),
        "invalid keyboard modifiers"
    );
    let k = match key {
        "tab" => 9,
        "enter" => 13,
        "escape" => 27,
        "space" => 32,
        "page_up" => 33,
        "page_down" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "delete" => 46,
        "backspace" => 8,
        "menu" => 93,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_uppercase() => s.as_bytes()[0] as u16,
        s if s.starts_with('F') => {
            let n = s[1..].parse::<u16>()?;
            ensure!(
                (1..=12).contains(&n) && s == format!("F{n}"),
                "invalid function key"
            );
            111 + n
        }
        _ => bail!("unsupported keyboard key"),
    };
    ensure!(!alt || matches!(k,65..=90|37..=40), "unsupported Alt chord");
    ensure!(
        !(ctrl && matches!(k, 27 | 67 | 88)) && !(shift && k == 46),
        "system or clipboard shortcut refused"
    );
    ensure!(
        (ctrl && k == 86) == paste.is_some() && paste != Some(0) && !(ctrl && shift && k == 86),
        "paste requires exact clipboard version"
    );
    let mut v = vec![];
    if ctrl {
        v.push(17)
    }
    if alt {
        v.push(18)
    }
    if shift {
        v.push(16)
    }
    v.push(k);
    Ok(v)
}
fn key_input(k: u16, up: bool) -> Input {
    let flags = u32::from(matches!(k, 33..=40 | 46 | 93)) | if up { 2 } else { 0 };
    Input {
        kind: 1,
        data: Payload {
            key: Keyboard {
                vk: k,
                scan: 0,
                flags,
                time: 0,
                extra: 0,
            },
        },
    }
}
fn unicode_units(value: &str) -> Result<Vec<u16>> {
    let units: Vec<_> = value.encode_utf16().collect();
    ensure!(
        (1..=32).contains(&units.len())
            && value.chars().all(|c| !c.is_control()
                && !matches!(c,
            '\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
            '\u{2060}'..='\u{206f}'|'\u{feff}')),
        "unsupported Unicode input"
    );
    Ok(units)
}
fn unicode_input(scan: u16, up: bool) -> Input {
    Input {
        kind: 1,
        data: Payload {
            key: Keyboard {
                vk: 0,
                scan,
                flags: 4 | if up { 2 } else { 0 },
                time: 0,
                extra: 0,
            },
        },
    }
}
fn send(keys: &[u16], unicode: Option<&[u16]>) -> Result<()> {
    // Every UTF-16 unit has its own press and release. A partial prefix
    // can leave at most one pressed unit. Never resend an interrupted string.
    if let Some(units) = unicode {
        let input: Vec<_> = units
            .iter()
            .flat_map(|&u| [unicode_input(u, false), unicode_input(u, true)])
            .collect();
        let sent = unsafe {
            SendInput(
                input.len() as u32,
                input.as_ptr().cast(),
                size_of::<Input>() as i32,
            )
        } as usize;
        if sent < input.len() && sent % 2 == 1 {
            unsafe {
                SendInput(1, input[sent..].as_ptr().cast(), size_of::<Input>() as i32);
            }
        }
        ensure!(
            sent == input.len(),
            "partial Unicode delivery, outcome uncertain"
        );
        return Ok(());
    }
    let input: Vec<_> = keys
        .iter()
        .map(|&k| key_input(k, false))
        .chain(keys.iter().rev().map(|&k| key_input(k, true)))
        .collect();
    let sent = unsafe {
        SendInput(
            input.len() as u32,
            input.as_ptr().cast(),
            size_of::<Input>() as i32,
        )
    } as usize;
    if sent != input.len() {
        // Release only the unmatched key-down suffix, never resend a key-down.
        let held = sent.min(input.len().saturating_sub(sent));
        if held > 0 {
            unsafe {
                SendInput(
                    held as u32,
                    input[input.len() - held..].as_ptr().cast(),
                    size_of::<Input>() as i32,
                );
            }
        }
        bail!("partial keyboard delivery, outcome uncertain")
    }
    Ok(())
}
pub(super) fn run(scope: &Scope, r: Option<&Stroke>, cancel: &Cancel) -> Result<Value> {
    let (_pin, created) = process(scope.window.pid)?;
    ensure!(created == scope.process_created, "keyboard process changed");
    let current = focus(scope)?;
    let Some(r) = r else {
        return Ok(json!({"focus":current,"input_dispatched":false}));
    };
    let (keys, unicode) = if let Some(value) = &r.unicode {
        ensure!(
            r.key == "unicode"
                && r.modifiers.is_empty()
                && r.paste_sequence.is_none()
                && matches!(r.expect, Expect::Edit { .. }),
            "Unicode requires unmodified edit input"
        );
        (vec![], Some(unicode_units(value)?))
    } else {
        (chord(&r.key, &r.modifiers, r.paste_sequence)?, None)
    };
    match &r.expect {
        Expect::Edit {
            text,
            selection: [a, b],
        } => {
            let n = text.encode_utf16().count();
            ensure!(
                n <= 2048 && !text.contains('\0') && a <= b && (*b as usize) <= n,
                "invalid edit postcondition"
            );
        }
        Expect::Label { text, .. } => ensure!(
            text.encode_utf16().count() <= 2048 && !text.contains('\0'),
            "invalid label postcondition"
        ),
        _ => {}
    }
    ensure!(
        current == r.before && !matches(r, &current)?,
        "keyboard focus changed or witness already true"
    );
    if let Some(seq) = r.paste_sequence {
        ensure!(
            matches!(r.expect, Expect::Edit { .. })
                && unsafe { GetClipboardSequenceNumber() } == seq,
            "clipboard changed or unsupported paste target"
        );
    }
    ensure!(
        !(1..=254).any(|k| unsafe { GetAsyncKeyState(k) } < 0),
        "concurrent key or pointer input"
    );
    ensure!(focus(scope)? == current, "keyboard scope changed");
    cancel.check()?;
    if let Some(seq) = r.paste_sequence {
        ensure!(
            unsafe { GetClipboardSequenceNumber() } == seq,
            "clipboard changed before paste"
        );
    }
    let start = Instant::now();
    send(&keys, unicode.as_deref())?;
    let dispatch = start.elapsed().as_micros();
    let done = Instant::now();
    let mut observed = false;
    while done.elapsed() < Duration::from_millis(1200) {
        cancel.check()?;
        let now = focus(scope).context("post-dispatch focus unavailable, no replay")?;
        let hit = matches(r, &now).context("post-dispatch witness unavailable, no replay")?;
        if hit && observed {
            if let Some(seq) = r.paste_sequence {
                ensure!(
                    unsafe { GetClipboardSequenceNumber() } == seq,
                    "clipboard changed during paste, outcome uncertain"
                );
            }
            return Ok(
                json!({"verified":true,"focus":now,"adapter":"foreground_send_input","input_dispatched":true,"dispatch_us":dispatch,"verify_us":done.elapsed().as_micros()}),
            );
        }
        observed = hit;
        std::thread::sleep(Duration::from_millis(20));
    }
    bail!("keyboard outcome uncertain, no replay")
}
impl Stroke {
    pub(super) fn scope(&self) -> &Scope {
        &self.scope
    }
}
#[test]
fn chord_bounds() {
    assert_eq!(
        size_of::<Input>(),
        if cfg!(target_pointer_width = "64") {
            40
        } else {
            28
        }
    );
    assert_eq!(
        chord("right", &["shift".into(), "ctrl".into()], None).unwrap(),
        [17, 16, 39]
    );
    assert_eq!(chord("F10", &[], None).unwrap(), [121]);
    for k in ["tab", "F4", "escape", "space"] {
        assert!(chord(k, &["alt".into()], None).is_err());
    }
    assert!(chord("V", &["ctrl".into()], None).is_err());
    assert!(chord("V", &["ctrl".into()], Some(1)).is_ok());
    assert!(chord("F13", &[], None).is_err());
    assert!(chord("right", &["shift".into(), "shift".into()], None).is_err());
}

#[test]
fn bounded_unicode_input() {
    assert_eq!(
        unicode_units("é中🚀").unwrap(),
        [233, 20013, 0xd83d, 0xde80]
    );
    assert!(unicode_units(&"🚀".repeat(16)).is_ok());
    for bad in ["", "\n", "x\u{202e}", &"🚀".repeat(17)] {
        assert!(unicode_units(bad).is_err());
    }
    assert!(chord("unicode", &[], None).is_err());
}
