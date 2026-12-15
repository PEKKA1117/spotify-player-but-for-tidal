//! Specs 0032 AC1–AC3 and 0034 AC1–AC3.

use std::time::Duration;

use super::*;
use crate::track::TrackId;

fn d(text: &str) -> Date {
    Date::parse(text).unwrap_or_else(|| panic!("bad test date {text}"))
}

fn artist(id: u64, name: &str) -> ArtistRef {
    ArtistRef {
        id,
        name: name.to_owned(),
    }
}

const NOTICE: &str = "[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.";

/// Every artist at the same since.
fn tracking(since: Option<&str>, artists: &[(u64, &str)]) -> Tracking {
    Tracking {
        artists: artists
            .iter()
            .map(|(i, n)| Tracked {
                artist: artist(*i, n),
                since: since.map(d),
            })
            .collect(),
    }
}

// ---- AC1 ----

#[test]
fn ac1_state_block() {
    let two = tracking(
        Some("2026-12-08"),
        &[(5003258, "TryHardNinja"), (9320271, "Nico Collins")],
    );
    let block = format!(
        "{NOTICE}\nartist: 5003258 2026-12-08 TryHardNinja\nartist: 9320271 2026-12-08 Nico Collins"
    );

    // (description, user text, tracking)
    let ok: Vec<(String, String, Tracking)> = vec![
        // The example: round-trips.
        (
            format!("Songs I like from these artists.\n\n{block}"),
            "Songs I like from these artists.".into(),
            two.clone(),
        ),
        // Empty user's text.
        (block.clone(), String::new(), two.clone()),
        // `since: never`.
        (
            format!("x\n\n{NOTICE}\nartist: 1 never A"),
            "x".into(),
            tracking(None, &[(1, "A")]),
        ),
        // Names with spaces, punctuation and CJK.
        (
            format!(
                "{NOTICE}\nartist: 7 2026-01-02 Mori  Calliope: (Ⅱ) & Co.\nartist: 8 2026-01-02 宇多田ヒカル"
            ),
            String::new(),
            tracking(
                Some("2026-01-02"),
                &[(7, "Mori  Calliope: (Ⅱ) & Co."), (8, "宇多田ヒカル")],
            ),
        ),
        // CRLF and trailing spaces.
        (
            format!("hello\r\n\r\n{NOTICE}  \r\nartist: 5 2026-12-08 Five   \r\n"),
            "hello".into(),
            tracking(Some("2026-12-08"), &[(5, "Five")]),
        ),
        // The last of two notice lines starts the block.
        (
            format!("a\n\n{NOTICE}\nartist: 1 never Old\n\n{NOTICE}\nartist: 2 2026-02-03 New"),
            format!("a\n\n{NOTICE}\nartist: 1 never Old"),
            tracking(Some("2026-02-03"), &[(2, "New")]),
        ),
        // Multi-line user's text is kept as written.
        (
            format!("one\n\ntwo\n\n{NOTICE}\nartist: 1 never A"),
            "one\n\ntwo".into(),
            tracking(None, &[(1, "A")]),
        ),
    ];
    for (description, text, t) in &ok {
        let (got_text, got) = parse(description);
        assert_eq!(&got_text, text, "user text of {description:?}");
        assert_eq!(got.as_ref(), Some(t), "block of {description:?}");
        assert_eq!(&user_text(description), text);
        // Render then parse gives the same state.
        let rendered = render(text, t).expect("within limits");
        assert_eq!(
            parse(&rendered),
            (text.clone(), Some(t.clone())),
            "round trip of {rendered:?}"
        );
    }
    // The example renders byte for byte.
    assert_eq!(
        render("Songs I like from these artists.", &two).as_deref(),
        Ok(&*format!("Songs I like from these artists.\n\n{block}"))
    );
    assert_eq!(render("", &two).as_deref(), Ok(&*block));

    // Broken forms: the whole text, no block, the text before the notice.
    let broken: Vec<(&str, String)> = vec![
        ("no artist", format!("t\n\n{NOTICE}")),
        (
            "misspelt since",
            format!("t\n\n{NOTICE}\nsicne: 2026-01-01\nartist: 1 A"),
        ),
        ("bad date", format!("t\n\n{NOTICE}\nartist: 1 2026-13-01 A")),
        (
            "impossible day",
            format!("t\n\n{NOTICE}\nartist: 1 2026-02-30 A"),
        ),
        (
            "artist without id",
            format!("t\n\n{NOTICE}\nartist: never Nico"),
        ),
        (
            "extra line",
            format!("t\n\n{NOTICE}\nhello\nartist: 1 never A"),
        ),
        (
            "line after",
            format!("t\n\n{NOTICE}\nartist: 1 never A\nmore text"),
        ),
    ];
    for (what, description) in &broken {
        assert_eq!(parse(description), (description.clone(), None), "{what}");
        assert_eq!(user_text(description), "t", "{what}: user text");
    }
    // A broken block alone: no user's text; and plain text has no block.
    let alone = format!("{NOTICE}\nsince: never");
    assert_eq!(parse(&alone), (alone.clone(), None));
    assert_eq!(user_text(&alone), "");
    assert_eq!(parse("just text"), ("just text".to_owned(), None));
    assert_eq!(user_text("just text"), "just text");
    assert_eq!(parse(""), (String::new(), None));

    // Limits: 51 artists and 4001 characters refused, 50 and 4000 not.
    let many = |n: u64| Tracking {
        artists: (1..=n)
            .map(|i| Tracked {
                artist: artist(i, "A"),
                since: None,
            })
            .collect(),
    };
    assert_eq!(render("", &many(51)), Err(TooLong::Artists));
    assert!(render("", &many(50)).is_ok());
    let fixed = render("", &tracking(None, &[(1, "A")])).unwrap();
    let pad = |chars: usize| "あ".repeat(chars - fixed.chars().count() - 2);
    let at = |chars: usize| render(&pad(chars), &tracking(None, &[(1, "A")]));
    let ok4000 = at(4000).expect("exactly 4000 characters");
    assert_eq!(ok4000.chars().count(), 4000);
    assert!(ok4000.len() > 4000, "characters, not bytes");
    assert_eq!(at(4001), Err(TooLong::Characters));
}

// ---- AC2 ----

#[test]
fn ac2_dates() {
    // Parse and print.
    for text in ["2026-12-08", "2024-02-29", "0999-01-01"] {
        assert_eq!(
            Date::parse(text).map(|x| x.to_string()).as_deref(),
            Some(text)
        );
    }
    for bad in [
        "",
        "2026-1-8",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2025-02-29",
        "20261208",
        "2026-12-08T00:00:00",
        " 2026-12-08",
    ] {
        assert_eq!(Date::parse(bad), None, "{bad:?}");
    }
    // Tidal's two forms.
    assert_eq!(Date::parse_tidal("2026-11-28"), Some(d("2026-11-28")));
    assert_eq!(
        Date::parse_tidal("2026-11-28T00:00:00.000+0000"),
        Some(d("2026-11-28"))
    );
    assert_eq!(
        Date::parse_tidal("2026-11-28T23:59:59.000-0500"),
        Some(d("2026-11-28"))
    );
    assert_eq!(Date::parse_tidal("tomorrow"), None);
    assert_eq!(Date::parse_tidal("2026-11"), None);
    // Unix seconds are UTC days.
    assert_eq!(Date::from_unix_secs(0), d("1970-01-01"));
    assert_eq!(Date::from_unix_secs(86_399), d("1970-01-01"));
    assert_eq!(Date::from_unix_secs(86_400), d("1970-01-02"));
    assert_eq!(Date::from_unix_secs(1_796_688_000), d("2026-12-08"));
    // Ordering is chronological.
    assert!(d("2026-12-08") > d("2026-11-30"));
    assert!(d("2027-01-01") > d("2026-12-31"));

    // minus_months: (date, months, expected)
    for (from, n, to) in [
        ("2026-12-08", 3, "2026-09-08"),
        ("2026-05-31", 3, "2026-02-28"),
        ("2024-05-31", 3, "2024-02-29"),
        ("2024-03-31", 1, "2024-02-29"),
        ("2026-03-31", 1, "2026-02-28"),
        ("2026-01-15", 3, "2025-10-15"),
        ("2026-03-15", 15, "2024-12-15"),
        ("2026-12-08", 0, "2026-12-08"),
        ("2026-12-31", 1, "2026-11-30"),
        ("2026-12-08", 120, "2016-12-08"),
    ] {
        assert_eq!(d(from).minus_months(n), d(to), "{from} - {n}");
    }

    // is_new(release, stream_start, range_start, fetched)
    let range = Some(d("2026-09-08"));
    let fetched = d("2026-12-08");
    let cases = [
        ("first day", Some("2026-09-08"), Some("2026-09-08"), true),
        ("day before", Some("2026-09-07"), Some("2026-09-08"), false),
        ("after the first day", Some("2026-10-01"), None, true),
        ("no stream start", Some("2026-09-08"), None, true),
        (
            "stream start on fetched",
            Some("2026-12-01"),
            Some("2026-12-08"),
            true,
        ),
        (
            "future stream start",
            Some("2026-12-01"),
            Some("2026-12-09"),
            false,
        ),
        (
            "old release, late stream start",
            Some("2025-04-25"),
            Some("2026-10-01"),
            false,
        ),
        ("no release date", None, Some("2026-10-01"), false),
    ];
    for (what, release, start, want) in cases {
        assert_eq!(
            is_new(release.map(d), start.map(d), range, fetched),
            want,
            "{what}"
        );
    }
}

// ---- AC3 ----

fn track(id: u64, title: &str, artists: &[(u64, &str)], isrc: Option<&str>) -> Track {
    Track {
        id: TrackId(id),
        title: title.to_owned(),
        version: None,
        artists: artists.iter().map(|(i, n)| artist(*i, n)).collect(),
        album: None,
        duration: Some(Duration::from_secs(180)),
        streamable: true,
        isrc: isrc.map(str::to_owned),
    }
}

fn release(day: &str, tracks: Vec<Track>) -> Release {
    Release {
        released: d(day),
        tracks,
    }
}

fn ids(c: &[Candidate]) -> Vec<(u64, String)> {
    c.iter()
        .map(|c| (c.track.id.0, c.released.to_string()))
        .collect()
}

#[test]
fn ac3_candidates() {
    let a = [(1, "A")];
    let tracked = [artist(1, "A")];
    let words: Vec<String> = ["instrumental", "sped up"].map(String::from).to_vec();
    let run =
        |playlist: &[Track], releases: &[Release]| candidates(playlist, releases, &tracked, &words);
    let got = |playlist: &[Track], releases: &[Release]| ids(&run(playlist, releases));

    // The artist must be on the track; featured counts; others dropped.
    let rel = release(
        "2026-11-01",
        vec![
            track(10, "Mine", &a, None),
            track(11, "Other", &[(2, "B")], None),
            track(12, "Feature", &[(2, "B"), (1, "A")], None),
        ],
    );
    assert_eq!(
        got(&[], &[rel]),
        [(10, "2026-11-01".into()), (12, "2026-11-01".into())]
    );

    // Unstreamable, hidden versions dropped; remixes kept.
    let mut unstreamable = track(21, "Gone", &a, None);
    unstreamable.streamable = false;
    let mut inst = track(22, "Song", &a, None);
    inst.version = Some("Instrumental".into());
    let sped = track(23, "Song (Sped Up)", &a, None);
    let remix = track(24, "Song (Some Remix)", &a, None);
    let mut remix_v = track(25, "Song", &a, None);
    remix_v.version = Some("Other Remix".into());
    let rel = release("2026-11-01", vec![unstreamable, inst, sped, remix, remix_v]);
    assert_eq!(
        got(&[], &[rel]),
        [(24, "2026-11-01".into()), (25, "2026-11-01".into())]
    );

    // A playlist track's ID or ISRC drops a candidate.
    let rel = release(
        "2026-11-01",
        vec![
            track(31, "ById", &a, Some("X1")),
            track(32, "ByIsrc", &a, Some("X2")),
            track(33, "Kept", &a, Some("X3")),
            track(34, "NoIsrc", &a, None),
        ],
    );
    let playlist = [
        track(31, "ById", &a, None),
        track(99, "Copy", &a, Some("X2")),
        track(98, "Elsewhere", &[(7, "Z")], None),
    ];
    assert_eq!(
        got(&playlist, &[rel]),
        [(33, "2026-11-01".into()), (34, "2026-11-01".into())]
    );

    // Dedup across releases: same ISRC, the earlier release kept.
    let single = release("2026-10-01", vec![track(52, "Hit", &a, Some("H1"))]);
    let album = release(
        "2026-11-15",
        vec![
            track(51, "Hit", &a, Some("H1")),
            track(53, "Other", &a, Some("H2")),
        ],
    );
    assert_eq!(
        got(&[], &[album.clone(), single.clone()]),
        [(53, "2026-11-15".into()), (52, "2026-10-01".into())],
        "single kept over the later album's copy, whatever the input order"
    );
    assert_eq!(
        got(&[], &[single, album]),
        [(53, "2026-11-15".into()), (52, "2026-10-01".into())]
    );
    // Same ISRC, same release day: the lower ID.
    let same_day = [
        release("2026-11-01", vec![track(62, "Hit", &a, Some("S1"))]),
        release("2026-11-01", vec![track(61, "Hit", &a, Some("S1"))]),
    ];
    assert_eq!(got(&[], &same_day), [(61, "2026-11-01".into())]);
    // The same track ID in two lists (two tracked artists): one candidate.
    let twice = [
        release(
            "2026-11-01",
            vec![track(71, "Duet", &[(1, "A"), (3, "C")], None)],
        ),
        release(
            "2026-11-01",
            vec![track(71, "Duet", &[(1, "A"), (3, "C")], None)],
        ),
    ];
    let two_artists = [artist(1, "A"), artist(3, "C")];
    assert_eq!(
        ids(&candidates(&[], &twice, &two_artists, &words)),
        [(71, "2026-11-01".into())]
    );

    // Order: newest release first; album order within a release (not by ID).
    let releases = [
        release("2026-09-01", vec![track(81, "Old", &a, None)]),
        release(
            "2026-11-20",
            vec![
                track(95, "Second-by-id-but-first", &a, None),
                track(91, "Next", &a, None),
            ],
        ),
        release("2026-10-10", vec![track(85, "Mid", &a, None)]),
    ];
    assert_eq!(
        got(&[], &releases),
        [
            (95, "2026-11-20".into()),
            (91, "2026-11-20".into()),
            (85, "2026-10-10".into()),
            (81, "2026-09-01".into()),
        ]
    );
    // Nothing in, nothing out; no tracked artists, nothing out.
    assert!(got(&[], &[]).is_empty());
    assert!(candidates(&[], &releases, &[], &words).is_empty());
}

/// AC2: a `Date` crosses the protocol as `"YYYY-MM-DD"`, the form the state
/// block writes, and a malformed one is refused.
#[test]
fn ac2_date_on_the_wire() {
    let json = serde_json::to_string(&d("2026-02-28")).unwrap();
    assert_eq!(json, r#""2026-02-28""#);
    assert_eq!(
        serde_json::from_str::<Date>(&json).unwrap(),
        d("2026-02-28")
    );
    for bad in [
        r#""2026-02-30""#,
        r#""2026-2-28""#,
        r#"{"year":2026,"month":2,"day":28}"#,
    ] {
        assert!(serde_json::from_str::<Date>(bad).is_err(), "{bad}");
    }
}

// ---- 0034 AC1: a block with a since on every artist ----

/// `(id, since, name)`, `since` as the block writes it.
fn dated(artists: &[(u64, Option<&str>, &str)]) -> Tracking {
    Tracking {
        artists: artists
            .iter()
            .map(|(i, s, n)| Tracked {
                artist: artist(*i, n),
                since: s.map(d),
            })
            .collect(),
    }
}

#[test]
fn ac1_block_with_dates() {
    let example = dated(&[
        (5003258, Some("2026-12-08"), "TryHardNinja"),
        (9320271, None, "Nico Collins"),
    ]);
    let block = format!(
        "{NOTICE}\nartist: 5003258 2026-12-08 TryHardNinja\nartist: 9320271 never Nico Collins"
    );
    let described = format!("Songs I like from these artists.\n\n{block}");

    // The example, byte for byte, both ways.
    assert_eq!(
        parse(&described),
        (
            "Songs I like from these artists.".to_owned(),
            Some(example.clone())
        )
    );
    assert_eq!(
        render("Songs I like from these artists.", &example).as_deref(),
        Ok(&*described)
    );
    // An artist at `never` and at a date, alone.
    for (text, one) in [
        ("never", dated(&[(1, None, "A")])),
        ("2026-12-08", dated(&[(1, Some("2026-12-08"), "A")])),
    ] {
        let rendered = render("", &one).unwrap();
        assert_eq!(rendered, format!("{NOTICE}\nartist: 1 {text} A"));
        assert_eq!(parse(&rendered), (String::new(), Some(one)));
    }

    // Names that start like a since read as names.
    for (line, name, since) in [
        (
            "artist: 1 2026-12-08 never young beach",
            "never young beach",
            Some("2026-12-08"),
        ),
        (
            "artist: 1 never never young beach",
            "never young beach",
            None,
        ),
        ("artist: 1 never 2026-12-08 Remix", "2026-12-08 Remix", None),
        (
            "artist: 1 2026-12-08 2026-11-01",
            "2026-11-01",
            Some("2026-12-08"),
        ),
    ] {
        let description = format!("{NOTICE}\n{line}");
        let want = dated(&[(1, since, name)]);
        assert_eq!(
            parse(&description),
            (String::new(), Some(want.clone())),
            "{line}"
        );
        assert_eq!(parse(&render("", &want).unwrap()).1, Some(want), "{line}");
    }

    // Broken forms: the whole text, no block; the text before the notice.
    let broken = [
        ("bad since", "artist: 1 someday A"),
        ("bad month", "artist: 1 2026-13-01 A"),
        ("impossible day", "artist: 1 2026-02-30 A"),
        ("missing since with a name", "artist: 1 Nico"),
        ("missing since, no name", "artist: 1"),
        (
            "since line with dated artists",
            "since: never\nartist: 1 2026-01-01 A",
        ),
        (
            "since line with never artists",
            "since: 2026-01-01\nartist: 1 never A",
        ),
        (
            "mixed, undated after dated",
            "artist: 1 never A\nartist: 2 B",
        ),
        (
            "mixed, old line after new",
            "since: never\nartist: 1 A\nartist: 2 2026-01-01 B",
        ),
        (
            "since line after artists",
            "artist: 1 never A\nsince: never",
        ),
        (
            "since line between artists",
            "artist: 1 never A\nsince: never\nartist: 2 never B",
        ),
        // 0032's block is not read.
        (
            "0032 block with a date",
            "since: 2026-12-08\nartist: 1 A B\nartist: 2 Cee",
        ),
        (
            "0032 block with never",
            "since: never\nartist: 1 A B\nartist: 2 Cee",
        ),
        (
            "0032 block, name starting with never",
            "since: never\nartist: 1 never young beach",
        ),
        // 0032's broken forms.
        ("old: bad date", "since: 2026-13-01\nartist: 1 A"),
        ("old: impossible day", "since: 2026-02-30\nartist: 1 A"),
        ("old: misspelt since", "sicne: never\nartist: 1 A"),
        ("old: artist without id", "since: never\nartist: Nico"),
        ("old: no artist", "since: never"),
        ("old: extra line", "since: never\nhello\nartist: 1 A"),
        ("old: line after", "since: never\nartist: 1 A\nmore text"),
        ("no artist", ""),
    ];
    for (what, body) in broken {
        let description = format!("t\n\n{NOTICE}\n{body}");
        assert_eq!(parse(&description), (description.clone(), None), "{what}");
        assert_eq!(user_text(&description), "t", "{what}: user text");
    }

    // Limits with dated lines: 51 artists and 4001 characters refused.
    let many = |n: u64| Tracking {
        artists: (1..=n)
            .map(|i| Tracked {
                artist: artist(i, "A"),
                since: Some(d("2026-12-08")),
            })
            .collect(),
    };
    assert_eq!(render("", &many(51)), Err(TooLong::Artists));
    let fifty = render("", &many(50)).expect("50 artists");
    assert_eq!(parse(&fifty), (String::new(), Some(many(50))));
    let one = dated(&[(1, Some("2026-12-08"), "A")]);
    let fixed = render("", &one).unwrap();
    let pad = |chars: usize| "あ".repeat(chars - fixed.chars().count() - 2);
    let at = |chars: usize| render(&pad(chars), &one);
    let ok4000 = at(4000).expect("exactly 4000 characters");
    assert_eq!(ok4000.chars().count(), 4000);
    assert_eq!(parse(&ok4000).1, Some(one.clone()));
    assert_eq!(at(4001), Err(TooLong::Characters));
}

// ---- 0034 AC2 ----

#[test]
fn ac2_advanced() {
    let fetched = d("2026-12-15");
    let block = dated(&[
        (1, Some("2026-12-08"), "A"),
        (2, None, "B"),
        (3, Some("2026-01-02"), "C"),
    ]);
    // (what, read, want sinces in the block's order)
    type Case<'a> = (&'a str, &'a [u64], [Option<&'a str>; 3]);
    let cases: [Case; 6] = [
        (
            "one read",
            &[1],
            [Some("2026-12-15"), None, Some("2026-01-02")],
        ),
        (
            "never moves to the day",
            &[2],
            [Some("2026-12-08"), Some("2026-12-15"), Some("2026-01-02")],
        ),
        (
            "all read",
            &[3, 1, 2],
            [Some("2026-12-15"), Some("2026-12-15"), Some("2026-12-15")],
        ),
        (
            "none read",
            &[],
            [Some("2026-12-08"), None, Some("2026-01-02")],
        ),
        (
            "an untracked ID is ignored",
            &[9, 1],
            [Some("2026-12-15"), None, Some("2026-01-02")],
        ),
        (
            "only untracked IDs",
            &[7, 8],
            [Some("2026-12-08"), None, Some("2026-01-02")],
        ),
    ];
    for (what, read, sinces) in cases {
        let got = block.advanced(read, fetched);
        let want = dated(&[
            (1, sinces[0], "A"),
            (2, sinces[1], "B"),
            (3, sinces[2], "C"),
        ]);
        assert_eq!(got, want, "{what}");
    }
    // The block itself is unchanged.
    assert_eq!(block.artists[1].since, None);
}

// ---- 0034 AC3 ----

#[test]
fn ac3_artist_range() {
    let fetched = d("2026-12-15");
    // (what, since, cap, want)
    let cases = [
        (
            "a date, no cap",
            Some("2026-12-08"),
            None,
            Some("2026-12-08"),
        ),
        (
            "a date, a cap",
            Some("2026-12-08"),
            Some(3),
            Some("2026-12-08"),
        ),
        (
            "an old date, a cap",
            Some("2020-01-01"),
            Some(3),
            Some("2020-01-01"),
        ),
        ("never, no cap", None, None, None),
        ("never, a cap", None, Some(3), Some("2026-09-15")),
        (
            "never, the largest cap",
            None,
            Some(120),
            Some("2016-12-15"),
        ),
    ];
    for (what, since, cap, want) in cases {
        assert_eq!(
            range_start(since.map(d), cap, fetched),
            want.map(d),
            "{what}"
        );
    }
    // The cap clamps to the month's length.
    assert_eq!(
        range_start(None, Some(1), d("2026-03-31")),
        Some(d("2026-02-28"))
    );

    // is_new with no lower bound: any release date, but one is needed.
    let cases = [
        ("old release", Some("1999-01-01"), None, true),
        ("recent release", Some("2026-12-15"), None, true),
        (
            "stream start on the fetched day",
            Some("2020-01-01"),
            Some("2026-12-15"),
            true,
        ),
        (
            "stream start after the fetched day",
            Some("2020-01-01"),
            Some("2026-12-16"),
            false,
        ),
        ("no release date", None, None, false),
        (
            "no release date, a stream start",
            None,
            Some("2026-01-01"),
            false,
        ),
    ];
    for (what, release, stream_start, want) in cases {
        assert_eq!(
            is_new(release.map(d), stream_start.map(d), None, fetched),
            want,
            "{what}"
        );
    }
    // And with a bound, as before.
    assert!(!is_new(
        Some(d("2026-12-07")),
        None,
        Some(d("2026-12-08")),
        fetched
    ));
}
