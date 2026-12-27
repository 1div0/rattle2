#!/usr/bin/env bash
# verify-arm64.sh ARM_CACHE X64_CACHE ARM_CHECKOUT X64_CHECKOUT
#
# Compares the byte outputs of two completed sandbox runs. The compressed MIR
# packages are compared after decompression because zstd metadata is host-local.
set -euo pipefail

[ $# = 4 ] || {
	echo "usage: $0 ARM_CACHE X64_CACHE ARM_CHECKOUT X64_CHECKOUT" >&2
	exit 2
}

arm_cache=$(realpath "$1")
x64_cache=$(realpath "$2")
arm_repo=$(realpath "$3")
x64_repo=$(realpath "$4")

compare_tree() {
	local pattern=$1 arm=$2 x64=$3
	mapfile -t files < <(cd "$arm" && find . -type f -name "$pattern" -print | sort)
	mapfile -t other < <(cd "$x64" && find . -type f -name "$pattern" -print | sort)
	[ "${files[*]}" = "${other[*]}" ] || {
		echo "different $pattern file lists" >&2
		diff -u <(printf '%s\n' "${files[@]}") <(printf '%s\n' "${other[@]}") >&2 || true
		exit 1
	}
	for file in "${files[@]}"; do
		[ -f "$x64/$file" ] || {
			echo "missing x86-64 output $file" >&2
			exit 1
		}
		cmp "$arm/$file" "$x64/$file" >/dev/null || {
			echo "different $pattern output $file" >&2
			exit 1
		}
	done
	echo "$pattern: ${#files[@]} byte-identical"
}

compare_packages() {
	mapfile -t files < <(cd "$arm_cache" && find . -type f -name '*.rpkg.zst' -print | sort)
	for file in "${files[@]}"; do
		[ -f "$x64_cache/$file" ] || {
			echo "missing x86-64 package $file" >&2
			exit 1
		}
		cmp <(zstd -qdc "$arm_cache/$file") <(zstd -qdc "$x64_cache/$file") >/dev/null || {
			echo "different MIR package $file" >&2
			exit 1
		}
	done
	echo "rpkg.zst: ${#files[@]} byte-identical after decompression"
}

compare_packages
compare_tree '*.lines' "$arm_cache" "$x64_cache"
compare_tree 'cases.txt' "$arm_repo/rattle" "$x64_repo/rattle"
compare_tree 'calls.txt' "$arm_repo/rattle" "$x64_repo/rattle"
