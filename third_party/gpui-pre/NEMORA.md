# Nemora's changes to gpui-pre 0.3.16

This folder is gpui-pre 0.3.16 as published on crates.io (commit 8befc3d4 holds it unchanged),
patched into `apps/desktop-native` through `[patch.crates-io]`. Every change is listed here, with
the reason and how it is switched on. Plan: `docs/gpui/02-renderer.md`.

| ID | Change | Files | On |
|---|---|---|---|
| F1 | Fractional layout: authored lengths and measured leaf sizes enter Taffy unrounded; post-layout edge snapping still puts every box edge on the device-pixel grid. Upstream rounds each length to a device pixel before layout, so at the web view's zoom 0.95 a 34 CSS px item (32.3 px) becomes 32 px and a list of them drifts 0.3 px per item from Chromium, which lays out in 1/64 px. | `src/taffy.rs`, `src/gpui.rs` | `gpui::set_fractional_layout(true)`; off by default |
| F2 | A root measured with `layout_as_root` returns its fractional size when F1 is on. `uniform_list` measures one item this way and places item *n* at *n* × that height; snapped, a 52 CSS px row at zoom 0.95 (49.4 px) became 49 px and the rows fell 0.4 px a row behind Chromium, 4 px by the tenth. | `src/element.rs`, `src/window.rs`, `src/taffy.rs` | with F1 |
| F3 | Text sits where Chromium puts it. A line's baseline is computed as Blink does (font size floored to 1/64 px, ascent and descent at that size rounded to whole pixels, half the leading floored to a whole pixel), from the element's fractional origin instead of its snapped one; the line height stays fractional. `uniform_list` starts its rows at the list's fractional origin. `NEMORA_TEXT_TRACE` set prints every painted line's position to stderr for `tools/gpui-parity`. Fitted to the reference layout dumps: every content-area height of every Geologica size in all 168 dumps. | `src/elements/text.rs`, `src/elements/uniform_list.rs`, `src/window.rs` | with F1 |
| F4 | A text leaf reports its first baseline to Taffy, so `items_baseline()` aligns text by baselines. Upstream reports none and Taffy falls back to the box's bottom edge: the Songs header's count sat 2.1 px low. | `src/elements/text.rs`, `src/taffy.rs` | with F1 |
| F5 | Box edges are snapped where they land in the window: the node's fractional position in its layout root plus the element offset, rounded once. Upstream rounds the position in the root and the root's offset separately, so a list row's cover at 229.88 + 9.5 landed on 240 where Chromium draws it at 239. | `src/window.rs`, `src/taffy.rs` | with F1 |
