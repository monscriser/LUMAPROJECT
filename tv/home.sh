#!/bin/sh
# Optional native Home replacement. The webosbrew hook has no .sh suffix.
STATE=/var/lib/luma-home
# The cold-boot hook is a symlink to the copied $STATE/home.sh: find luma-helper beside its target.
SCRIPT=$0
if [ -L "$SCRIPT" ]; then
  LINK=$(readlink "$SCRIPT") || exit 1
  case "$LINK" in /*) SCRIPT=$LINK ;; *) SCRIPT=$(dirname -- "$SCRIPT")/$LINK ;; esac
fi
SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$SCRIPT")" && pwd) || exit 1
COMMAND=${1:-boot}
case "$COMMAND" in
  enable|disable|restore|status|apply|boot|early|pin|unpin|startup-home|raise|cover-logo) ;;
  *) printf '%s\n' 'Usage: home.sh enable [APP_DIR] [HOME_ID] | disable | restore | status | startup-home on|off' >&2; exit 1 ;;
esac
[ "$(id -u)" = 0 ] || { printf '%s\n' 'Run as root.' >&2; exit 1; }
# boot only schedules the copied $STATE/home.sh apply, which checks for the helper itself; the
# early and pin fast paths are shell only.
case "$COMMAND" in
  boot|early|pin|raise|cover-logo) ;;
  *) [ -x "$SCRIPT_DIR/luma-helper" ] ||
    { printf '%s\n' 'The native Luma TV helper is missing.' >&2; exit 1; } ;;
esac
if [ "$COMMAND" = enable ] && grep -q 'release [569]\.' /etc/starfish-release 2>/dev/null; then
  printf '%s\n' \
    'Enabling Luma Home (webOS 5/6/24) will:' \
    '  1. Close any running normal Luma instance.' \
    "  2. Create $STATE with integration scripts and saved state." \
    "  3. Bind-mount Luma's executable over the selected LG Home executable." \
    "     LG's Home manifest and role stay; Luma registers with SAM itself." \
    '  4. Stop the previous Home process and launch Luma as Home.' \
    '  5. Install /var/lib/webosbrew/init.d/64-luma-home to reapply the mount at cold boot.' \
    '  6. Register the LS2 service com.webos.service.lumahome (luma-early) and a compositor key' \
    '     filter, so a cold boot opens Luma at about 20 s instead of after the Homebrew hooks.' \
    '  Power-on and Back/Exit keep the TV input policy unless startup-home is explicitly enabled.' \
    '' \
    "LG Home's original executable remains underneath the mount." \
    'Home Auto Launch and Quick Start+ retain their current settings.' \
    "Restore LG Home with: sh $STATE/home.sh disable" \
    ''
elif [ "$COMMAND" = enable ]; then
  printf '%s\n' \
    'Enabling Luma Home will:' \
    '  1. Close any running normal Luma instance.' \
    "  2. Create $STATE with integration scripts, saved state and a staged native Home app linked to Luma." \
    "  3. Bind-mount $STATE/app over /usr/palm/applications/com.webos.app.home." \
    '  4. Temporarily block and release Home so SAM rereads its manifest.' \
    '  5. Stop the previous Home process and launch Luma as Home.' \
    '  6. Install /var/lib/webosbrew/init.d/64-luma-home to reapply the mount at cold boot.' \
    '' \
    "LG Home's original files remain underneath the mount." \
    'Home Auto Launch and Quick Start+ retain their current settings.' \
    "Restore LG Home with: sh $STATE/home.sh disable" \
    ''
fi
if [ "$COMMAND" = enable ]; then
  printf '%s\n' "Selected Home target: ${3:-saved target, otherwise com.webos.app.home}"

  while :; do
    printf '%s' 'Apply these changes? [y/n]: '
    if ! IFS= read -r answer; then
      printf '\n%s\n' 'Cancelled. No Home integration changes applied.'
      exit 1
    fi
    case "$answer" in
      y|Y) break ;;
      n|N) printf '%s\n' 'Cancelled. No Home integration changes applied.'; exit 0 ;;
      *) printf '%s\n' 'Please answer y or n.' ;;
    esac
  done
fi
[ ! -L "$STATE" ] || exit 1
if [ ! -d "$STATE" ]; then mkdir -m 755 "$STATE" || exit 1; fi
[ "$(stat -c %u "$STATE")" = 0 ] || exit 1
MARKER=/var/run/luma-home
# bootd opens physicalLastSourceAppId from EIM's lastinput at every power-on: Live TV before Luma.
# A read-only copy naming Home is bind-mounted over it (EIM's in-place rewrite then fails
# harmlessly; EIM keeps the real input in memory). bootd reads the file ~14 s into a cold boot,
# before any hook, so the file underneath names Home too.
LASTINPUT=/var/lib/eim/lastinput
PINNED=$STATE/lastinput
luna_setting() {
  /usr/bin/luna-send -n 1 -w 4000 "luna://com.webos.settingsservice/$1" "$2" </dev/null 2>/dev/null
}
pin_lastinput() {
  [ -f "$STATE/startup-home" ] || return 0
  grep -q " $LASTINPUT " /proc/mounts && return 0
  [ -f "$LASTINPUT" ] && [ -f "$PINNED" ] || return 1
  cmp -s "$PINNED" "$LASTINPUT" || cat "$PINNED" >"$LASTINPUT" || return 1
  if ! { mount --bind "$PINNED" "$LASTINPUT" && mount -o remount,ro,bind "$LASTINPUT"; }; then
    umount "$LASTINPUT" 2>/dev/null
    return 1
  fi
}
# webOS 25's Quick Start+ cover renders its own app title even when SAM has a splash image.
# Add the installed mark only for our staged Home, with the system text as a fallback.
cover_logo() {
  cover=/usr/lib/qml/CoverUI/UserInterfaceLayer/Containers/MainView.qml
  output=$STATE/wake-cover.qml
  case "$1" in
    off)
      [ -f "$output" ] && [ -f "$cover" ] || return 0
      grep -Fq " $cover " /proc/mounts || return 0
      [ "$(stat -c '%d %i' "$output")" = "$(stat -c '%d %i' "$cover")" ] || return 0
      umount "$cover"
      return
      ;;
    on) ;;
    *) return 1 ;;
  esac
  [ -f "$STATE/startup-home" ] && [ -r "$STATE/boot-logo.png" ] || return 0
  grep -q '"method": "manifest"' "$STATE/state.json" || return 0
  grep -q '"enabled": true' "$STATE/state.json" || return 0
  grep -Eq '"homeId": "com\.webos\.app\.home"' "$STATE/state.json" || return 0
  [ -f "$cover" ] || return 0
  if grep -Fq " $cover " /proc/mounts; then
    [ -f "$output" ] && [ "$(stat -c '%d %i' "$output")" = "$(stat -c '%d %i' "$cover")" ]
    return
  fi
  temporary=$(mktemp "$STATE/wake-cover.XXXXXX") || return 1
  if ! awk '
    !inserted && /^[[:space:]]+Text[[:space:]]*\{/ {
      print "        Image {"
      print "            id: monsLumaWakeMark"
      print "            anchors.horizontalCenter: parent.horizontalCenter"
      print "            width: styleSheet.getRValue(160)"
      print "            height: width"
      print "            fillMode: Image.PreserveAspectFit"
      print "            source: \"file:///var/lib/luma-home/boot-logo.png\""
      print "            visible: !systemProperties.supportsBNO && !systemProperties.isStolenDevice"
      print "                     && !!systemProperties.appToLaunch"
      print "                     && systemProperties.appToLaunch.id === \"com.webos.app.home\""
      print "                     && status === Image.Ready"
      print "        }"
      print ""
      inserted = 1
    }
    /objectName: "mainTitle"/ { title_object++ }
    /^[[:space:]]+id: logoText[[:space:]]*$/ { loading_object++ }
    /visible: systemProperties\.appNameToLaunch !== undefined && logoText\.visible/ {
      column = index($0, "visible: ")
      $0 = substr($0, 1, column + 8) "!monsLumaWakeMark.visible && " substr($0, column + 9)
      title_rule++
    }
    /visible: !systemProperties\.supportsBNO.*hasConfiguration/ {
      column = index($0, "visible: ")
      $0 = substr($0, 1, column + 8) "!monsLumaWakeMark.visible && " substr($0, column + 9)
      loading_rule++
    }
    { print }
    END {
      if (inserted != 1 || title_object != 1 || loading_object != 1 ||
          title_rule != 1 || loading_rule != 1) exit 1
    }
  ' "$cover" >"$temporary" || ! chmod 644 "$temporary" || ! mv -f "$temporary" "$output"; then
    rm -f "$temporary"
    return 1
  fi
  mount --bind "$output" "$cover"
}

if [ "$COMMAND" = cover-logo ]; then cover_logo "${2:-on}"; exit $?; fi
# The boot fast path uses the JSON prepared when the owner opts in; restoration uses the native
# helper's JSON parser, never a key-order-dependent text substitution.
if [ "$COMMAND" = pin ]; then pin_lastinput; exit; fi
if [ "$COMMAND" = early ] || [ "$COMMAND" = boot ]; then
  # The Home target chosen at enable (luma-helper home); configurations without one use home.
  HOME_ID=$(sed -n 's/^  "homeId": "\([^"]*\)".*/\1/p' "$STATE/state.json" 2>/dev/null)
  case "${HOME_ID:=com.webos.app.home}" in
    com.webos.app.home|com.webos.app.fullhome) ;;
    *) printf '%s\n' "Unsupported Home target: $HOME_ID" >&2; exit 1 ;;
  esac
  EXE=/usr/bin/$HOME_ID
fi
if [ "$COMMAND" = early ] && grep -q '"method": "manifest"' "$STATE/state.json" 2>/dev/null; then
  # webOS 24/25 (manifest method), from luma-early through the key filter, ~20 s into a cold boot. The
  # helper mounts the Home app and stops LG's Home; the filter opens Luma (the helper also opens it
  # when LG's Home was in front, as apply does).
  # Shares the lock with the boot hook, so a late hook cannot run a second apply on top of this one.
  # Logged, because luma-early discards this program's output: the first line dates the routing of
  # the early call, the helper's timed luna calls and the last line its exit code.
  printf '%s early: start (uptime %s)\n' "$(date)" "$(cut -d' ' -f1 /proc/uptime)" >>"$STATE/boot.log"
  exec 9>"$STATE/lock"
  flock -w 10 9 || exit 1
  "$SCRIPT_DIR/luma-helper" home early "$SCRIPT_DIR" "" 2>>"$STATE/boot.log"
  rc=$?
  printf '%s early: helper exit %s (uptime %s)\n' "$(date)" "$rc" "$(cut -d' ' -f1 /proc/uptime)" >>"$STATE/boot.log"
  exit "$rc"
fi
if [ "$COMMAND" = early ]; then
  # From luma-early, ~18 s into a cold boot (see src/bin/luma-early.rs): the executable method's
  # mount without Node, which would cost seconds under boot load. Opens nothing; the key filter
  # launches Home once this succeeded. Any failure leaves the boot hook below to do it.
  exec 9>"$STATE/lock"
  flock -w 10 9 || exit 1
  config=$(cat "$STATE/state.json" 2>/dev/null) || exit 1
  case "$config" in *'"enabled": true'*) ;; *) exit 1 ;; esac
  case "$config" in *'"method": "executable"'*) ;; *) exit 1 ;; esac
  app=$(printf '%s\n' "$config" | sed -n 's/^  "appDir": "\([^"]*\)".*/\1/p')
  [ -x "$app/monsluma" ] || exit 1
  if ! grep -q " $EXE " /proc/mounts; then
    # LG's Home, restored from the boot snapshot, still runs LG's program.
    old=$(pgrep -f "^$EXE( |\$)")
    mount --bind "$app/monsluma" "$EXE" || exit 1
    for pid in $old; do kill "$pid" 2>/dev/null; done
    i=0
    for pid in $old; do
      while [ -d "/proc/$pid" ] && [ $i -lt 20 ]; do i=$((i + 1)); usleep 250000; done
    done
  fi
  [ "$(stat -c '%d %i' "$app/monsluma")" = "$(stat -c '%d %i' "$EXE")" ] || exit 1
  # Luma registers with SAM under this identity (src/platform.rs), as after the helper's apply.
  printf '%s\n' "$HOME_ID" >"$MARKER-target"
  printf '%s\n' com.monsluma >"$MARKER"
  pin_lastinput || printf '%s early: lastinput not pinned\n' "$(date)" >>"$STATE/boot.log"
  printf '%s early: Luma is Home (uptime %s)\n' "$(date)" "$(cut -d' ' -f1 /proc/uptime)" >>"$STATE/boot.log"
  # Luma is Home, but nothing has launched it yet: the TV keeps its last input in front. Raise it.
  ( sleep 15; sh "$STATE/home.sh" raise ) </dev/null >>"$STATE/boot.log" 2>&1 &
  exit 0
fi
if [ "$COMMAND" = boot ]; then
  cover_logo on || printf '%s wake cover: logo unavailable\n' "$(date)" >>"$STATE/boot.log"
  # The early helper has already mounted Luma during this boot.
  if [ -f "$MARKER" ] && grep -q " $EXE " /proc/mounts; then exit 0; fi
  if grep -q ' /usr/palm/applications/com.webos.app.home ' /proc/mounts; then
    # Manifest early start: the Home app is mounted and the filter opens it. Re-applying would stop
    # Luma, so only raise, which launches nothing while Luma is in front.
    ( sh "$STATE/home.sh" raise ) </dev/null >>"$STATE/boot.log" 2>&1 &
    exit 0
  fi
  (
    sleep 5
    printf '%s boot: apply start (uptime %s)\n' "$(date)" "$(cut -d' ' -f1 /proc/uptime)"
    sh "$STATE/home.sh" apply
    printf '%s boot: apply end (uptime %s)\n' "$(date)" "$(cut -d' ' -f1 /proc/uptime)"
    sh "$STATE/home.sh" raise
  ) </dev/null >>"$STATE/boot.log" 2>&1 &
  exit 0
fi
if [ "$COMMAND" = raise ]; then
  # Both methods. At power-on the TV keeps its last input (or LG's Home, with preload) in front, and
  # Luma stays hidden until a Home launch. Launching Home while Luma already is Home is a relaunch:
  # Luma then refreshes its inventory and shows its loading screen again, and the focus can be lost
  # on the way. The one-shot startup raise puts Luma over the TV's carried-forward app or input.
  # There are no later retries or focus watchdogs, so apps and inputs selected after startup stay.
  # Missing SAM replies are treated as unknown and never trigger a launch.
  front_app() {
    reply=$(luna-send -n 1 -w 5000 luna://com.webos.applicationManager/getForegroundAppInfo '{}' </dev/null 2>/dev/null) || {
      printf '%s\n' __unknown__
      return
    }
    printf '%s\n' "$reply" | grep -Eq '"returnValue"[[:space:]]*:[[:space:]]*true' || {
      printf '%s\n' __unknown__
      return
    }
    printf '%s\n' "$reply" | sed -n 's/.*"appId":"\([^"]*\)".*/\1/p'
  }
  raise_home() {
    front=$(front_app)
    case "$front" in
      com.webos.app.home) printf '%s raise: Home already in front (%s)\n' "$(date)" "$1" >>"$STATE/boot.log"; return 1 ;;
      __unknown__) printf '%s raise: foreground unknown; left screen alone (%s)\n' "$(date)" "$1" >>"$STATE/boot.log"; return 1 ;;
      *) ;;
    esac
    luna-send -n 1 -w 5000 luna://com.webos.applicationManager/launch '{"id":"com.webos.app.home"}' </dev/null >/dev/null 2>&1
    printf '%s raise: Home launched (%s)\n' "$(date)" "$1" >>"$STATE/boot.log"
  }
  # Wait for the staged Home process, then raise it once for this startup. Later app/input
  # selections belong to the user; no background focus watchdog runs after this launch.
  i=0
  while [ $i -lt 15 ] && ! pidof monsluma >/dev/null 2>&1; do
    i=$((i + 1))
    sleep 2
  done
  sleep 15
  raise_home "startup"
  exit 0
fi
exec 9>"$STATE/lock"
flock -n 9 || { printf '%s\n' 'Luma Home integration is already being changed.' >&2; exit 1; }
case "$COMMAND/${2:-}" in
  disable/*|restore/*|startup-home/off) cover_logo off || exit $? ;;
esac
case "$COMMAND/${2:-}" in
  enable/*|startup-home/on)
    "$SCRIPT_DIR/luma-helper" home "$COMMAND" "${2:-$SCRIPT_DIR}" "${3:-}" || exit $?
    cover_logo on || printf '%s wake cover: logo unavailable\n' "$(date)" >>"$STATE/boot.log"
    exit 0
    ;;
esac
exec "$SCRIPT_DIR/luma-helper" home "$COMMAND" "${2:-$SCRIPT_DIR}" "${3:-}"