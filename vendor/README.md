# Vendored crates

- `gpui`, `gpui_renderer_wgpu`: the 0.3.0 releases from crates.io (Apache-2.0,
  <https://github.com/zed-industries/gpui>) plus one feature, `Window::paint_glass`.
  Every change is marked `MacDock patch`.
- `gpui_platform_linux`: the 0.3.0 release, and in `gpui` the file
  `drop_guard.rs`: only so that they build with Rust 1.98. Not needed from the
  Rust release gpui itself asks for (1.100).
- `gpui_renderer_wgpu/src/glass/*.wgsl`: the Liquid Glass shaders of
  <https://github.com/MasterKPG/rust-glass> (MIT OR Apache-2.0) at commit
  `9498b9bfe447c5d309d02ef08ca48fe99c85915c`, unmodified.

The Qt version's `shaders/liquidglass.frag` is ported from
<https://github.com/gentpan/liquidglass> (MIT, see `shaders/LICENSE-liquidglass`), which is not
included here.
