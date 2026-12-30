use nova_engine::lyrics::{parse, to_lrc};

#[test]
fn multiple_verse_offsets_shift_word_times_together() {
    let lyrics =
        parse("[ar:Test]\n[offset:-50]\n[00:02.00][00:07.00]<00:02.00>One <00:02.50>two<00:03.00>")
            .unwrap();
    assert_eq!(lyrics.len(), 2);
    assert_eq!(lyrics[1].ms, 6950);
    assert_eq!(lyrics[1].words[1].ms, 7450);
    assert_eq!(lyrics[1].end_ms, 7950);
    assert_eq!(lyrics[0].text, "One two");
    assert_eq!(parse(&to_lrc(&lyrics)).unwrap(), lyrics);
}

#[test]
fn instrumental_gaps_and_rtl_survive() {
    let lyrics = parse("[00:01]\n[00:04]سلام\n[00:07.45]α &amp; β").unwrap();
    assert!(lyrics[0].text.is_empty());
    assert_eq!(lyrics[0].end_ms, 4000);
    assert_eq!(lyrics[1].text, "سلام");
    assert_eq!(lyrics[2].text, "α & β");
    assert_eq!(lyrics[2].ms, 7450);
}

#[test]
fn timed_xml_and_plain_text() {
    let lyrics=parse(r#"<tt><body><p begin="1s" end="4s"><span begin="1s">One</span><span begin="2s"> two</span></p></body></tt>"#).unwrap();
    assert_eq!(lyrics[0].words[1].ms, 2000);
    assert_eq!(lyrics[0].end_ms, 4000);
    assert!(!parse("plain text").unwrap()[0].timed);
}

#[test]
fn rejects_malformed_or_oversize_input() {
    assert!(parse("<tt><body>").is_err());
    assert!(parse(&"x".repeat(1_048_577)).is_err());
    assert!(parse(&format!("{}x", "[00:01]".repeat(10001))).is_err());
}
