<h1 align="center">
  <img src="docs/images/banner.webp" alt="MacDock: a Liquid Glass dock for KDE Plasma 6" width="100%">
</h1>

A macOS-style dock for KDE Plasma 6 on Wayland, built with Qt 6 / QML and KDE Frameworks.
It runs as a `wlr-layer-shell` surface under KWin and uses Plasma's own task-manager
backend, so windows, launchers, icons and grouping behave like the native Plasma task
manager.

## Screenshots

The [Rust version](#the-rust-rewrite-alpha):

![The dock, magnified around the pointer](docs/images/dock.webp)

| | |
|---|---|
| ![General settings](docs/images/settings.webp) | ![Appearance settings with the glass presets and sliders](docs/images/appearance.webp) |
| ![The settings in light mode](docs/images/appearance-light.webp) | ![The menu of an app](docs/images/menu.webp) |

The Qt version:

<img width="973" src="https://github.com/user-attachments/assets/1a791c7d-7080-4df3-97c0-1ddf7a770092" />

## Install

Requires **KDE Plasma 6 on Wayland**.

```sh
git clone git@github.com:txj-xyz/macdock.git
cd macdock
./install.sh                 # build, install, launch at login, start the dock
./install.sh --no-autostart  # same, without the login item
./install.sh --dry-run       # preview every step without changing anything
./install.sh --uninstall     # remove it and restore KWin settings
```

On Arch (and CachyOS, EndeavourOS, Manjaro…) the installer builds a real package from
`packaging/arch/PKGBUILD`, so `sudo pacman -R macdock` works too. On Debian/Ubuntu, Fedora and
openSUSE it builds with CMake and installs into `/usr/local`; those paths are best-effort and
untested, and need a release that ships Plasma 6.

Optionally, for Liquid Glass that also bends windows behind the dock, install
[kwin-effects-glass](https://github.com/4v3ngR/kwin-effects-glass) (`yay -S kwin-effects-glass-git`).

For macOS-style icons, install a macOS-like icon theme such as
[MacTahoe](https://github.com/vinceliuice/MacTahoe-icon-theme) (`yay -S mactahoe-icon-theme-git`).

Launching **MacDock** again while it is running (or `macdock --settings`) opens its settings.

## Features

| | |
|---|---|
| **Pinning by drag & drop** | Drag an app from the launcher (Kickoff), a `.desktop` file, or Dolphin onto the dock to pin it where you drop it. Drag icons along the dock to reorder; the order is saved. Drag an icon off the dock (or onto the Trash) to unpin it, with the "poof". |
| **Window previews** | Hover a running app for live thumbnails of its windows (KWin screencast via PipeWire). Click to switch, use the red button or middle-click to close, and hovering a thumbnail highlights that window. Toggle under *Settings → Windows*. |
| **Auto-hide** | Slides away and comes back when the pointer reaches the bottom edge. Reveal and hide delays are configurable. |
| **Dodge windows** | Stays visible until a window overlaps the dock area, then hides (optionally only for the active window). Toggle under *Settings → Visibility*. |
| **Genie minimize** | Each window's minimize target is published as its dock icon, and KWin's Magic Lamp effect animates into it. The installer enables Magic Lamp; *Settings → Minimize windows using* switches between Genie and Scale. |
| **Magnification** | Cosine falloff around the pointer. The dock grows outwards while the icon under the cursor stays put, as on macOS. |
| **Liquid Glass theme** | Rounded glass slab with a directional specular rim, lensing edge and soft shadow (a GLSL shader), plus KWin blur and saturation behind it. Follows the system light/dark scheme, or can be forced. |
| **Native KDE icons** | Icons come from your icon theme and the apps' desktop files, the same way Plasma resolves them. |
| **macOS-style icons** | *Settings → Appearance → macOS-style icons* switches only the dock to an installed macOS-like icon theme ([MacTahoe](https://github.com/vinceliuice/MacTahoe-icon-theme), WhiteSur…), leaving the rest of the desktop alone. Apps the set lacks keep your usual icon. Install one with `yay -S mactahoe-icon-theme-git` (or the *Install…* button). |
| **Your own icons** | *Settings → Appearance → Use my own icons* lets the dock use image files you supply, such as genuine macOS `.icns` icons copied from a Mac you own (MacDock never ships Apple artwork). Drop `.icns`/`.png`/`.svg` files into `~/.local/share/macdock/icons`, named after the app (`Firefox.icns`, `org.kde.dolphin.png`; `trash`/`trash-full` for the Trash), or right-click an app → *Options → Change Icon…*. They take precedence over any icon theme. |
| **Meta (Windows) key** | Tapping Meta opens Plasma's launcher as usual and also shows a hidden dock; tap again to hide both. MacDock listens for Plasma's "Activate Application Launcher" global shortcut instead of taking over the key. There's also a "Show/Hide Dock" shortcut you can bind in *System Settings → Shortcuts → MacDock*. |
| **Liquid Glass** | *Settings → Appearance → Theme → Liquid Glass* turns the dock into a convex glass slab that refracts, frosts and rim-lights the wallpaper behind it, using the optics of [liquidglass.dev](https://liquidglass.dev) ([source](https://github.com/gentpan/liquidglass), MIT) ported to a Qt shader (`shaders/liquidglass.frag`). A Wayland client can't read what is behind it, so like the library it refracts an aligned copy of the backdrop: the Plasma wallpaper of the dock's screen. While a window is behind the dock it fades to frosted glass. Optionally, the [kwin-effects-glass](https://github.com/4v3ngR/kwin-effects-glass) KWin effect (`yay -S kwin-effects-glass-git`) also bends windows behind the dock and its menus. |
| **Performance themes** | *Settings → Appearance → Theme → Dark / Light* draws flat, opaque panels with no glass shader, blur, shadows or KWin Glass effect, for the lowest GPU cost. |
| **Launch at login** | Toggle in Settings (on by default after `install.sh`). |
| **Also** | Running indicators, launch bounce, attention bounce, Unity badge counts and progress bars (Discord, Telegram, Thunderbird…), app jump-list actions in the context menu, *Keep in Dock* / *Open at Login* / *Edit Application…* (change the launch command and arguments) / *Force Quit*, *Show All Windows* (KWin Window View), *Hide*, *Quit*, scroll to cycle windows, folder stacks (Downloads by default, drop a folder on the right side to add one), Trash with drop-to-trash and *Empty Trash*, open files by dropping them on an app, drag the separator to resize, multi-monitor screen selection. |

## Notes

- **KWin trust.** KWin only grants the window-management, screencast and startup-feedback
  protocols to executables whose desktop entry lists them in `X-KDE-Wayland-Interfaces`,
  matched by absolute `Exec` path. Run the *installed* binary (`~/.local/bin/macdock`);
  a binary run straight from `build/` will show only pinned launchers and no thumbnails.
- **Frosted glass needs KWin's Blur effect.** If it is disabled, the dock draws an opaque
  glass instead, and *Settings → Appearance* offers to enable it.
- **Existing Plasma panel.** A bottom Plasma panel with its own task manager will compete
  for the same screen edge and for minimize targets. Move that panel to the top or remove
  its task manager.
- **Settings** live in `~/.config/macdockrc`. On first run, pinned apps are imported from
  Plasma's task manager.

## Layout

```
src/   C++ backend exposed to QML
  dockcontroller   layer-shell setup, input region, blur region, exclusive zone, screen (KScreen primary)
  docksystem       KWin effects/D-Bus, autostart, app actions, URL opening (xdg-activation), Trash
  docksettings     KConfig-backed settings (all Q_PROPERTYs persisted automatically)
  folderstackmodel live folder listing for stacks
  launcherentries  Unity LauncherEntry badges/progress listener
qml/   UI: Main (layout, magnification, visibility, DnD, menus), TaskDelegate, DockIcon,
       GlassPanel, GlassMenu, PreviewPopup, WindowThumbnail, StackPopup, ConfirmDialog, SettingsWindow
shaders/glass.frag   Liquid Glass panel shader
```

`macdock --selftest` drives the UI through hover-magnify, previews, menus, stacks, auto-hide,
dodge, reorder and pin/unpin. It restores everything it changes and quits. Useful with screenshots.

## The Rust rewrite (alpha)

`crates/macdock` is a rewrite in Rust on [gpui](https://github.com/zed-industries/gpui), with the
Liquid Glass shaders and materials of [rust-glass](https://github.com/masterkpg/rust-glass). It reads
and writes the same `~/.config/macdockrc`. The Qt version is still what `install.sh` installs.

- With KWin's [Glass effect](https://github.com/4v3ngR/kwin-effects-glass) (AUR: `kwin-effects-glass-git`)
  the dock, its menus and its settings bend and blur whatever is behind them, windows included. The
  Liquid Glass settings are passed on to the effect, which also uses them for any other windows it is
  set up for.
- Without it, the dock draws rust-glass's own glass out of the wallpaper, and turns into frosted glass
  while a window is behind it: a Wayland app cannot see other windows.
- The settings window is see-through, in the style of rust-glass's demo, with two presets,
  *rust-glass Clear* and *rust-glass Regular*.

It cannot run at the same time as the Qt version. Either download the `linux-x86_64.tar.gz` of a
[release](https://github.com/txj-xyz/macdock/releases) (for glibc 2.39 or newer), unpack it and run
this in its folder:

```sh
# keep the file name: KWin's glass effect knows the dock by it
install -Dm755 macdock ~/.local/lib/macdock/macdock
install -Dm644 macdock.svg ~/.local/share/icons/hicolor/scalable/apps/macdock.svg
```

or build it, with Rust 1.98 or newer:

```sh
cargo build --release
install -Dm755 target/release/macdock ~/.local/lib/macdock/macdock
install -Dm644 data/macdock.svg ~/.local/share/icons/hicolor/scalable/apps/macdock.svg
```

Then, both ways:

```sh
# KWin only lets apps with such an entry see and control windows
cat > ~/.local/share/applications/macdock-rust.desktop <<EOF
[Desktop Entry]
Type=Application
Name=MacDock (Rust)
Exec=$HOME/.local/lib/macdock/macdock
Icon=macdock
NoDisplay=true
X-KDE-Wayland-Interfaces=org_kde_plasma_window_management
EOF
kbuildsycoca6

~/.local/lib/macdock/macdock
```

*Settings → General → Launch Dock at login* makes it the one that starts with Plasma. To try it next to
a running dock, on another screen and without touching the Meta key:

```sh
MACDOCK_ASIDE=1 MACDOCK_OUTPUT=HDMI-A-1 target/release/macdock
```

rust-glass is a UI framework of its own, not a gpui component. Its shaders run, unchanged, inside
gpui's renderer, which is why gpui is patched in `vendor/` (see `vendor/README.md`).

Not there yet: window previews, choosing an icon per app, KWin's Glass and Genie switches, and
packaging.

The icons in the pictures are from [MacTahoe](https://github.com/vinceliuice/MacTahoe-icon-theme).
