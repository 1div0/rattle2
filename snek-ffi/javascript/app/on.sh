#!/usr/bin/env bash
# on.sh ADB APK: emulator.sh runs it with the `adb` of its device, for which it installs the app, starts it, and gives its log.
set -euo pipefail

read -ra adb <<<"$1"
# Its services come after its shell.
"${adb[@]}" shell "until [ \"\$(getprop sys.boot_completed)\" = 1 ] && pm path android >/dev/null 2>&1; do sleep 1; done" >&2
"${adb[@]}" install --no-streaming "$2" >&2
"${adb[@]}" logcat -c
"${adb[@]}" shell am start -W -n com.helloworld/.MainActivity >&2
# It would go on without the app.
while IFS= read -r line; do
	echo "$line"
	case $line in *"snek| done"* | *"snek| failed"*) exit ;; esac
done < <("${adb[@]}" shell timeout 300 logcat -v raw -s ReactNativeJS:V)
