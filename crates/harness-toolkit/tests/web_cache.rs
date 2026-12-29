// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parts, find and the page cache of `read_url`.

mod web_common;

use harness_core::*;
use harness_tools::parts::parts;
use web_common::{code_of, lines, text, world};

// T-WEB-07-1
#[test]
fn parts_join_to_the_text_within_budget() {
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        seed >> 33
    };
    let alphabet: Vec<char> = "ab \n\u{e9}\u{1F600}xyz\n".chars().collect();
    for _ in 0..400 {
        let len = (next() % 20_001) as usize;
        let mut text = String::new();
        while text.len() < len {
            text.push(alphabet[(next() as usize) % alphabet.len()]);
        }
        let budget = 1 + (next() % 5_000) as usize;
        let cut = parts(&text, budget);
        let joined: String = cut.concat();
        assert_eq!(joined, text, "budget {budget}");
        for p in &cut {
            assert!(
                p.len() <= budget || p.chars().count() == 1,
                "{} over {budget}",
                p.len()
            );
        }
    }
}

const LONG: &str = "https://long.example/";

// T-WEB-07-2
#[test]
fn part_two_is_answered_from_the_cache() {
    let w = world(&[]);
    w.web.serve(LONG, "Long", &lines(10_000));
    let first = w.run(
        "read_url",
        &Value::object([("url", Value::from(LONG))]),
        &web_common::cx("c1", Some(4096), 0),
    );
    assert_eq!(code_of(&first), None);
    let input = Value::object([("url", Value::from(LONG)), ("part", Value::from(2u64))]);
    let second = w.run("read_url", &input, &web_common::cx("c2", Some(4096), 1_000));
    assert_eq!(code_of(&second), None);
    let want = "Long\nhttps://long.example/\nPart 2 of 3. Go on with part = 3.\n";
    assert!(text(&second).starts_with(want), "{}", &text(&second)[..120]);
    assert_eq!(w.web.connections().len(), 1);
}

// T-WEB-07-3
#[test]
fn find_gives_matching_lines_with_their_part() {
    let w = world(&[]);
    let page: String = lines(10_000)
        .lines()
        .enumerate()
        .map(|(i, l)| match i + 1 {
            100 => "Price: 10\n".to_owned(),
            _ => format!("{l}\n"),
        })
        .collect();
    w.web.serve(LONG, "Long", &page);
    let input = Value::object([("url", Value::from(LONG)), ("find", Value::from("PRICE"))]);
    let done = w.run("read_url", &input, &web_common::cx("c1", Some(4096), 0));
    assert_eq!(code_of(&done), None);
    assert_eq!(text(&done), "Long\nhttps://long.example/\n2| Price: 10\n");
}

// T-WEB-07-4
#[test]
fn ninth_page_evicts_the_oldest() {
    let w = world(&[]);
    for i in 1..=9u64 {
        let url = format!("https://p{i}.example/");
        w.web.serve(&url, "Page", &lines(10_000));
        assert_eq!(code_of(&w.read(&url, &[], i)), None, "{url}");
    }
    let part = [("part", Value::from(2u64))];
    assert_eq!(code_of(&w.read("https://p1.example/", &part, 20)), None);
    assert_eq!(w.web.connections().len(), 10);
}
