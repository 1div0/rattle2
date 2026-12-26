//! Small, dependency-free path suggestions used by translators and bindings.

/// Returns up to five paths that are useful suggestions for `wanted`.
///
/// A method is often written without the compiler's `impl-` segment. Matching
/// the final `Type::method` suffix keeps that common spelling useful while the
/// returned value remains the exact path accepted by the caller.
pub fn paths<'a>(wanted: &str, candidates: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let candidates: Vec<&str> = candidates.into_iter().collect();
    let wanted = wanted.replace("::", "-").to_lowercase();
    let wanted_suffix = wanted
        .rsplit_once('-')
        .map(|(owner, method)| format!("{owner}-{method}"))
        .unwrap_or_else(|| wanted.clone());
    let mut scored: Vec<(usize, &str)> = candidates
        .iter()
        .map(|candidate| {
            let plain = candidate.replace("::", "-").to_lowercase();
            let suffix = plain
                .split_once("impl-")
                .map_or(plain.as_str(), |(_, suffix)| suffix);
            let score = if plain == wanted || suffix == wanted_suffix {
                0
            } else if plain.ends_with(&wanted) || suffix.ends_with(&wanted) {
                1
            } else {
                levenshtein(
                    plain.rsplit('-').next().unwrap_or(plain.as_str()),
                    wanted.rsplit('-').next().unwrap_or(wanted.as_str()),
                ) + 2
            };
            (score, *candidate)
        })
        .filter(|(score, _)| *score <= 4)
        .collect();
    scored.sort_by(|(a, ap), (b, bp)| a.cmp(b).then_with(|| ap.cmp(bp)));
    scored.truncate(5);
    scored
        .into_iter()
        .map(|(_, path)| path.to_owned())
        .collect()
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (index, x) in a.chars().enumerate() {
        let mut left = index + 1;
        let mut next = vec![left];
        for (pair, y) in row.windows(2).zip(&b) {
            let [corner, above] = [pair[0], pair[1]];
            left = (corner + usize::from(x != *y)).min(above + 1).min(left + 1);
            next.push(left);
        }
        row = next;
    }
    row.last().copied().unwrap_or_default()
}

#[cfg(test)]
mod test {
    use super::paths;

    #[test]
    fn method_suffixes_keep_the_exact_impl_path() {
        let found = paths("Foo::bar", ["crate::impl-Foo::bar", "crate::other"]);
        assert_eq!(found, ["crate::impl-Foo::bar"]);
    }
}
