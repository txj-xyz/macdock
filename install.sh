#!/usr/bin/env bash
# One-step installer for MacDock, a macOS-style dock for KDE Plasma 6 (Wayland).
#
#   ./install.sh                 install (or update) and start the dock
#   ./install.sh --uninstall     remove everything this script installed
#   ./install.sh --dry-run       show what would happen without changing anything
#   ./install.sh --no-autostart  don't start the dock at login
#   ./install.sh --yes           don't ask for confirmation
set -uo pipefail

# ==== App configuration ====================================================
APP=macdock
APP_NAME="MacDock"
APP_DESC="A macOS-style dock for KDE Plasma 6 (Wayland)"
# Build + runtime packages for distros without a PKGBUILD path. Only the Arch
# list is tested; the others are best-effort names (a wrong one only warns).
DEPS_DEBIAN="cmake g++ qt6-base-dev qt6-declarative-dev qt6-shadertools-dev qt6-wayland-dev
  libkf6config-dev libkf6coreaddons-dev libkf6dbusaddons-dev libkf6kio-dev libkf6service-dev
  libkf6windowsystem-dev libkf6globalaccel-dev liblayershellqtinterface-dev libkf6screen-dev
  qml6-module-org-kde-kirigami qml6-module-org-kde-pipewire plasma-workspace"
DEPS_FEDORA="cmake gcc-c++ qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qtshadertools-devel
  qt6-qtwayland-devel kf6-kconfig-devel kf6-kcoreaddons-devel kf6-kdbusaddons-devel kf6-kio-devel
  kf6-kservice-devel kf6-kwindowsystem-devel kf6-kglobalaccel-devel layer-shell-qt-devel
  libkscreen-devel kf6-kirigami kpipewire plasma-workspace"
DEPS_SUSE="cmake gcc-c++ qt6-base-devel qt6-declarative-devel qt6-shadertools-devel qt6-wayland-devel
  kf6-kconfig-devel kf6-kcoreaddons-devel kf6-kdbusaddons-devel kf6-kio-devel kf6-kservice-devel
  kf6-kwindowsystem-devel kf6-kglobalaccel-devel layer-shell-qt6-devel libkscreen6-devel
  kf6-kirigami-imports kpipewire6-imports plasma6-workspace"
# KWin only grants these protocols to executables whose desktop entry lists them.
WAYLAND_INTERFACES="org_kde_plasma_window_management,zkde_screencast_unstable_v1,org_kde_plasma_activation_feedback"
# ===========================================================================

SRC=$(cd "$(dirname "$0")" && pwd)
LOG=$(mktemp -t "$APP-install.XXXXXX.log")
AUTOSTART_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$APP.desktop"
OLD_PREFIX="$HOME/.local"                # where earlier versions of this script installed

DRY_RUN=0 ASSUME_YES=0 AUTOSTART=1 MODE=install
for arg in "$@"; do
  case $arg in
    --uninstall) MODE=uninstall ;;
    --dry-run) DRY_RUN=1 ;;
    --no-autostart) AUTOSTART=0 ;;
    -y|--yes) ASSUME_YES=1 ;;
    -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $arg (try --help)"; exit 2 ;;
  esac
done

# --- output ---------------------------------------------------------------
if [[ -t 1 ]]; then
  B=$'\e[1m' DIM=$'\e[2m' RED=$'\e[31m' GRN=$'\e[32m' YEL=$'\e[33m' CYN=$'\e[36m' R=$'\e[0m'
else
  B='' DIM='' RED='' GRN='' YEL='' CYN='' R=''
fi
STEP=0 TOTAL=0

banner() {
  printf '\n%s  %s%s\n' "$B$CYN" "$1" "$R"
  printf '%s  %s%s\n\n' "$DIM" "$2" "$R"
}
step() { STEP=$((STEP + 1)); printf '\n%s[%d/%d] %s%s\n' "$B" "$STEP" "$TOTAL" "$1" "$R"; }
info() { printf '      %s\n' "$*"; }
ok()   { printf '      %s✔%s %s\n' "$GRN" "$R" "$*"; }
warn() { printf '      %s!%s %s\n' "$YEL" "$R" "$*"; }
fail() {
  printf '      %s✖ %s%s\n' "$RED" "$*" "$R"
  if [[ -s $LOG ]]; then
    printf '\n%sLast lines of the log (%s):%s\n' "$DIM" "$LOG" "$R"
    tail -n 15 "$LOG" | sed 's/^/      /'
  fi
  printf '\n%sInstallation stopped. Nothing after this step was changed.%s\n' "$RED" "$R"
  exit 1
}

# run "description" cmd...  : runs with a spinner, output goes to the log
run() {
  local msg=$1; shift
  if ((DRY_RUN)); then
    printf '      %s→%s %s %s(would run: %s)%s\n' "$CYN" "$R" "$msg" "$DIM" "$*" "$R"
    return 0
  fi
  echo "### $msg: $*" >>"$LOG"
  "$@" >>"$LOG" 2>&1 &
  local pid=$! frames='⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏' i=0
  if [[ -t 1 ]]; then
    while kill -0 "$pid" 2>/dev/null; do
      printf '\r      %s%s%s %s' "$CYN" "${frames:i++%${#frames}:1}" "$R" "$msg"
      sleep 0.1
    done
  fi
  local status=0
  wait "$pid" || status=$?
  [[ -t 1 ]] && printf '\r\e[K'
  ((status == 0)) && ok "$msg" || fail "Failed: $msg"
}

# like run, but a failure only warns (for optional steps)
try() {
  local msg=$1; shift
  if ((DRY_RUN)); then run "$msg" "$@"; return 0; fi
  echo "### $msg: $*" >>"$LOG"
  if "$@" >>"$LOG" 2>&1; then ok "$msg"; else warn "Skipped: $msg (see $LOG)"; fi
}

confirm() {
  ((ASSUME_YES || DRY_RUN)) && return 0
  read -r -p "      $1 [Y/n] " reply
  [[ -z $reply || $reply =~ ^[Yy] ]]
}

# --- system detection -----------------------------------------------------
detect_distro() {
  local id='' like=''
  if [[ -r /etc/os-release ]]; then
    id=$(. /etc/os-release; echo "${ID:-}")
    like=$(. /etc/os-release; echo "${ID_LIKE:-}")
    PRETTY=$(. /etc/os-release; echo "${PRETTY_NAME:-$id}")
  fi
  case " $id $like " in
    *" arch "*) FAMILY=arch ;;
    *" debian "*|*" ubuntu "*) FAMILY=debian ;;
    *" fedora "*|*" rhel "*) FAMILY=fedora ;;
    *" suse "*|*" opensuse "*) FAMILY=suse ;;
    *) FAMILY=unknown ;;
  esac
  # Testing hook: INSTALL_FAMILY=debian ./install.sh --dry-run previews another distro's path.
  FAMILY=${INSTALL_FAMILY:-$FAMILY}
  if [[ $FAMILY == arch ]]; then PREFIX=/usr; else PREFIX=/usr/local; fi
  BIN=$PREFIX/bin/$APP
  MANIFEST=$PREFIX/lib/$APP/.installed-files   # non-Arch installs only
}

sudo_keepalive() {
  ((DRY_RUN)) && return 0
  info "Some steps need administrator rights. You may be asked for your password once."
  sudo -v || fail "could not get administrator rights"
  ( while kill -0 $$ 2>/dev/null; do sudo -n -v 2>/dev/null; sleep 50; done ) &
  KEEPALIVE=$!
  trap 'kill "$KEEPALIVE" 2>/dev/null' EXIT
}

# --- dock helpers ----------------------------------------------------------
stop_dock() {
  pgrep -x "$APP" >/dev/null || return 0
  pkill -x "$APP" || true
  for _ in $(seq 30); do pgrep -x "$APP" >/dev/null || return 0; sleep 0.1; done
}

start_dock() {
  (cd / && setsid -f "$BIN" </dev/null >/dev/null 2>&1)
}

# Give back what the dock changed in KWin: the Meta key and the Glass effect.
restore_kwin() {
  command -v kreadconfig6 >/dev/null || return 0
  local ours="macdock.macdock,/MacDock,org.macdock.Dock,MetaKeyPressed"
  if [[ "$(kreadconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta)" == "$ours" ]]; then
    local prev; prev="$(kreadconfig6 --file macdockrc --group Restore --key metaShortcut)"
    if [[ -z "$prev" || "$prev" == "__default__" ]]; then
      kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta --delete
    else
      kwriteconfig6 --file kwinrc --group ModifierOnlyShortcuts --key Meta "$prev"
    fi
  fi
  if [[ "$(kreadconfig6 --file macdockrc --group Restore --key glassEnabledByDock)" == "true" ]]; then
    kwriteconfig6 --file kwinrc --group Plugins --key glassEnabled false
    qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.unloadEffect glass >/dev/null 2>&1 || true
    if [[ "$(kreadconfig6 --file macdockrc --group Restore --key blurWasEnabled)" == "true" ]]; then
      kwriteconfig6 --file kwinrc --group Plugins --key blurEnabled true
      qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.loadEffect blur >/dev/null 2>&1 || true
    fi
    kwriteconfig6 --file macdockrc --group Restore --key glassEnabledByDock false
  fi
  qdbus6 org.kde.KWin /KWin reconfigure >/dev/null 2>&1 || true
}

# Genie minimize animation = KWin's Magic Lamp effect (instead of Squash).
enable_genie() {
  kwriteconfig6 --file kwinrc --group Plugins --key magiclampEnabled true
  kwriteconfig6 --file kwinrc --group Plugins --key squashEnabled false
  qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.unloadEffect squash >/dev/null 2>&1 || true
  qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.loadEffect magiclamp >/dev/null 2>&1 || true
}

write_autostart() {
  mkdir -p "$(dirname "$AUTOSTART_FILE")"
  cat >"$AUTOSTART_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=$APP_NAME
Comment=$APP_DESC
Exec=$BIN
Icon=$APP
Terminal=false
X-KDE-autostart-phase=2
X-KDE-Wayland-Interfaces=$WAYLAND_INTERFACES
EOF
}

# Earlier versions installed into ~/.local; that copy would shadow the new one.
remove_old_user_install() {
  rm -f "$OLD_PREFIX/bin/$APP" \
        "$OLD_PREFIX/share/applications/$APP.desktop" \
        "$OLD_PREFIX/share/icons/hicolor/scalable/apps/$APP.svg"
}
has_old_user_install() {
  [[ -e "$OLD_PREFIX/bin/$APP" || -e "$OLD_PREFIX/share/applications/$APP.desktop" ]]
}

refresh_menu() {
  command -v kbuildsycoca6 >/dev/null && kbuildsycoca6 >/dev/null 2>&1
  update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null
  true
}

# --- install steps --------------------------------------------------------
install_deps() {
  local deps
  case $FAMILY in
    arch)
      local need=() p
      for p in base-devel cmake; do pacman -Qq "$p" &>/dev/null || need+=("$p"); done
      if ((${#need[@]})); then
        run "Installing build tools with pacman (${need[*]})" sudo pacman -S --needed --noconfirm "${need[@]}"
      else
        ok "Build tools are already installed"
      fi
      info "${DIM}The package build pulls in the remaining KDE/Qt libraries itself.${R}"
      return ;;
    debian) deps=$DEPS_DEBIAN ;;
    fedora) deps=$DEPS_FEDORA ;;
    suse)   deps=$DEPS_SUSE ;;
    *) warn "Unknown distribution: install Qt 6, KDE Frameworks 6 and Plasma 6 development packages yourself."
       return ;;
  esac
  deps=$(echo $deps)  # flatten newlines
  info "Installing: $deps"
  # shellcheck disable=SC2086  # word splitting of the package list is intended
  case $FAMILY in
    debian) try "Installing packages with apt" sudo sh -c "apt-get update && apt-get install -y $deps" ;;
    fedora) try "Installing packages with dnf" sudo dnf install -y $deps ;;
    suse)   try "Installing packages with zypper" sudo zypper --non-interactive install $deps ;;
  esac
}

install_app_arch() {
  local build
  build=$(mktemp -d -t "$APP-build.XXXXXX")
  run "Bundling the source" "$SRC/packaging/arch/make-tarball.sh"
  ((DRY_RUN)) || cp "$SRC"/packaging/arch/PKGBUILD "$SRC"/packaging/arch/"$APP"-*.tar.gz "$build/"
  run "Building the package (makepkg; this takes a minute)" sh -c "cd '$build' && makepkg -f -s --noconfirm"
  run "Installing the package with pacman" sh -c "sudo pacman -U --noconfirm '$build'/$APP-*.pkg.tar.zst"
  rm -rf "$build"
  ((DRY_RUN)) || rm -f "$SRC"/packaging/arch/"$APP"-*.tar.gz
  info "Installed as a system package, so ${B}sudo pacman -R $APP${R} also removes it."
}

install_app_generic() {
  local build
  build=$(mktemp -d -t "$APP-build.XXXXXX")
  run "Configuring the build" cmake -S "$SRC" -B "$build" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$PREFIX"
  run "Compiling (this takes a minute)" cmake --build "$build" -j"$(nproc)"
  run "Installing to $PREFIX" sudo cmake --install "$build"
  run "Recording installed files" sudo install -Dm644 "$build/install_manifest.txt" "$MANIFEST"
  rm -rf "$build"
}

do_install() {
  TOTAL=5
  banner "$APP_NAME installer" "$APP_DESC"
  ((DRY_RUN)) && printf '      %sDry run: nothing will be changed.%s\n' "$YEL" "$R"

  step "Checking your system"
  [[ $EUID -eq 0 ]] && fail "Run this as your normal user, not root (it will ask for sudo when needed)."
  detect_distro
  ok "Detected: ${PRETTY:-unknown} (${FAMILY})"
  command -v sudo >/dev/null || fail "sudo is required"
  if [[ ${XDG_CURRENT_DESKTOP:-} == *KDE* && ${XDG_SESSION_TYPE:-} == wayland ]]; then
    ok "Running KDE Plasma on Wayland"
  else
    warn "MacDock needs KDE Plasma 6 on Wayland; this session is ${XDG_CURRENT_DESKTOP:-unknown}/${XDG_SESSION_TYPE:-unknown}."
  fi
  info "This will install:"
  info "  • the '$APP' command in $PREFIX/bin and an app-menu entry \"$APP_NAME\""
  ((AUTOSTART)) && info "  • a login item so the dock starts with Plasma"
  info "  • KWin's Genie (Magic Lamp) minimize effect"
  has_old_user_install && info "  • and remove an older copy from ~/.local"
  confirm "Continue?" || { echo "      Cancelled."; exit 0; }
  sudo_keepalive

  step "Installing dependencies"
  install_deps

  step "Building and installing $APP_NAME"
  if [[ $FAMILY == arch ]]; then install_app_arch; else install_app_generic; fi

  step "Setting up your desktop"
  run "Stopping the running dock" stop_dock
  if has_old_user_install || ((DRY_RUN)); then
    run "Removing the old copy in ~/.local" remove_old_user_install
  fi
  # KWin matches the trusted desktop entry by absolute Exec path, so the
  # service cache must know about the freshly installed one.
  run "Refreshing the app menu" refresh_menu
  if ((AUTOSTART)); then
    run "Starting the dock at login" write_autostart
  else
    info "Skipped starting at login (--no-autostart)"
  fi
  if command -v kwriteconfig6 >/dev/null || ((DRY_RUN)); then
    try "Enabling the Genie minimize effect" enable_genie
  fi

  step "Starting $APP_NAME"
  post_install_check

  printf '\n%s%s✔ Done!%s\n' "$B" "$GRN" "$R"
  info "Right-click the dock for options; open ${B}$APP_NAME${R} from the app menu again for its settings."
  info "Optional: install ${B}kwin-effects-glass-git${R} (AUR) for the Liquid Glass theme."
  info "To remove it later: ${B}$SRC/install.sh --uninstall${R}"
  ((DRY_RUN)) || info "${DIM}Install log: $LOG${R}"
}

post_install_check() {
  if ((DRY_RUN)); then
    run "Starting the dock" start_dock
    return
  fi
  if [[ ! -x $BIN ]]; then warn "$BIN is missing; check the log: $LOG"; return; fi
  ok "Installed $BIN"
  if grep -qs "X-KDE-Wayland-Interfaces" "$PREFIX/share/applications/$APP.desktop"; then
    ok "KWin will trust the dock (window list and previews)"
  else
    warn "The desktop entry is missing; window previews and the app list may not work"
  fi
  if [[ -z ${WAYLAND_DISPLAY:-} ]]; then
    warn "Not in a Wayland session; log into Plasma (Wayland) and run: $BIN"
    return
  fi
  start_dock
  local _
  for _ in $(seq 30); do pgrep -x "$APP" >/dev/null && break; sleep 0.1; done
  if pgrep -x "$APP" >/dev/null; then
    ok "The dock is running"
  else
    warn "The dock didn't start; run '$BIN' in a terminal to see why"
  fi
}

do_uninstall() {
  TOTAL=2
  banner "$APP_NAME uninstaller" "Removes the dock, its menu entry and login item, and restores KWin settings"
  detect_distro
  confirm "Remove $APP_NAME?" || { echo "      Cancelled."; exit 0; }
  sudo_keepalive

  step "Removing $APP_NAME"
  run "Stopping the dock" stop_dock
  run "Restoring KWin settings (Meta key, Glass effect)" restore_kwin
  local found=0 f
  if command -v pacman >/dev/null && pacman -Qq "$APP" &>/dev/null; then
    run "Removing the package with pacman" sudo pacman -R --noconfirm "$APP"
    found=1
  fi
  for f in /usr/local/lib/$APP/.installed-files; do
    [[ -f $f ]] || continue
    while IFS= read -r line; do
      [[ -n $line ]] && run "Removing $line" sudo rm -f "$line"
    done <"$f"
    run "Removing /usr/local/lib/$APP" sudo rm -rf "/usr/local/lib/$APP"
    found=1
  done
  if has_old_user_install; then
    run "Removing the old copy in ~/.local" remove_old_user_install
    found=1
  fi
  ((found)) || warn "$APP_NAME does not seem to be installed"

  step "Cleaning up"
  [[ -f $AUTOSTART_FILE ]] && run "Removing the login item" rm -f "$AUTOSTART_FILE"
  run "Refreshing the app menu" refresh_menu
  printf '\n%s%s✔ Removed.%s\n' "$B" "$GRN" "$R"
  info "Your settings are kept in ~/.config/macdockrc (delete it to start fresh)."
}

((DRY_RUN)) && rm -f "$LOG"
if [[ $MODE == uninstall ]]; then do_uninstall; else do_install; fi
