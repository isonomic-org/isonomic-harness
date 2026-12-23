// Copyright 2026 Anud Inc.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Taking one written word apart, and what counts as a number.

/// A token split into the marks before it, the word, and the marks after.
/// A token without a letter or digit is all `lead`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Parts<'a> {
    pub lead: &'a str,
    pub core: &'a str,
    pub trail: &'a str,
}

pub(crate) fn parts(token: &str) -> Parts<'_> {
    let start = token
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map_or(token.len(), |(i, _)| i);
    let end = token
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map_or(start, |(i, c)| i + c.len_utf8());
    Parts {
        lead: &token[..start],
        core: &token[start..end],
        trail: &token[end..],
    }
}

/// The word in lower case with a straight apostrophe, for comparing.
pub(crate) fn fold(word: &str) -> String {
    word.to_lowercase().replace('\u{2019}', "'")
}

/// The first part of a language tag, in lower case: `en-GB` is `en`.
pub(crate) fn primary(language: &str) -> String {
    language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

/// Is `word` (folded) a number: does it hold a digit, or is it, or each
/// part between its hyphens, a number word of a language with rules?
pub(crate) fn is_number(word: &str) -> bool {
    word.chars().any(char::is_numeric)
        // "twenty-one", "vingt-et-un".
        || (word.split('-').any(is_number_word)
            && word
                .split('-')
                .all(|w| matches!(w, "et" | "un" | "une") || is_number_word(w)))
}

fn is_number_word(word: &str) -> bool {
    NUMBER_WORDS.split_whitespace().any(|n| n == word)
        // English "fourteenth", "twentieth"; French "deuxième".
        || ["teenth", "tieth", "ième"].iter().any(|e| word.ends_with(e))
        // Spanish "veintiuno", "doscientas".
        || word.starts_with("veinti")
        || word.ends_with("cientos")
        || word.ends_with("cientas")
        // German writes a long number as one word: "einundzwanzig",
        // "zweihundertdrei", "zwanzigste".
        || ["hundert", "tausend", "zigst", "ßigst"].iter().any(|p| word.contains(p))
        || (word.contains("und") && (word.ends_with("zig") || word.ends_with("ßig")))
}

/// Number words of English, Spanish, French and German that no ending in
/// [`is_number_word`] covers. Words that are also articles ("un", "ein")
/// are left out: said twice they are a slip.
const NUMBER_WORDS: &str = "\
    zero oh one two three four five six seven eight nine ten eleven twelve thirteen fourteen \
    fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty \
    ninety hundred hundreds thousand thousands million millions billion trillion half quarter \
    dozen double triple point first second third fourth fifth sixth seventh eighth ninth tenth \
    eleventh twelfth hundredth thousandth millionth \
    cero uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince \
    dieciséis diecisiete dieciocho diecinueve veinte treinta cuarenta cincuenta sesenta setenta \
    ochenta noventa cien ciento quinientos quinientas mil millón millones primero primera \
    segundo segunda tercero tercera cuarto cuarta quinto quinta sexto sexta séptimo séptima \
    octavo octava noveno novena décimo décima \
    zéro deux trois quatre cinq sept huit neuf dix onze douze treize quatorze seize vingt vingts \
    trente quarante cinquante soixante septante huitante nonante cent cents mille premier \
    première \
    null eins zwei zwo drei vier fünf sechs sieben acht neun zehn elf zwölf dreizehn vierzehn \
    fünfzehn sechzehn siebzehn achtzehn neunzehn zwanzig dreißig vierzig fünfzig sechzig siebzig \
    achtzig neunzig millionen erste ersten zweite zweiten dritte dritten vierte vierten fünfte \
    fünften sechste sechsten siebte siebten achte achten neunte neunten zehnte zehnten elfte \
    elften zwölfte zwölften";
