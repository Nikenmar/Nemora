# Nemora's changes to gpui-pre 0.3.16

This folder is gpui-pre 0.3.16 as published on crates.io (commit 8befc3d4 holds it unchanged),
patched into `apps/desktop-native` through `[patch.crates-io]`. Every change is listed here, with
the reason and how it is switched on. Plan: `docs/gpui/02-renderer.md`.

| ID | Change | Files | On |
|---|---|---|---|
| F1 | Fractional layout: authored lengths and measured leaf sizes enter Taffy unrounded; post-layout edge snapping still puts every box edge on the device-pixel grid. Upstream rounds each length to a device pixel before layout, so at the web view's zoom 0.95 a 34 CSS px item (32.3 px) becomes 32 px and a list of them drifts 0.3 px per item from Chromium, which lays out in 1/64 px. | `src/taffy.rs`, `src/gpui.rs` | `gpui::set_fractional_layout(true)`; off by default |
| F2 | A root measured with `layout_as_root` returns its fractional size when F1 is on. `uniform_list` measures one item this way and places item *n* at *n* × that height; snapped, a 52 CSS px row at zoom 0.95 (49.4 px) became 49 px and the rows fell 0.4 px a row behind Chromium, 4 px by the tenth. | `src/element.rs`, `src/window.rs`, `src/taffy.rs` | with F1 |
