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
	mapfile -t files < <(cd "$arm_repo/rattle" && find . -type f -path '*/mir/rpkg.sha256' -print | sort)
	mapfile -t other < <(cd "$x64_repo/rattle" && find . -type f -path '*/mir/rpkg.sha256' -print | sort)
	[ "${files[*]}" = "${other[*]}" ] || {
		echo "different expected package crate paths" >&2
		diff -u <(printf '%s\n' "${files[@]}") <(printf '%s\n' "${other[@]}") >&2 || true
		exit 1
	}
	tmpdir=$(mktemp -d)
	trap 'rm -rf "$tmpdir"' RETURN
	for file in "${files[@]}"; do
		crate=${file#./}
		crate=${crate%/mir/rpkg.sha256}
		arm_hash=$(awk '$2 == "rpkg.json" { print $1; count++ } END { if (count != 1) exit 1 }' "$arm_repo/rattle/$crate/mir/rpkg.sha256")
		x64_hash=$(awk '$2 == "rpkg.json" { print $1; count++ } END { if (count != 1) exit 1 }' "$x64_repo/rattle/$crate/mir/rpkg.sha256")
		[ -f "$arm_cache/$arm_hash.rpkg.zst" ] && [ -f "$x64_cache/$x64_hash.rpkg.zst" ] || {
			echo "missing package for crate $crate" >&2
			exit 1
		}
		if ! zstd -qdc "$arm_cache/$arm_hash.rpkg.zst" >"$tmpdir/arm"; then
			echo "cannot decompress ARM package for crate $crate" >&2
			exit 1
		fi
		if ! zstd -qdc "$x64_cache/$x64_hash.rpkg.zst" >"$tmpdir/x64"; then
			echo "cannot decompress x86-64 package for crate $crate" >&2
			exit 1
		fi
		cmp "$tmpdir/arm" "$tmpdir/x64" >/dev/null || {
			echo "different MIR package for crate $crate" >&2
			exit 1
		}
	done
	echo "rpkg.zst: ${#files[@]} crate outputs byte-identical after decompression"
}

compare_lines() {
	mapfile -t files < <(cd "$arm_repo/rattle" && find . -type f -name lines.sha256 -print | sort)
	mapfile -t other < <(cd "$x64_repo/rattle" && find . -type f -name lines.sha256 -print | sort)
	[ "${files[*]}" = "${other[*]}" ] || {
		echo "different expected lines crate paths" >&2
		diff -u <(printf '%s\n' "${files[@]}") <(printf '%s\n' "${other[@]}") >&2 || true
		exit 1
	}
	for file in "${files[@]}"; do
		crate=${file#./}
		crate=${crate%/lines.sha256}
		arm_hash=$(awk '$2 == "lines.txt" { print $1; count++ } END { if (count != 1) exit 1 }' "$arm_repo/rattle/$crate/lines.sha256")
		x64_hash=$(awk '$2 == "lines.txt" { print $1; count++ } END { if (count != 1) exit 1 }' "$x64_repo/rattle/$crate/lines.sha256")
		[ -f "$arm_cache/$arm_hash.lines" ] && [ -f "$x64_cache/$x64_hash.lines" ] || {
			echo "missing lines for crate $crate" >&2
			exit 1
		}
		cmp "$arm_cache/$arm_hash.lines" "$x64_cache/$x64_hash.lines" >/dev/null || {
			echo "different lines for crate $crate" >&2
			exit 1
		}
	done
	echo "lines: ${#files[@]} crate outputs byte-identical"
}

compare_packages
compare_lines
compare_tree 'cases.txt' "$arm_repo/rattle" "$x64_repo/rattle"
compare_tree 'calls.txt' "$arm_repo/rattle" "$x64_repo/rattle"
