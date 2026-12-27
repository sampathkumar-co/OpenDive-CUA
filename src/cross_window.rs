//! Explicit, non-replayable foreground drag. The recipient participates
//! through the normal system input queue, including application OLE loops.
use crate::{
    engine::Cancel,
    semantic::Window,
    windows_discovery::mutation_ready,
    windows_edit::{hwnd, process},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    ffi::c_void,
    mem::size_of,
    thread::sleep,
    time::{Duration, Instant},
};
type H = *mut c_void;
#[repr(C)]
#[derive(Serialize, Deserialize, Default, Copy, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
#[derive(Serialize, Deserialize, Default, Copy, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    window: Window,
    process_created: u64,
    rect: Rect,
    dpi: u32,
    point: Point,
    hit: Window,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Drag {
    source: Endpoint,
    destination: Endpoint,
    expected_destination_title: String,
    payload_token: String,
}

#[repr(C)]
#[derive(Default)]
struct Mouse {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Default)]
struct Input {
    kind: u32,
    mouse: Mouse,
}
#[repr(C)]
#[derive(Default)]
struct Gui {
    size: u32,
    flags: u32,
    active: usize,
    focus: usize,
    capture: usize,
    menu: usize,
    moving: usize,
    caret: usize,
    rect: Rect,
}
#[link(name = "user32")]
extern "system" {
    fn SendInput(n: u32, p: *const c_void, size: i32) -> u32;
    fn GetWindowRect(h: H, r: *mut Rect) -> i32;
    fn GetClientRect(h: H, r: *mut Rect) -> i32;
    fn ScreenToClient(h: H, p: *mut Point) -> i32;
    fn GetDpiForWindow(h: H) -> u32;
    fn GetWindowThreadProcessId(h: H, pid: *mut u32) -> u32;
    fn GetAncestor(h: H, flags: u32) -> H;
    fn GetClassNameW(h: H, b: *mut u16, n: i32) -> i32;
    fn GetWindowTextW(h: H, b: *mut u16, n: i32) -> i32;
    fn IsWindowEnabled(h: H) -> i32;
    fn WindowFromPoint(p: Point) -> H;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn GetForegroundWindow() -> H;
    fn GetGUIThreadInfo(t: u32, g: *mut c_void) -> i32;
    fn SetThreadDpiAwarenessContext(c: isize) -> isize;
    fn GetSystemMetrics(n: i32) -> i32;
}
struct Dpi(isize);
impl Drop for Dpi {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}
fn inside(r: Rect, p: Point) -> bool {
    r.left <= p.x && p.x < r.right && r.top <= p.y && p.y < r.bottom
}
fn root(e: &Endpoint) -> Result<()> {
    mutation_ready(&e.window)?;
    ensure!(
        process(e.window.pid)?.1 == e.process_created,
        "stale process"
    );
    let h = hwnd(e.window.handle)?;
    let mut r = Rect::default();
    ensure!(
        unsafe { GetWindowRect(h, &mut r) != 0 && GetDpiForWindow(h) == e.dpi } && r == e.rect,
        "window geometry or DPI changed"
    );
    Ok(())
}
fn check_hit(e: &Endpoint, point: Point) -> Result<()> {
    let h = hwnd(e.hit.handle)?;
    let parent = hwnd(e.window.handle)?;
    let mut p = point;
    let mut r = Rect::default();
    let mut pid = 0;
    let mut class = [0u16; 257];
    let mut name = [0u16; 513];
    unsafe {
        ensure!(
            WindowFromPoint(point) == h
                && GetAncestor(h, 2) == parent
                && IsWindowEnabled(h) != 0
                && GetWindowThreadProcessId(h, &mut pid) != 0
                && pid == e.window.pid
                && pid != std::process::id(),
            "unapproved drop surface"
        );
        ensure!(
            ScreenToClient(h, &mut p) != 0 && GetClientRect(h, &mut r) != 0 && inside(r, p),
            "non-client point"
        );
        let n = GetClassNameW(h, class.as_mut_ptr(), 257);
        let m = GetWindowTextW(h, name.as_mut_ptr(), 513);
        ensure!(
            (1..256).contains(&n)
                && (0..512).contains(&m)
                && String::from_utf16(&class[..n as usize])? == e.hit.class
                && String::from_utf16(&name[..m as usize])? == e.hit.name,
            "hit identity changed"
        );
    }
    Ok(())
}
fn axis(p: i32, origin: i32, size: i32) -> Result<i32> {
    let d = i64::from(p) - i64::from(origin);
    ensure!(
        (1..=32768).contains(&size) && d >= 0 && d < i64::from(size),
        "point outside virtual desktop"
    );
    Ok((((2 * d + 1) * 32768) / i64::from(size)) as i32)
}
fn motion(p: Point) -> Result<Input> {
    unsafe {
        Ok(Input {
            kind: 0,
            mouse: Mouse {
                dx: axis(p.x, GetSystemMetrics(76), GetSystemMetrics(78))?,
                dy: axis(p.y, GetSystemMetrics(77), GetSystemMetrics(79))?,
                flags: 0xc001,
                ..Default::default()
            },
        })
    }
}
fn send(event: Input) -> Result<()> {
    ensure!(
        unsafe {
            SendInput(
                1,
                (&event as *const Input).cast(),
                size_of::<Input>() as i32,
            )
        } == 1,
        "input refused"
    );
    Ok(())
}
fn button(flags: u32) -> Input {
    Input {
        kind: 0,
        mouse: Mouse {
            flags,
            ..Default::default()
        },
    }
}
// Emergency release avoids a stuck global button. A release can commit a
// pending drag even after cancellation. Treat every such path as uncertain.
struct Pressed;
impl Drop for Pressed {
    fn drop(&mut self) {
        let _ = send(button(4));
    }
}
fn guard(src: &Endpoint, p: Point, down: bool) -> Result<()> {
    let mut actual = Point::default();
    let mut g = Gui {
        size: size_of::<Gui>() as u32,
        ..Default::default()
    };
    unsafe {
        ensure!(
            GetForegroundWindow() == hwnd(src.window.handle)?
                && GetGUIThreadInfo(0, (&mut g as *mut Gui).cast()) != 0
                && g.active as u64 == src.window.handle
                && g.flags & 30 == 0,
            "source focus changed"
        );
        ensure!(
            !down || g.capture != 0,
            "source did not retain mouse capture"
        );
        if g.capture != 0 {
            let mut pid = 0;
            ensure!(
                down && GetWindowThreadProcessId(g.capture as H, &mut pid) != 0
                    && pid == src.window.pid,
                "unapproved capture"
            );
        }
        ensure!(
            GetCursorPos(&mut actual) != 0 && actual == p,
            "cursor moved"
        );
        ensure!(
            (GetAsyncKeyState(1) < 0) == down
                && [2, 4, 5, 6, 16, 17, 18, 27, 91, 92]
                    .iter()
                    .all(|k| GetAsyncKeyState(*k) >= 0),
            "concurrent input"
        );
    }
    Ok(())
}
fn validate(d: &Drag) -> Result<()> {
    let a = &d.source;
    let b = &d.destination;
    ensure!(
        a.window.handle != b.window.handle && a.point != b.point,
        "distinct windows required"
    );
    // A title-only drop witness is insufficient without a common
    // application-provided identifier for the item being transferred.
    let token = d.payload_token.as_str();
    let token_count = |s: &str| {
        s.split(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | '(' | ')' | '|' | ':'))
            .filter(|part| *part == token)
            .count()
    };
    ensure!(
        (8..=128).contains(&token.len())
            && token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
            && token_count(&a.window.name) == 1
            && !b.window.name.contains(token)
            && token_count(&d.expected_destination_title) == 1,
        "missing, ambiguous or stale payload identity"
    );
    for e in [a, b] {
        ensure!(
            e.window.pid == e.hit.pid
                && e.process_created != 0
                && e.dpi > 0
                && inside(e.rect, e.point)
                && !e.window.name.trim().is_empty(),
            "invalid endpoint"
        );
    }
    ensure!(
        !d.expected_destination_title.trim().is_empty()
            && d.expected_destination_title != b.window.name
            && d.expected_destination_title.encode_utf16().count() <= 511
            && !d.expected_destination_title.chars().any(char::is_control),
        "invalid drop witness"
    );
    Ok(())
}
pub(super) fn run(
    d: &Drag,
    cancel: &Cancel,
    emit: &impl Fn(Value) -> Result<()>,
    read: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<Value> {
    validate(d)?;
    cancel.check()?;
    emit(
        json!({"approval_required":true,"kind":"cross_window_drag","drag":d,"notice":"Authorize this known item, both endpoints and global pointer movement once. The source application chooses the actual payload. Copy or move may result. Place cursor at the approved source. No retries."}),
    )?;
    ensure!(
        std::str::from_utf8(&read()?)?.trim() == "y",
        "drag declined"
    );
    let old = unsafe { SetThreadDpiAwarenessContext(-4) };
    ensure!(old != 0, "physical coordinates unavailable");
    let _dpi = Dpi(old);
    let a = &d.source;
    let b = &d.destination;
    let _pins = (process(a.window.pid)?, process(b.window.pid)?);
    root(a)?;
    root(b)?;
    let mut expected = b.window.clone();
    expected.name = d.expected_destination_title.clone();
    // Cross the system drag threshold while still over the exact source
    // control. Try both axes when a point is close to a client edge.
    let dx = unsafe { GetSystemMetrics(68) }.clamp(4, 128) + 2;
    let dy = unsafe { GetSystemMetrics(69) }.clamp(4, 128) + 2;
    let mid = [(dx, 0), (-dx, 0), (0, dy), (0, -dy)]
        .into_iter()
        .filter_map(|(x, y)| {
            Some(Point {
                x: a.point.x.checked_add(x)?,
                y: a.point.y.checked_add(y)?,
            })
        })
        .find(|&p| inside(a.rect, p) && check_hit(a, p).is_ok())
        .context("no approved room to initiate drag")?;
    let moves = [(mid, motion(mid)?), (b.point, motion(b.point)?)];
    let ready = || -> Result<()> {
        root(a)?;
        root(b)?;
        check_hit(a, a.point)?;
        check_hit(a, mid)?;
        check_hit(b, b.point)
    };
    ready()?;
    guard(a, a.point, false)?;
    cancel.check()?;
    let start = Instant::now();
    let dispatch = (|| -> Result<()> {
        send(button(2))?;
        let pressed = Pressed;
        let mut pos = a.point;
        for (p, event) in moves {
            sleep(Duration::from_millis(35));
            cancel.check()?;
            ready()?;
            guard(a, pos, true)?;
            ensure!(
                start.elapsed() < Duration::from_millis(500),
                "drag deadline"
            );
            send(event)?;
            pos = p;
        }
        sleep(Duration::from_millis(65));
        cancel.check()?;
        ready()?;
        guard(a, pos, true)?;
        ensure!(
            start.elapsed() < Duration::from_millis(500),
            "drop deadline"
        );
        send(button(4))?;
        std::mem::forget(pressed);
        Ok(())
    })();
    dispatch.context("drag interrupted, outcome uncertain; never replay")?;
    let end = Instant::now();
    let received = Endpoint {
        window: expected,
        process_created: b.process_created,
        rect: b.rect,
        dpi: b.dpi,
        point: b.point,
        hit: b.hit.clone(),
    };
    let mut seen = false;
    while end.elapsed() < Duration::from_millis(1800) {
        cancel.check()?;
        ensure!(
            process(b.window.pid)?.1 == b.process_created,
            "destination exited"
        );
        let matched = root(&received).is_ok();
        if matched && seen {
            return Ok(
                json!({"verified":true,"route":"foreground_cross_window_drag","dispatch_us":(end-start).as_micros(),"verify_us":end.elapsed().as_micros(),"witness":"destination_title_transition","payload_token_verified":true,"payload_bytes_verified":false,"replayed":false}),
            );
        }
        seen = matched;
        sleep(Duration::from_millis(30));
    }
    anyhow::bail!("drop outcome uncertain; never replay")
}
#[test]
fn physical_axis() {
    assert_eq!(axis(-1920, -1920, 3840).unwrap(), 8);
    assert!(axis(1920, -1920, 3840).is_err());
    assert!(axis(i32::MAX, i32::MIN, 1).is_err());
}

#[test]
fn cross_window_scope_and_postcondition() {
    fn endpoint(handle: u64, x: i32) -> Endpoint {
        let w = Window {
            handle,
            pid: 2,
            class: "Control".into(),
            name: "Ready".into(),
        };
        Endpoint {
            window: w.clone(),
            process_created: 1,
            rect: Rect {
                left: x,
                top: 0,
                right: x + 200,
                bottom: 200,
            },
            point: Point { x: x + 10, y: 20 },
            dpi: 120,
            hit: w,
        }
    }
    let mut d = Drag {
        source: endpoint(1, -200),
        destination: endpoint(2, 0),
        expected_destination_title: "Received token-001".into(),
        payload_token: "token-001".into(),
    };
    assert!(validate(&d).is_err());
    d.source.window.name = "Source token-0012".into();
    assert!(validate(&d).is_err());
    d.source.window.name = "Source token-001".into();
    assert!(validate(&d).is_ok());
    d.destination.window.name = "Contains token-001".into();
    assert!(validate(&d).is_err());
    d.destination.window.name = "Ready".into();
    d.expected_destination_title = "Wrong token-002".into();
    assert!(validate(&d).is_err());
    d.expected_destination_title = "Received token-001".into();
    d.destination.point.x = 200;
    assert!(validate(&d).is_err());
    d.destination = endpoint(1, 0);
    assert!(validate(&d).is_err());
    d.destination = endpoint(2, 0);
    d.destination.hit.pid = 4;
    assert!(validate(&d).is_err());
    d.destination = endpoint(2, 0);
    d.expected_destination_title = "Ready".into();
    assert!(validate(&d).is_err());
}
