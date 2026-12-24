//! The browser shell: web `Services`, drag-and-drop, and the eframe web runner.

use gridcraft_engine::Session;
use gridcraft_ui_egui::{Inbox, Services, SheetApp};
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::JsValue;
use wasm_bindgen::closure::Closure;

const CANVAS_ID: &str = "gridcraft_canvas";
const LOADING_ID: &str = "gridcraft_loading";

/// Starts the eframe web runner for the GridCraft canvas. It renders with WebGL2 (glow) and builds the shell with the requested sample or host bridge, browser language rules, stored preferences and the loading/error page state.
pub fn start() {
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    crate::perf::mark("wasm compiled and started");
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
            log::error!("missing <canvas id=\"{CANVAS_ID}\">");
            return;
        };
        // glow (WebGL2) on the fork, so no wgpu device setup or `?webgl` backend switch.
        let options = eframe::WebOptions::default();
        // Host modes (`craft-web-host`): `?host=parent`, a same-origin page framing GridCraft (such
        // as a Nextcloud app), opens workbooks in it and stores what it saves (`host`). Unframed
        // there is no parent, so that URL on its own stays the normal app with downloads.
        // `data-host="page"` on the canvas opts a page in instead: it runs GridCraft in its own
        // document and talks over DOM `CustomEvent`s on the canvas.
        let bridge = crate::host::Bridge::detect(&canvas);
        let app_bridge = bridge.clone();
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    gridcraft_ui_egui::framework::install_headless(&cc.egui_ctx);
                    crate::perf::mark("WebGL2 context ready");
                    // First: a drag or long press it claims (its `touchend` prevented) is no tap for the other.
                    let gestures = forward_cell_gestures(cc.egui_ctx.clone());
                    keyboard_on_tap(cc.egui_ctx.clone());
                    let inbox: Inbox = Inbox::default();
                    let mut session = Session::new();
                    let mut services = services(inbox.clone(), cc.egui_ctx.clone());
                    // As a webxdc app the chat shares one workbook.
                    let mut webxdc = crate::webxdc::api().and_then(|api| crate::webxdc::Webxdc::new(api, &mut session, &mut services));
                    // In host mode the parent sends the workbook to edit; no sample meanwhile.
                    let q = if app_bridge.is_some() || webxdc.is_some() { String::new() } else { query() };
                    if let Some(name) = q.split(['?', '&']).find_map(|kv| kv.strip_prefix("sample=")) {
                        let _ = session.execute("file.new", serde_json::json!({"sample": name}));
                    } else if q.contains("sample") {
                        let _ = session.execute("file.new", serde_json::json!({"sample": "sales"}));
                    }
                    if let Some(bridge) = &app_bridge {
                        bridge.connect(&mut services, inbox.clone(), cc.egui_ctx.clone());
                    }
                    crate::perf::mark("session ready");
                    let mut app = SheetApp::new(session, services);
                    crate::perf::mark("app ready");
                    app.ui.system_theme = true;
                    // `?chrome=none|notitlebar|nofiletab`: a host that embeds the sheet in its own window and owns the files
                    // can leave the title bar and/or the File tab undrawn (`Chrome`, #1877). An unknown value keeps
                    // everything, as the default does.
                    if let Some(chrome) = query_param("chrome") {
                        match chrome.as_str() {
                            "none" => app.chrome = gridcraft_ui_egui::Chrome { title_bar: false, file_tab: false },
                            "notitlebar" => app.chrome.title_bar = false,
                            "nofiletab" => app.chrome.file_tab = false,
                            _ => {}
                        }
                    }
                    // Follow the browser's language, except a CJK one. CJK coverage comes from
                    // optional craft-fonts input, not a guaranteed web font set, so a CJK browser
                    // cannot be assumed to render localized labels without tofu. Users can still
                    // choose a language explicitly.
                    let browser = gridcraft_ui_egui::i18n::Language::system();
                    if !matches!(
                        browser,
                        gridcraft_ui_egui::i18n::Language::Zh | gridcraft_ui_egui::i18n::Language::Ja | gridcraft_ui_egui::i18n::Language::Ko
                    ) {
                        app.ui.language = browser;
                    }
                    // Preferences from an earlier visit (#1562), as the desktop app reads `ui.json`
                    // and `prefs.json`; a saved language replaces the browser's.
                    let (stored_ui, stored_prefs) = (stored(crate::prefs::UI_KEY), stored(crate::prefs::PREFS_KEY));
                    crate::prefs::restore(&mut app, stored_ui.as_deref(), stored_prefs.as_deref());
                    let mut prefs = crate::prefs::PrefsSync::new(stored_ui, stored_prefs);
                    SheetApp::setup_context_for_language(&cc.egui_ctx, false, app.ui.language);
                    crate::perf::mark("fonts and language set up");
                    if let Some(bridge) = &app_bridge {
                        prefs.keep_user_name(app.session.prefs.user_name.clone());
                        if let Some(author) = query_param("author") {
                            crate::host::Bridge::set_author(&mut app, &author);
                        }
                        bridge.post_ready();
                    }
                    if let Some(webxdc) = &mut webxdc {
                        webxdc.listen(cc.egui_ctx.clone());
                        crate::perf::mark("listening for shared edits");
                    }
                    crate::api::install(&mut app, cc.egui_ctx.clone());
                    Ok(Box::new(WebShell { app, inbox, bridge: app_bridge, prefs, webxdc, gestures, frames: 0, shown: None }))
                }),
            )
            .await;
        if let (Err(e), Some(bridge)) = (&result, &bridge) {
            bridge.post_failed(&format!("{e:?}"));
        }
        if let Some(el) = document.get_element_by_id(LOADING_ID) {
            match result {
                Ok(()) => el.remove(),
                Err(e) => el.set_inner_html(&format!("<p>GridCraft failed to start: {e:?}</p><p>A browser with WebGL2 is required.</p>")),
            }
        }
    });
}

/// iOS opens the on-screen keyboard only for a text field focused inside a touch handler, and eframe focuses its text
/// input a frame later. So on touch screens eframe's (transparent) text input lies over the active cell and the text
/// fields, where a tap focuses it natively and, once focused, edits the cell or focuses the field tapped
/// ([`gridcraft_ui_egui::text_zones`]); a tap on another [`gridcraft_ui_egui::keyboard_zones`] rect (the formula bar)
/// focuses it from the touch handler. eframe takes the focus back if the frame starts no editing.
fn keyboard_on_tap(ctx: egui::Context) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else { return };
    let touch_screen = web_sys::window().and_then(|w| w.match_media("(pointer: coarse)").ok().flatten()).is_some_and(|m| m.matches());
    if touch_screen {
        gridcraft_ui_egui::set_touch_screen(&ctx, true);
        // Without `path()` clips (Android WebView before Chrome 88) the input would cover everything between the zones.
        let clips = web_sys::css::supports_with_value("clip-path", "path('M0 0')").unwrap_or(false);
        ctx.on_end_pass("gridcraft.text_input", std::sync::Arc::new(move |ui: &mut egui::Ui| place_text_input(ui.ctx(), clips)));
        unpan_after_keyboard();
    }
    // Where and when the touch began, and whether a second finger joined it.
    let start = std::rc::Rc::new(std::cell::Cell::new((0, 0, 0.0, false)));
    let start_set = start.clone();
    // Where the input over the text zones was tapped (in points), waiting for iOS to focus the input.
    let tapped = std::rc::Rc::new(std::cell::Cell::new(None));
    let (tapped_start, tapped_end, tapped_down) = (tapped.clone(), tapped.clone(), tapped.clone());
    let on_start = Closure::<dyn FnMut(web_sys::TouchEvent)>::new(move |e: web_sys::TouchEvent| {
        tapped_start.set(None);
        if let Some(t) = e.changed_touches().get(0) {
            start_set.set((t.client_x(), t.client_y(), e.time_stamp(), e.touches().length() > 1));
        }
    });
    let (focus_ctx, down_ctx) = (ctx.clone(), ctx.clone());
    let on_end = Closure::<dyn FnMut(web_sys::TouchEvent)>::new(move |e: web_sys::TouchEvent| {
        // One finger, lifted soon and near where it went down: a tap, not a scroll, a pinch or a long press (also
        // Android's, sooner, which [`forward_cell_gestures`] took).
        let Some(t) = e.changed_touches().get(0).filter(|_| e.touches().length() == 0 && !e.default_prevented()) else { return };
        let (x, y, at, multi) = start.get();
        if multi || e.time_stamp() - at > 500.0 || (t.client_x() - x).abs() > 10 || (t.client_y() - y).abs() > 10 {
            return;
        }
        let Some((canvas, input)) = canvas_and_input() else { return };
        let p = canvas_point(&ctx, &canvas, t.client_x(), t.client_y());
        let target = e.target();
        if target.as_ref() == Some(input.as_ref()) {
            // Still focused, with the keyboard kept up after Enter: no focus event follows, so edit (or focus) now.
            if web_sys::window().and_then(|w| w.document()).and_then(|d| d.active_element()).as_ref() == Some(input.as_ref()) {
                gridcraft_ui_egui::tap_text_zone(&ctx, p);
                return;
            }
            // iOS focuses the input after `touchend`, where its tap lands then: editing now would move the input
            // away from under that tap first, and the keyboard would stay down.
            tapped_end.set(Some(p));
            return;
        }
        if target.as_ref() != Some(canvas.as_ref()) {
            return;
        }
        if gridcraft_ui_egui::tap_opens_keyboard(&ctx, p) {
            let options = web_sys::FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = input.focus_with_options(&options);
        }
    });
    // Capturing: eframe stops touches on the canvas from bubbling.
    let _ = document.add_event_listener_with_callback_and_bool("touchstart", on_start.as_ref().unchecked_ref(), true);
    let _ = document.add_event_listener_with_callback_and_bool("touchend", on_end.as_ref().unchecked_ref(), true);
    // A mouse or trackpad on a touch screen (an iPad's, a tablet's) fires no touch events, and focuses the input on
    // the press itself.
    let on_down = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |e: web_sys::PointerEvent| {
        if e.pointer_type() == "touch" {
            return;
        }
        let on_input = canvas_and_input().filter(|(_, input)| e.target().as_ref() == Some(input.as_ref()));
        tapped_down.set(on_input.map(|(canvas, _)| canvas_point(&down_ctx, &canvas, e.client_x(), e.client_y())));
    });
    let _ = document.add_event_listener_with_callback_and_bool("pointerdown", on_down.as_ref().unchecked_ref(), true);
    let on_focus = Closure::<dyn FnMut(web_sys::FocusEvent)>::new(move |e: web_sys::FocusEvent| {
        let Some((canvas, input)) = canvas_and_input().filter(|(_, input)| e.target().as_ref() == Some(input.as_ref())) else { return };
        // Focused now: the input can shrink to the zone tapped (iOS keeps a focused input in view).
        if let Some(zone) = tapped.take().and_then(|p| gridcraft_ui_egui::tap_text_zone(&focus_ctx, p)) {
            cover(&focus_ctx, &canvas, &input, &[zone]);
        }
    });
    let _ = document.add_event_listener_with_callback_and_bool("focusin", on_focus.as_ref().unchecked_ref(), true);
    // Listening for the page's lifetime.
    on_start.forget();
    on_end.forget();
    on_down.forget();
    on_focus.forget();
}

/// What a one-finger touch that began on the text input over the active cell (or a text field) has turned into so far.
#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    /// Maybe a tap, which stays the input's own: focusing it natively is what opens the iOS keyboard.
    Tap,
    Drag,
    LongPress,
}

#[derive(Clone, Copy)]
struct CellTouch {
    id: i32,
    /// Where it began (a drag: where it is now), in CSS pixels.
    x: i32,
    y: i32,
    gesture: Gesture,
    /// The timeout that makes it a long press.
    timer: i32,
}

/// How far (CSS pixels) a tap may move: farther, it's a drag.
const TAP_SLOP: i32 = 10;

/// Touches that begin on the text input over the active cell go to the input, not to eframe's canvas listeners. Once
/// one turns into a drag or a long press it belongs to the grid: its events go to egui (as eframe sends a finger on
/// the canvas, and a long press as a held secondary press: dragged on, it selects; lifted, it opens the context menu)
/// and the browser's own handling
/// (text selection, the text menu) is prevented. The input also lies over the text fields
/// ([`gridcraft_ui_egui::text_zones`]): a drag or long press that begins on one goes to egui at the field the same way.
/// Returns the events for [`WebShell`] to hand egui.
fn forward_cell_gestures(ctx: egui::Context) -> Rc<Cell<Vec<egui::Event>>> {
    let events: Rc<Cell<Vec<egui::Event>>> = Rc::default();
    let Some(window) = web_sys::window() else { return events };
    let Some(document) = window.document() else { return events };
    let touch: Rc<Cell<Option<CellTouch>>> = Rc::default();
    let send = {
        let (events, ctx) = (events.clone(), ctx.clone());
        Rc::new(move |more: Vec<egui::Event>| {
            let mut all = events.take();
            all.extend(more);
            events.set(all);
            ctx.request_repaint();
        })
    };
    // Points, from CSS pixels.
    let at = {
        let ctx = ctx.clone();
        Rc::new(move |x: i32, y: i32| {
            let r = canvas_and_input().map(|(canvas, _)| canvas.get_bounding_client_rect());
            let (left, top) = r.map_or((0.0, 0.0), |r| (r.left(), r.top()));
            let zoom = ctx.zoom_factor();
            egui::pos2((f64::from(x) - left) as f32 / zoom, (f64::from(y) - top) as f32 / zoom)
        })
    };
    // This touch, among the event's changed ones.
    let find = |e: &web_sys::TouchEvent, id: i32| {
        (0..e.changed_touches().length()).filter_map(|i| e.changed_touches().get(i)).find(|t| t.identifier() == id)
    };

    // A waiting tap held still turns into a long press.
    let long_press = {
        let (touch, send, at) = (touch.clone(), send.clone(), at.clone());
        Rc::new(move || {
            let Some(t) = touch.get().filter(|t| t.gesture == Gesture::Tap) else { return };
            touch.set(Some(CellTouch { gesture: Gesture::LongPress, ..t }));
            send(gridcraft_ui_egui::long_press_events(egui::TouchPhase::Start, at(t.x, t.y)));
        })
    };
    // Held still as long as egui waits for a long press elsewhere on the grid.
    let on_hold = Closure::<dyn FnMut()>::new({
        let long_press = long_press.clone();
        move || long_press()
    });
    let hold_ms = ctx.options(|o| o.input_options.max_click_duration * 1000.0).clamp(0.0, 10_000.0) as i32;
    let on_start = Closure::<dyn FnMut(web_sys::TouchEvent)>::new({
        let (touch, window, send, at) = (touch.clone(), window.clone(), send.clone(), at.clone());
        let hold: js_sys::Function = on_hold.as_ref().unchecked_ref::<js_sys::Function>().clone();
        move |e: web_sys::TouchEvent| {
            // Another finger makes a waiting tap or a drag a pinch, which eframe's own listeners handle.
            if let Some(t) = touch.get().filter(|t| t.gesture != Gesture::LongPress) {
                window.clear_timeout_with_handle(t.timer);
                if t.gesture == Gesture::Drag {
                    send(gridcraft_ui_egui::finger_events(egui::TouchPhase::Cancel, t.id.into(), at(t.x, t.y)));
                }
                touch.set(None);
            }
            let on_input = canvas_and_input().is_some_and(|(_, input)| e.target().as_ref() == Some(input.as_ref()));
            if let Some(t) = e.changed_touches().get(0).filter(|_| on_input && e.touches().length() == 1) {
                let timer = window.set_timeout_with_callback_and_timeout_and_arguments_0(&hold, hold_ms).unwrap_or(0);
                touch.set(Some(CellTouch { id: t.identifier(), x: t.client_x(), y: t.client_y(), gesture: Gesture::Tap, timer }));
            }
        }
    });
    let on_move = Closure::<dyn FnMut(web_sys::TouchEvent)>::new({
        let (touch, window, send, at) = (touch.clone(), window.clone(), send.clone(), at.clone());
        move |e: web_sys::TouchEvent| {
            let Some(mut t) = touch.get() else { return };
            let Some(now) = find(&e, t.id) else { return };
            if t.gesture == Gesture::Tap {
                if (now.client_x() - t.x).abs() <= TAP_SLOP && (now.client_y() - t.y).abs() <= TAP_SLOP {
                    return;
                }
                window.clear_timeout_with_handle(t.timer);
                t.gesture = Gesture::Drag;
                touch.set(Some(t));
                send(gridcraft_ui_egui::finger_events(egui::TouchPhase::Start, t.id.into(), at(t.x, t.y)));
            }
            let pos = at(now.client_x(), now.client_y());
            match t.gesture {
                Gesture::Drag => send(gridcraft_ui_egui::finger_events(egui::TouchPhase::Move, t.id.into(), pos)),
                // Dragging on from a long press selects.
                Gesture::LongPress => send(gridcraft_ui_egui::long_press_events(egui::TouchPhase::Move, pos)),
                Gesture::Tap => {}
            }
            touch.set(Some(CellTouch { x: now.client_x(), y: now.client_y(), ..t }));
            e.prevent_default();
            e.stop_propagation();
        }
    });
    let on_end = Closure::<dyn FnMut(web_sys::TouchEvent)>::new({
        let (touch, window) = (touch.clone(), window.clone());
        move |e: web_sys::TouchEvent| {
            let Some(t) = touch.get() else { return };
            let Some(now) = find(&e, t.id) else { return };
            touch.set(None);
            match t.gesture {
                Gesture::Tap => {
                    window.clear_timeout_with_handle(t.timer);
                    return;
                }
                Gesture::Drag => {
                    let phase = if e.type_() == "touchcancel" { egui::TouchPhase::Cancel } else { egui::TouchPhase::End };
                    send(gridcraft_ui_egui::finger_events(phase, t.id.into(), at(now.client_x(), now.client_y())));
                }
                Gesture::LongPress => send(gridcraft_ui_egui::long_press_events(egui::TouchPhase::End, at(now.client_x(), now.client_y()))),
            }
            // No focus (and keyboard) or text menu after it, and eframe's own listeners on the document skip it.
            e.prevent_default();
            e.stop_propagation();
        }
    });
    // Android's own long press comes sooner than egui's (a `contextmenu`, then the text field's popup): it makes a
    // waiting tap a long press at once, without the popup.
    let on_menu = Closure::<dyn FnMut(web_sys::Event)>::new({
        let (touch, window) = (touch.clone(), window.clone());
        move |e: web_sys::Event| {
            let on_input = canvas_and_input().is_some_and(|(_, input)| e.target().as_ref() == Some(input.as_ref()));
            let Some(t) = touch.get().filter(|_| on_input) else { return };
            window.clear_timeout_with_handle(t.timer);
            long_press();
            e.prevent_default();
            e.stop_propagation();
        }
    });
    // Pointer events come first: eframe's `pointerup` on the document would release a forwarded drag ahead of its
    // `touchend` (with moves still queued here). The `touchend` alone releases it.
    let on_up = Closure::<dyn FnMut(web_sys::PointerEvent)>::new({
        let touch = touch.clone();
        move |e: web_sys::PointerEvent| {
            if e.pointer_type() == "touch" && touch.get().is_some_and(|t| t.gesture == Gesture::Drag) {
                e.stop_propagation();
            }
        }
    });
    // Capturing, ahead of eframe's listeners on the document, and not passive, so the browser's handling can be prevented.
    let options = web_sys::AddEventListenerOptions::new();
    options.set_capture(true);
    options.set_passive(false);
    for (name, f) in [("touchstart", &on_start), ("touchmove", &on_move), ("touchend", &on_end), ("touchcancel", &on_end)] {
        let _ = document.add_event_listener_with_callback_and_add_event_listener_options(name, f.as_ref().unchecked_ref(), &options);
    }
    let _ = document.add_event_listener_with_callback_and_add_event_listener_options("contextmenu", on_menu.as_ref().unchecked_ref(), &options);
    let _ = document.add_event_listener_with_callback_and_add_event_listener_options("pointerup", on_up.as_ref().unchecked_ref(), &options);
    // Listening for the page's lifetime.
    on_hold.forget();
    on_start.forget();
    on_move.forget();
    on_end.forget();
    on_menu.forget();
    on_up.forget();
    events
}

/// iOS pans the page to keep a natively focused text input above the keyboard, and doesn't always pan back once the
/// keyboard hides: the canvas stays pushed up with the page background below it. The page itself never scrolls, so
/// any pan left once no text input has focus is undone (not on `focusout`: eframe's own iOS fix blurs and refocuses
/// the input on every tap while editing).
fn unpan_after_keyboard() {
    let Some(window) = web_sys::window() else { return };
    let unpan = Closure::<dyn FnMut()>::new(|| {
        let Some(w) = web_sys::window() else { return };
        let typing = w.document().and_then(|d| d.active_element()).is_some_and(|el| el.dyn_ref::<web_sys::HtmlInputElement>().is_some());
        if !typing && (w.scroll_x().unwrap_or(0.0) != 0.0 || w.scroll_y().unwrap_or(0.0) != 0.0) {
            w.scroll_to_with_x_and_y(0.0, 0.0);
        }
    });
    let f = unpan.as_ref().unchecked_ref();
    let _ = window.add_event_listener_with_callback("scroll", f);
    // The keyboard hiding resizes the visual viewport, also when the pan itself fired no scroll event.
    if let Some(vv) = window.visual_viewport() {
        let _ = vv.add_event_listener_with_callback("resize", f);
        let _ = vv.add_event_listener_with_callback("scroll", f);
    }
    // Listening for the page's lifetime.
    unpan.forget();
}

/// The canvas, and eframe's text input (which eframe puts right after it).
fn canvas_and_input() -> Option<(web_sys::HtmlCanvasElement, web_sys::HtmlInputElement)> {
    let canvas = web_sys::window()?.document()?.get_element_by_id(CANVAS_ID)?.dyn_into::<web_sys::HtmlCanvasElement>().ok()?;
    let input = canvas.next_element_sibling()?.dyn_into::<web_sys::HtmlInputElement>().ok()?;
    Some((canvas, input))
}

/// A page position (CSS px) on the canvas, in points.
fn canvas_point(ctx: &egui::Context, canvas: &web_sys::HtmlCanvasElement, x: i32, y: i32) -> egui::Pos2 {
    let r = canvas.get_bounding_client_rect();
    let zoom = ctx.zoom_factor();
    egui::pos2((f64::from(x) - r.left()) as f32 / zoom, (f64::from(y) - r.top()) as f32 / zoom)
}

/// Lays eframe's text input over the active cell and the text fields while they take a tap; over the active cell only
/// where the browser can't clip it to them.
fn place_text_input(ctx: &egui::Context, clips: bool) {
    let Some((canvas, input)) = canvas_and_input() else { return };
    let mut zones = gridcraft_ui_egui::text_zones(ctx);
    if !clips {
        let cell = gridcraft_ui_egui::cell_zone(ctx);
        zones.retain(|z| Some(*z) == cell);
    }
    cover(ctx, &canvas, &input, &zones);
}

/// Lays the input over `zones` (points), clipped to them so that a tap between them still reaches the canvas; with
/// none, shrinks it back to the 1px field eframe moves to the text cursor.
fn cover(ctx: &egui::Context, canvas: &web_sys::HtmlCanvasElement, input: &web_sys::HtmlInputElement, zones: &[egui::Rect]) {
    let style = input.style();
    let Some(all) = zones.iter().copied().reduce(egui::Rect::union) else {
        let _ = style.set_property("width", "1px");
        let _ = style.set_property("height", "1px");
        let _ = style.remove_property("clip-path");
        let _ = style.set_property("pointer-events", "none");
        return;
    };
    // eframe's text agent ignores the pointer (egui 0.37); over a zone the tap must reach it, so the
    // browser focuses it natively and iOS raises the keyboard. The clip path keeps the rest for the canvas.
    let _ = style.set_property("pointer-events", "auto");
    // No iOS callout on a long press. (Not `user-select: none`: iOS then types nothing into the input.)
    let _ = style.set_property("-webkit-touch-callout", "none");
    let zoom = ctx.zoom_factor();
    let _ = style.set_property("left", &format!("{}px", canvas.offset_left() as f32 + all.left() * zoom));
    let _ = style.set_property("top", &format!("{}px", canvas.offset_top() as f32 + all.top() * zoom));
    let _ = style.set_property("width", &format!("{}px", all.width() * zoom));
    let _ = style.set_property("height", &format!("{}px", all.height() * zoom));
    let path: String = zones
        .iter()
        .map(|z| {
            let (x, y, w, h) = ((z.left() - all.left()) * zoom, (z.top() - all.top()) * zoom, z.width() * zoom, z.height() * zoom);
            format!("M{x} {y}h{w}v{h}h{}z", -w)
        })
        .collect();
    let _ = style.set_property("clip-path", &format!("path('{path}')"));
}

fn query() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

fn query_param(key: &str) -> Option<String> {
    web_sys::UrlSearchParams::new_with_str(&query()).ok()?.get(key)
}

struct WebShell {
    app: SheetApp,
    inbox: Inbox,
    bridge: Option<crate::host::Bridge>,
    webxdc: Option<crate::webxdc::Webxdc>,
    /// Touch events for egui that eframe didn't see ([`forward_cell_gestures`]).
    gestures: Rc<Cell<Vec<egui::Event>>>,
    /// Frames run, and the one that first showed the workbook or the start screen, for the
    /// startup report ([`crate::perf`]).
    frames: u64,
    shown: Option<u64>,
    prefs: crate::prefs::PrefsSync,
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// A value stored on an earlier visit, if the browser allows storage.
fn stored(key: &str) -> Option<String> {
    local_storage()?.get_item(key).ok()?
}

impl eframe::App for WebShell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.frames == 2 {
            crate::perf::mark("first frame painted");
        }
        if self.shown.is_some_and(|f| self.frames == f + 1) {
            crate::perf::mark("… and painted");
            crate::perf::report();
        }
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        for f in dropped {
            // In a chat a dropped file replaces the workbook for everyone: webxdc asks first.
            let inbox = self.webxdc.as_ref().map_or_else(|| self.inbox.clone(), |w| w.dropped.clone());
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let name = f.path().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "dropped.xlsx".into());
                match f.bytes_async().await {
                    Ok(bytes) => {
                        inbox.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
                        ctx.request_repaint();
                    }
                    Err(e) => log::error!("couldn't read dropped file {name}: {e}"),
                }
            });
        }
        if let Some(webxdc) = &mut self.webxdc {
            webxdc.before(&mut self.app, &self.inbox);
        }
        self.app.logic(ctx);
        self.app.close_path(ctx);
        // Store changed preferences straight away: a reload or closed tab runs no exit code (#1562).
        let changed = self.prefs.changed(&self.app);
        if !changed.is_empty() {
            match local_storage() {
                Some(store) => {
                    for (key, json) in changed {
                        if let Err(e) = store.set_item(key, &json) {
                            log::warn!("preferences: cannot save {key}: {e:?}");
                        }
                    }
                }
                None => log::warn!("preferences: browser storage is unavailable"),
            }
        }
    }

    /// Forwards a browser frame's raw input (and touch events eframe didn't see) to the shared app
    /// before eframe handles it.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.events.extend(self.gestures.take());
        self.app.raw_input_hook(ctx, raw);
        self.app.before_input(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.frames == 1 {
            crate::perf::mark("first frame: input and shared edits handled");
        }
        self.app.ui(ui);
        if self.frames == 1 {
            crate::perf::mark("first frame laid out");
        }
        if let Some(webxdc) = &mut self.webxdc {
            webxdc.after(&mut self.app);
        }
        if self.shown.is_none() && self.app.start != gridcraft_ui_egui::Start::Loading {
            self.shown = Some(self.frames);
            let what = if self.app.start == gridcraft_ui_egui::Start::Off { "workbook" } else { "start screen" };
            crate::perf::mark(format!("{what} laid out (frame {})", self.frames));
            // Paint once more for the report even when nothing else asks for a frame.
            ui.ctx().request_repaint();
        }
        if let Some(bridge) = &self.bridge {
            bridge.sync(&mut self.app);
        }
    }
}

fn services(inbox: Inbox, ctx: egui::Context) -> Services {
    let open_inbox = inbox.clone();
    let picture_ctx = ctx.clone();
    Services {
        copy_html: Some(Box::new(copy_html)),
        open_async: Some(Box::new(move || {
            let inbox = open_inbox.clone();
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(file) = rfd::AsyncFileDialog::new()
                    .add_filter("Spreadsheets", &["xlsx", "xlsm", "xls", "xlsb", "ods", "csv", "tsv", "txt", "slk", "json"])
                    .pick_file()
                    .await
                else {
                    return;
                };
                let bytes = file.read().await;
                inbox.lock().unwrap_or_else(|e| e.into_inner()).push((file.file_name(), bytes));
                ctx.request_repaint();
            });
        })),
        pick_picture_async: Some(Box::new(move |inbox| {
            let ctx = picture_ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(file) = rfd::AsyncFileDialog::new().add_filter("Pictures (PNG, JPEG)", &["png", "jpg", "jpeg"]).pick_file().await else {
                    return;
                };
                let bytes = file.read().await;
                inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((file.file_name(), bytes));
                ctx.request_repaint();
            });
        })),
        download: Some(Box::new(|name: &str, bytes: &[u8]| {
            if let Err(e) = download(name, bytes) {
                log::error!("download of {name} failed: {e}");
            }
        })),
        print: Some(Box::new(|bytes: &[u8]| {
            if let Err(e) = print_pdf(bytes) {
                log::error!("print failed: {e}");
            }
        })),
        open_url: Some(Box::new(|url: &str| {
            if let Some(w) = web_sys::window()
                && let gridcraft_engine::links::LinkKind::External(url) = gridcraft_engine::links::classify(url)
            {
                // With `noopener` the new browsing context can't hold a reference back to the
                // editor window and navigate it while the user reads the linked page. It must be a
                // window *feature*: inside the target string it would only name the new window.
                let _ = w.open_with_url_and_target_and_features(&url, "_blank", "noopener,noreferrer");
            }
        })),
        inbox: Some(inbox),
        ..Default::default()
    }
}

/// Start inside the copy gesture; deferring `write` can lose browser user activation.
fn copy_html(html: &str, text: &str) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let window = web_sys::window().ok_or("no window")?;
    let clipboard = window.navigator().clipboard();
    if clipboard.is_undefined() || clipboard.is_null() {
        return Err("browser clipboard is unavailable (a secure context is required)".into());
    }
    if !js_sys::Reflect::get(&clipboard, &"write".into()).map_err(js)?.is_function() {
        return Err("browser does not support rich clipboard writes".into());
    }
    let data = js_sys::Object::new();
    for (mime, value) in [("text/html", html), ("text/plain", text)] {
        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type(mime);
        let parts = js_sys::Array::of1(&wasm_bindgen::JsValue::from_str(value));
        let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(js)?;
        js_sys::Reflect::set(&data, &mime.into(), &blob).map_err(js)?;
    }
    let item = web_sys::ClipboardItem::new_with_record_from_str_to_blob_promise(&data).map_err(js)?;
    let promise = clipboard.write(&js_sys::Array::of1(&item));
    let text = text.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(e) = wasm_bindgen_futures::JsFuture::from(promise).await {
            log::warn!("Rich clipboard write failed; trying plain text: {e:?}");
            if let Err(e) = wasm_bindgen_futures::JsFuture::from(clipboard.write_text(&text)).await {
                log::error!("Plain-text clipboard fallback also failed: {e:?}");
            }
        }
    });
    Ok(())
}

/// Opens `bytes` (a PDF) as an object URL in a hidden iframe and calls the iframe's own
/// `print()` once it has finished loading — the standard way to drive the browser's native print
/// dialog on a PDF without a download or a popup window the browser might block. The blob URL and
/// the iframe are both cleaned up once the print dialog closes, so repeated prints don't leak
/// them.
fn print_pdf(bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;

    let iframe: web_sys::HtmlIFrameElement = document.create_element("iframe").map_err(js)?.dyn_into().map_err(|_| "not an iframe")?;
    iframe.style().set_property("display", "none").map_err(js)?;
    let body = document.body().ok_or("no body")?;

    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("application/pdf");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;

    if let Err(e) = body.append_child(&iframe) {
        cleanup_print(&iframe, &url);
        return Err(js(e));
    }

    // `onload` fires once the PDF has actually rendered inside the iframe;
    // printing before that would show a blank page. Set the handler BEFORE
    // `src` so a fast/cached load can't fire before we're listening.
    let iframe_for_load = iframe.clone();
    let url_for_cleanup = url.clone();
    let on_load = wasm_bindgen::closure::Closure::once_into_js(move || {
        iframe_for_load.set_onload(None);
        if let Err(e) = print_loaded_pdf(&iframe_for_load, &url_for_cleanup) {
            cleanup_print(&iframe_for_load, &url_for_cleanup);
            log::error!("print failed: {e:?}");
        }
    });
    iframe.set_onload(Some(on_load.unchecked_ref()));
    iframe.set_src(&url);
    Ok(())
}

fn cleanup_print(iframe: &web_sys::HtmlIFrameElement, url: &str) {
    // Both operations are idempotent: print can fail after dispatching `afterprint`.
    web_sys::Url::revoke_object_url(url).ok();
    iframe.remove();
}

fn print_loaded_pdf(iframe: &web_sys::HtmlIFrameElement, url: &str) -> Result<(), JsValue> {
    let content_window = iframe.content_window().ok_or_else(|| JsValue::from_str("no print content window"))?;
    let iframe_for_cleanup = iframe.clone();
    let url_for_cleanup = url.to_owned();
    let on_after_print = wasm_bindgen::closure::Closure::once(move || {
        cleanup_print(&iframe_for_cleanup, &url_for_cleanup);
    });
    // Listen before `print()`, which can dispatch `afterprint` before it returns.
    // A one-shot listener also releases the callback when the dialog closes or is cancelled.
    let options = web_sys::AddEventListenerOptions::new();
    options.set_once(true);
    let callback = on_after_print.as_ref().unchecked_ref();
    content_window.add_event_listener_with_callback_and_add_event_listener_options("afterprint", callback, &options)?;
    if let Err(e) = content_window.print() {
        let _ = content_window.remove_event_listener_with_callback("afterprint", callback);
        return Err(e);
    }
    let _ = on_after_print.into_js_value();
    Ok(())
}

fn mime_for(name: &str) -> &'static str {
    match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("xlsm") => "application/vnd.ms-excel.sheet.macroEnabled.12",
        Some("xlsb") => "application/vnd.ms-excel.sheet.binary.macroEnabled.12",
        Some("ods") => "application/vnd.oasis.opendocument.spreadsheet",
        Some("csv") => "text/csv",
        Some("tsv" | "txt") => "text/plain",
        Some("pdf") => "application/pdf",
        Some("html" | "htm") => "text/html",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// Trigger a browser save dialog or download of `bytes` named after `name`.
fn download(name: &str, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let window = web_sys::window().ok_or("no window")?;

    let show_picker_fn: Option<js_sys::Function> =
        js_sys::Reflect::get(&window, &JsValue::from_str("showSaveFilePicker")).ok().and_then(|v| v.dyn_into().ok());

    if let Some(picker_fn) = show_picker_fn {
        let ext = std::path::Path::new(name).extension().and_then(std::ffi::OsStr::to_str).unwrap_or("xlsx").to_ascii_lowercase();
        let dot_ext = format!(".{ext}");
        let mime = mime_for(name);

        let accept_obj = js_sys::Object::new();
        let exts_arr = js_sys::Array::new();
        exts_arr.push(&JsValue::from_str(&dot_ext));
        let _ = js_sys::Reflect::set(&accept_obj, &JsValue::from_str(mime), &exts_arr);

        let type_desc = match ext.as_str() {
            "xlsx" => "Excel Workbook (*.xlsx)",
            "xlsm" => "Excel Macro-Enabled Workbook (*.xlsm)",
            "xlsb" => "Excel Binary Workbook (*.xlsb)",
            "ods" => "OpenDocument Spreadsheet (*.ods)",
            "csv" => "CSV (Comma delimited) (*.csv)",
            "tsv" => "Tab Delimited Text (*.tsv)",
            "txt" => "Plain Text (*.txt)",
            "pdf" => "PDF Document (*.pdf)",
            "html" | "htm" => "HTML Document (*.html)",
            "json" => "JSON Document (*.json)",
            "png" => "PNG Image (*.png)",
            "jpg" | "jpeg" => "JPEG Image (*.jpeg)",
            _ => "Spreadsheet",
        };

        let type_obj = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&type_obj, &JsValue::from_str("description"), &JsValue::from_str(type_desc));
        let _ = js_sys::Reflect::set(&type_obj, &JsValue::from_str("accept"), &accept_obj);

        let types_arr = js_sys::Array::new();
        types_arr.push(&type_obj);

        let picker_opts = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&picker_opts, &JsValue::from_str("suggestedName"), &JsValue::from_str(name));
        let _ = js_sys::Reflect::set(&picker_opts, &JsValue::from_str("types"), &types_arr);

        let prom_val = picker_fn.call1(&window, &picker_opts).map_err(js)?;
        let prom: js_sys::Promise = prom_val.dyn_into().map_err(|_| "not a promise".to_string())?;

        let bytes_vec = bytes.to_vec();
        let name_owned = name.to_string();
        // Anything but the user cancelling (no user gesture, a denied permission, a failed write)
        // falls back to an ordinary download, so a save never fails silently.
        let fallback = move |bytes: &[u8]| {
            if let Some(w) = web_sys::window()
                && let Err(e) = trigger_anchor_download(&w, &name_owned, bytes)
            {
                log::error!("download fallback failed: {e}");
            }
        };
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(prom).await {
                Ok(handle_val) => {
                    if let Err(e) = write_file_handle(&handle_val, &bytes_vec).await {
                        log::error!("failed writing to file handle: {e}");
                        fallback(&bytes_vec);
                    } else {
                        log::info!("Successfully saved file through save file picker");
                    }
                }
                Err(e) => {
                    let err_name = js_sys::Reflect::get(&e, &JsValue::from_str("name")).ok().and_then(|v| v.as_string()).unwrap_or_default();
                    if err_name == "AbortError" {
                        log::info!("Save file dialog cancelled by user");
                    } else {
                        log::warn!("showSaveFilePicker refused ({err_name}); downloading instead");
                        fallback(&bytes_vec);
                    }
                }
            }
        });
        return Ok(());
    }

    // Fallback for browsers without showSaveFilePicker (e.g. Firefox, Safari):
    trigger_anchor_download(&window, name, bytes)
}

async fn write_file_handle(handle: &JsValue, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let create_fn: js_sys::Function = js_sys::Reflect::get(handle, &JsValue::from_str("createWritable"))
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "createWritable is not a function".to_string())?;
    let stream_prom: js_sys::Promise = create_fn.call0(handle).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    let stream = wasm_bindgen_futures::JsFuture::from(stream_prom).await.map_err(js)?;

    let write_fn: js_sys::Function =
        js_sys::Reflect::get(&stream, &JsValue::from_str("write")).map_err(js)?.dyn_into().map_err(|_| "write is not a function".to_string())?;
    let uint8 = js_sys::Uint8Array::from(bytes);
    let write_prom: js_sys::Promise = write_fn.call1(&stream, &uint8).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    wasm_bindgen_futures::JsFuture::from(write_prom).await.map_err(js)?;

    let close_fn: js_sys::Function =
        js_sys::Reflect::get(&stream, &JsValue::from_str("close")).map_err(js)?.dyn_into().map_err(|_| "close is not a function".to_string())?;
    let close_prom: js_sys::Promise = close_fn.call0(&stream).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    wasm_bindgen_futures::JsFuture::from(close_prom).await.map_err(js)?;
    Ok(())
}

fn trigger_anchor_download(window: &web_sys::Window, name: &str, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let document = window.document().ok_or("no document")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime_for(name));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;
    let a: web_sys::HtmlAnchorElement = document.create_element("a").map_err(js)?.dyn_into().map_err(|_| "not an anchor".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.style().set_property("display", "none").map_err(js)?;
    let body = document.body().ok_or("no body")?;
    body.append_child(&a).map_err(js)?;
    a.click();
    a.remove();
    let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
        web_sys::Url::revoke_object_url(&url).ok();
    });
    window.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000).map_err(js)?;
    Ok(())
}
