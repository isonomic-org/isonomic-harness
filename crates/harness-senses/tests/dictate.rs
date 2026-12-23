// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The clean-up rules for dictated text, a table for each.

use harness_senses::dictate::{deliverable, polish, Style, FILLERS, REAL_REPEATS};

fn check(style: Style, language: &str, table: &[(&str, &str)]) {
    for (said, want) in table {
        assert_eq!(polish(said, style, language), *want, "{language}: {said:?}");
    }
}

fn english(table: &[(&str, &str)]) {
    check(Style::Sentences, "en", table);
}

#[test]
fn spoken_layout() {
    english(&[
        (
            "hi maya\nnew line\nthe twelfth works",
            "Hi maya\nThe twelfth works. ",
        ),
        ("hi\nNew paragraph.\nyes", "Hi\n\nYes. "),
        ("hi\nnewline\nnew line\nyes", "Hi\n\nYes. "),
        ("hi\num, new line\nyes", "Hi\nYes. "),
        ("done\nnew line", "Done\n"),
        // Only as a whole segment.
        (
            "we need a new line of products",
            "We need a new line of products. ",
        ),
    ]);
    check(
        Style::Sentences,
        "fr",
        &[("oui\nnew line", "Oui new line. ")],
    );
}

#[test]
fn fillers() {
    english(&[
        ("I, um, think so", "I think so. "),
        ("Um, I think so", "I think so. "),
        ("so uh we er should hmm go", "So we should go. "),
        ("I think so, um", "I think so. "),
        ("I think so, um.", "I think so. "),
        ("is it done um?", "Is it done? "),
        ("I think. Um. we go", "I think. We go. "),
        (
            "Hi Maya, um the twelfth works",
            "Hi Maya, the twelfth works. ",
        ),
        ("um, uh, yes", "Yes. "),
        ("\"Um, hello\" they said", "\"Hello\" they said. "),
        ("um", ""),
        ("so (um) yes", "So yes. "),
        ("at five — um — or six", "At five — or six. "),
        // Two numbers stay two.
        ("we sold 20, um, 30 of them", "We sold 20, 30 of them. "),
        ("5, um, uh, 6", "5, 6. "),
        // Not a filler.
        ("they said \"um\" twice", "They said \"um\" twice. "),
        ("go to the ER now", "Go to the ER now. "),
        ("uh-huh", "Uh-huh. "),
        ("the umbrella", "The umbrella. "),
    ]);
    check(
        Style::Sentences,
        "es",
        &[
            ("pues, eh, vale", "Pues vale. "),
            ("¿Eh? No te oigo.", "¿Eh? No te oigo. "),
            ("Está bien, ¿eh?", "Está bien, ¿eh? "),
        ],
    );
    check(Style::Sentences, "fr", &[("je, euh, pense", "Je pense. ")]);
    check(
        Style::Sentences,
        "de",
        &[
            ("wir, ähm, gehen", "Wir gehen. "),
            // Ordinary German words.
            ("er kommt um acht", "Er kommt um acht. "),
        ],
    );
    check(Style::Sentences, "it", &[("um certo", "Um certo. ")]);
}

#[test]
fn a_word_said_twice() {
    english(&[
        ("the the plan", "The plan. "),
        ("the, the plan", "The plan. "),
        ("I I think", "I think. "),
        ("we go go go home.", "We go home. "),
        ("send the\nthe plan", "Send the plan. "),
        ("I, um, I think", "I think. "),
        // Meant.
        ("I had had enough", "I had had enough. "),
        ("I know that that works", "I know that that works. "),
        ("very very good", "Very very good. "),
        ("wait, wait", "Wait, wait. "),
        ("I sent it to you, you know", "I sent it to you, you know. "),
        ("I told you you could go", "I told you you could go. "),
        ("I gave her her keys", "I gave her her keys. "),
        ("log in in the morning", "Log in in the morning. "),
        ("the twelfth twelfth", "The twelfth twelfth. "),
        ("I go. Go now", "I go. Go now. "),
        ("w w w", "W w w. "),
        ("we saw Walla Walla", "We saw Walla Walla. "),
        ("call nine nine one one", "Call nine nine one one. "),
        ("room 5 5", "Room 5 5. "),
        ("the\nnew line\nthe", "The\nThe. "),
    ]);
    check(
        Style::Sentences,
        "fr",
        &[("nous nous voyons", "Nous nous voyons. ")],
    );
    check(
        Style::Sentences,
        "de",
        &[
            ("ich ich gehe", "Ich gehe. "),
            (
                "null eins einundzwanzig einundzwanzig",
                "Null eins einundzwanzig einundzwanzig. ",
            ),
        ],
    );
    check(Style::Sentences, "id", &[("anak anak", "Anak anak. ")]);
}

#[test]
fn taking_a_clause_back() {
    english(&[
        ("let's meet Friday, scratch that, monday", "Monday. "),
        (
            "Hi Maya. let's meet Friday. Scratch that. Let's meet Monday.",
            "Hi Maya. Let's meet Monday. ",
        ),
        ("hi maya, at five, no wait, at six", "Hi maya, at six. "),
        ("At five. No, wait, at six.", "At six. "),
        ("At five, um, scratch that, at six", "At six. "),
        // After a pause it is its own segment.
        (
            "Hi Maya. See you Friday.\nScratch that.\nSee you Monday.",
            "Hi Maya. See you Monday. ",
        ),
        ("one, two. Scratch that. Scratch that. three", "Three. "),
        (
            "Meet at 5 p.m. Scratch that. Meet at 6 p.m.",
            "Meet at 6 p.m. ",
        ),
        (
            "Meet Friday. Actually, scratch that. Meet Monday.",
            "Meet Monday. ",
        ),
        (
            "Meet Friday. No, wait, scratch that. Meet Monday.",
            "Meet Monday. ",
        ),
        ("Friday — scratch that — Monday.", "Monday. "),
        // A segment may end in the middle of a clause.
        (
            "Hi. I think we should meet on\nFriday. Scratch that.\nSee you Monday.",
            "Hi. See you Monday. ",
        ),
        // No marks at all: a segment is a clause.
        (
            "hi maya\nsee you friday\nscratch that\nsee you monday",
            "Hi maya see you monday. ",
        ),
        // A break is as far as it goes.
        ("hi\nnew line\nscratch that", "Hi\nScratch that. "),
        // Not a correction.
        (
            "Buy milk. Scratch that off the list.",
            "Buy milk. Scratch that off the list. ",
        ),
        (
            "friday scratch that let's say monday",
            "Friday scratch that let's say monday. ",
        ),
        ("you can scratch that itch", "You can scratch that itch. "),
        ("Is it full? No wait at all", "Is it full? No wait at all. "),
        (
            "I am here.\nNo, wait, let me check",
            "I am here. No, wait, let me check. ",
        ),
        ("scratch that", "Scratch that. "),
    ]);
    check(
        Style::Sentences,
        "de",
        &[("ja, scratch that, nein", "Ja, scratch that, nein. ")],
    );
}

#[test]
fn capitals() {
    english(&[
        (
            "hello. how are you? fine! good",
            "Hello. How are you? Fine! Good. ",
        ),
        (
            "i think i'm late and i\u{2019}ll go",
            "I think I'm late and I\u{2019}ll go. ",
        ),
        ("(hello) there", "(Hello) there. "),
        (
            "ask dr. smith at 5 p.m. today, e.g. now",
            "Ask dr. smith at 5 p.m. today, e.g. now. ",
        ),
        ("I was... thinking", "I was... thinking. "),
        ("eBook or example.com", "eBook or example.com. "),
        ("example.com is up", "example.com is up. "),
        ("version 1.5 is out", "Version 1.5 is out. "),
        ("so do i. he does", "So do I. He does. "),
        ("élan", "Élan. "),
    ]);
    check(Style::Sentences, "tr", &[("istanbul", "İstanbul. ")]);
    check(Style::Sentences, "de", &[("am 3. mai", "Am 3. mai. ")]);
    check(
        Style::Sentences,
        "es",
        &[("¿vienes? i griega", "¿Vienes? I griega. ")],
    );
}

#[test]
fn the_final_mark_and_space() {
    english(&[
        ("yes", "Yes. "),
        ("yes!", "Yes! "),
        ("yes ,", "Yes. "),
        ("he said \"yes.\"", "He said \"yes.\" "),
        ("two things:", "Two things: "),
        ("first,", "First. "),
        ("up 5%", "Up 5%. "),
        ("nice 🎉", "Nice 🎉 "),
        ("", ""),
        ("  \n ", ""),
    ]);
    check(
        Style::Sentences,
        "ar",
        &[("مرحبا", "مرحبا. "), ("كيف حالك؟", "كيف حالك؟ ")],
    );
    check(Style::Sentences, "ja", &[("はい", "はい。 ")]);
    check(Style::Sentences, "hi", &[("ठीक है", "ठीक है। ")]);
    check(Style::Sentences, "th", &[("สวัสดี", "สวัสดี ")]);
}

#[test]
fn chat_style() {
    check(
        Style::Chat,
        "en",
        &[
            ("on my way", "On my way "),
            ("on my way,", "On my way "),
            ("are you there?", "Are you there? "),
            ("on my way. see you soon", "On my way. See you soon. "),
            ("hi\nnew line\nsee you", "Hi\nSee you "),
        ],
    );
}

#[test]
fn literal_style() {
    check(
        Style::Literal,
        "en",
        &[
            ("list files", "list files"),
            ("um, list uh files", "list files"),
            (
                "list files\nnew line\nrm the the file",
                "list files new line rm the the file",
            ),
            ("i think. scratch that", "i think. scratch that"),
        ],
    );
}

#[test]
fn language_tags() {
    for tag in ["en", "en-GB", "EN_us"] {
        assert_eq!(polish("i, um, go", Style::Sentences, tag), "I go. ");
    }
    // Unknown: only what needs no word list.
    assert_eq!(polish("i, um, go", Style::Sentences, ""), "I, um, go. ");
}

#[test]
fn deliverable_text() {
    let hostile = "a\r\nb\rc\u{2028}d\u{85}e\tf\u{1b}g\u{0}\u{b}h";
    let line = deliverable(hostile, Style::Literal);
    assert!(
        !line.chars().any(char::is_control) && !line.contains('\u{2028}'),
        "{line:?}"
    );
    assert_eq!(line, "a b c d e f g  h");
    for style in [Style::Sentences, Style::Chat] {
        assert_eq!(deliverable(hostile, style), "a\nb\nc\nd\ne fg\nh");
    }
    assert_eq!(deliverable("a\u{202e}b\u{200b}c", Style::Literal), "abc");
    let plain = "👩‍👩‍👧 été, 5 €\nשלום";
    assert_eq!(deliverable(plain, Style::Sentences), plain);
}

#[test]
fn the_lists_do_not_meet() {
    for (language, words) in FILLERS {
        let real = REAL_REPEATS.iter().find(|(l, _)| l == language).unwrap().1;
        assert!(words.iter().all(|w| !real.contains(w)), "{language}");
    }
}

#[test]
fn what_was_meant_stays() {
    english(&[
        ("I sent this this morning", "I sent this this morning. "),
        ("what it was was a mistake", "What it was was a mistake. "),
        ("an A, a B and a C", "An A, a B and a C. "),
        (
            "Will you come? No. Scratch that. Yes.",
            "Will you come? Yes. ",
        ),
        (
            "She said, \"Scratch that.\" Then she left.",
            "She said, \"Scratch that.\" Then she left. ",
        ),
        (
            "How long is the queue? No wait. Come now.",
            "How long is the queue? No wait. Come now. ",
        ),
    ]);
    check(Style::Literal, "en", &[("add . , um b", "add . , b")]);
}
