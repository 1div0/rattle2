    use super::*;

    #[test]
    fn unreached_symbols_do_not_share_a_path_allowlist_entry() {
        let mut entry = Entry::new("fixture", Target::LinuxX64);
        entry.others.insert((Kind::Unreached, "f1.generic".into()));
        let verdicts = vec![
            Verdict {
                kind: Kind::Unreached,
                name: "f1.generic".into(),
                path: "generic".into(),
                findings: Vec::new(),
            },
            Verdict {
                kind: Kind::Unreached,
                name: "f2.generic".into(),
                path: "generic".into(),
                findings: Vec::new(),
            },
        ];
        assert!(compare(&entry, &verdicts[..1], false, true));
        assert!(!compare(&entry, &verdicts, false, true));
        entry.others = BTreeSet::from([(Kind::Unreached, "generic".into())]);
        assert!(!compare(&entry, &verdicts, false, true));
    }
