# MacDock

<img width="973" src="https://github.com/user-attachments/assets/1a791c7d-7080-4df3-97c0-1ddf7a770092" />

<br>

A macOS-style dock for KDE Plasma 6 on Wayland, built with Qt 6 / QML and KDE Frameworks.
It runs as a `wlr-layer-shell` surface under KWin and uses Plasma's own task-manager
backend, so windows, launchers, icons and grouping behave like the native Plasma task
manager.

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

For the Liquid Glass theme, also install
[kwin-effects-glass](https://github.com/4v3ngR/kwin-effects-glass) (`yay -S kwin-effects-glass-git`).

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
| **Meta (Windows) key** | Tapping Meta opens Plasma's launcher as usual and also shows a hidden dock; tap again to hide both. MacDock listens for Plasma's "Activate Application Launcher" global shortcut instead of taking over the key. There's also a "Show/Hide Dock" shortcut you can bind in *System Settings → Shortcuts → MacDock*. |
| **Liquid Glass** | *Settings → Appearance → Theme → Liquid Glass* uses the [kwin-effects-glass](https://github.com/4v3ngR/kwin-effects-glass) KWin effect for real refraction behind the dock, scoped to MacDock only. It has to be installed separately (`yay -S kwin-effects-glass-git`); until then the dock uses its own glass. |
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
