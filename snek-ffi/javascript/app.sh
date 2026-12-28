#!/usr/bin/env bash
# app.sh make | android | ios
#
# `make` writes an app of React Native's to .tmp/react-native-app, for Android and iOS: its template with the packages that `snek ffi`
# writes for `slab`, `moq_wire` and `kept`, and their libraries for each target, which any host makes. app/package-lock.json pins what it takes
# of npm, and no script of a package runs. `android` then builds it for release and runs it on a device of its own, in the shell
# `nix develop .#react-native`, and `ios` in a simulator of its own, on a Mac with Xcode and CocoaPods. Both print what test.sh prints
# of Hermes, and fail unless the app says that all went well. They only need the app, which may be copied to another host.
set -euo pipefail

own=$(realpath "$(dirname "$0")")
cd "$own/../.."
app=$PWD/.tmp/react-native-app
mkdir -p "$app"

make() {
	local it file to jobs=() failed=0
	rm -rf "$app"
	mkdir -p "$app/packages" "$app/suite"
	cp "$own"/app/{package,package-lock}.json "$app/"
	(cd "$app" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error)
	cp -r "$app"/node_modules/@react-native-community/template/template/{android,ios,app.json,babel.config.js,metro.config.js} "$app/"
	mv "$app/ios/_xcode.env" "$app/ios/.xcode.env"
	# The libraries are for iOS 16, which is newer than what the template asks for.
	sed -i.old "s/min_ios_version_supported/'16.0'/" "$app/ios/Podfile"
	cp "$own/app/index.js" "$app/"
	for it in slab moq_wire kept; do
		rattle/snek.sh ffi "$it" --lang react-native --out "$app/packages/$it" >/dev/null
		to=$app/packages/$it/react-native/libs
		native "$it" --target android-arm64 --target android-x64 --out "$to" &
		jobs+=($!)
		native "$it" --target ios-arm64 --target ios-simulator-arm64 --out "$to/$it.xcframework" &
		jobs+=($!)
	done
	for it in "${jobs[@]}"; do wait "$it" || failed=1; done
	[ "$failed" = 0 ]
	for it in slab moq_wire kept; do
		rm -r "$app/packages/$it"/react-native/libs/*/work "$app/packages/$it"/react-native/libs/*/*/work
		# As npm has it of a registry, but that this suite looks into the package.
		(cd "$app/packages/$it/react-native" && jq 'del(.exports)' package.json >own.json && mv own.json package.json)
		(cd "$app" && npm pack --silent --ignore-scripts --pack-destination packages "./packages/$it/react-native" >/dev/null)
	done
	(cd "$app" && npm install --offline --ignore-scripts --no-audit --no-fund --loglevel=error ./packages/*.tgz)
	# Metro takes no `.mjs`.
	for file in "$own"/{react-native,suite,misuse,kept,replay}.mjs mir2wasmgc/tests/{web,replay}.mjs; do
		it=$(basename "$file" .mjs)
		case $file in mir2wasmgc/*) it=web-$it ;; esac
		sed 's|"\.\./\.\./mir2wasmgc/tests/\(.*\)\.mjs"|"./web-\1.js"|; s|"\./\(.*\)\.mjs"|"./\1.js"|' "$file" >"$app/suite/$it.js"
	done
	sed -i.old 's|"\./replay\.js"|"./web-replay.js"|' "$app/suite/web-web.js"
	rm "$app"/suite/*.old
	cp "$own/consumer.ts" "$app/suite/"
	(cd "$app/suite" && tsc --strict --target es2022 --lib es2022,esnext.disposable,dom --module esnext --moduleResolution bundler consumer.ts)
	rm "$app/suite/consumer.ts"
	python3 - "$app/suite" <<-'END'
		import json, pathlib, sys, tomllib
		to, crates = pathlib.Path(sys.argv[1]), ("slab", "moq_wire")
		rs = {it: tomllib.loads(pathlib.Path(f"rattle/{it}/snek.toml").read_text())["rs"] for it in crates}
		cases = {it: [path.rsplit("::", 1)[1] for path in rs[it]["interpreted"]] for it in crates}
		(to / "cases.json").write_text(json.dumps(cases))
		files = ("calls.txt", "cases.txt")
		read = {it: {file: pathlib.Path(f"rattle/{it}/mir/{file}").read_text() for file in files} for it in crates}
		(to / "recorded.json").write_text(json.dumps(read))
	END
	echo "made $app"
}
native() {
	local said
	said=$(nix develop .#llvm --command rattle/snek.sh c "$1_node" --name "$1" --react-native "${@:2}" 2>&1) || {
		echo "$said" >&2
		return 1
	}
}

# Shows the log of standard input, as it comes, until the app is done.
shown() {
	local line
	while IFS= read -r line; do
		line=${line%$'\r'}
		case $line in *"snek| "*) ;; *) continue ;; esac
		line=${line#*"snek| "}
		case $line in
		done) return 0 ;;
		failed) return 1 ;;
		esac
		echo "$line"
	done
	echo "the log ended before the app did" >&2
	return 1
}

android() {
	export GRADLE_USER_HOME=$PWD/.tmp/gradle
	(cd "$app/android" && ./gradlew --no-daemon --console plain assembleRelease -PreactNativeArchitectures=arm64-v8a,x86_64) >"$app/log" 2>&1 || {
		tail -60 "$app/log" >&2
		return 1
	}
	ls -l "$app/android/app/build/outputs/apk/release/app-release.apk"
	bash mir2llvm/tests/programs/emulator.sh "$own/app/on.sh" "$app/android/app/build/outputs/apk/release/app-release.apk" | shown
}

ios() {
	local built=$app/ios/build kind line
	# Xcode's tools, and none of a shell of Nix's, whose variables Xcode takes as settings.
	export PATH=/usr/bin:$PATH LANG=en_US.UTF-8
	unset SDKROOT DEVELOPER_DIR
	(cd "$app/ios" && pod install --silent && env -i HOME="$HOME" USER="$USER" PATH="$PATH" LANG="$LANG" xcodebuild \
		-workspace HelloWorld.xcworkspace -scheme HelloWorld -configuration Release -sdk iphonesimulator -quiet ARCHS=arm64 \
		-derivedDataPath "$built" build) >"$app/log" 2>&1 || {
			tail -60 "$app/log" >&2
			return 1
		}
	# An iPhone that the newest iOS here knows.
	kind=$(xcrun simctl list runtimes -j | jq -r '[.runtimes[] | select(.isAvailable and .platform == "iOS")] | last
		| ([.supportedDeviceTypes[] | select(.productFamily == "iPhone")] | last | .identifier) + " " + .identifier')
	id=$(xcrun simctl create snek-ffi "${kind% *}" "${kind#* }")
	# Only this one, which nothing else uses.
	trap 'xcrun simctl shutdown "$id"; xcrun simctl delete "$id"; rm -f "$app/pipe"' EXIT
	xcrun simctl bootstatus "$id" -b >/dev/null
	xcrun simctl install "$id" "$built/Build/Products/Release-iphonesimulator/HelloWorld.app"
	# It writes by the line only to a terminal, which `script` is for as long as its input is open.
	mkfifo "$app/pipe"
	exec 3<>"$app/pipe"
	exec 4> >(exec script -q /dev/null xcrun simctl spawn "$id" log stream --level info --style compact \
		--predicate 'subsystem == "com.facebook.react.log" AND category == "javascript"' >"$app/pipe")
	while IFS= read -r line <&3; do
		case $line in "Filtering the log data"*) break ;; esac
	done
	xcrun simctl launch "$id" "$(defaults read "$built/Build/Products/Release-iphonesimulator/HelloWorld.app/Info" CFBundleIdentifier)" >/dev/null
	shown <&3
}

case ${1:-} in
make | android | ios) "$1" ;;
*) sed -n 2,10p "$0" && exit 2 ;;
esac
