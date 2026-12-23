# Dictation

How spoken words become the text that is typed. Everything here is a pure
function in `harness-senses`: no model, no I/O, the same result each time.

```
recogniser ─> Assembler::take ─> segments ─> join ─> polish ─> typed
```

`join` puts one segment on a line, and `polish` reads it that way: some
rules need to know where a segment ends. Keep the segments, or the joined
text, to undo the clean-up. `join_said` is what to show as "what you said":
the text before the person's own words were applied.

## The transcript

`Assembler::take` applies these in order. `dropped()` counts what went.

1. **Clean.** One line, single spaces, no control characters, at most
   2,000 characters, cut between words.
2. **Empty.** No letter or digit: dropped.
3. **Stock phrases.** Recognisers write "Thank you." or "[Music]" for
   silence. A segment that is only such a phrase (`STOCK`) and is under
   1.5 s is dropped.
4. **Repeats.** The same words from the same source within 2 s of the
   last: dropped. Digits read out one at a time and spoken commands stay.
5. **The person's words** (`Term`). A word one letter from a term (two
   for words over 8 letters) is written as the person writes it. What a
   term sounds like is matched exactly. These are never replaced:
   - an everyday English word (`COMMON`), unless it is part of a longer
     phrase that matches;
   - a word that holds or is a different number.

   Terms under 4 letters match exactly only, because every short word is
   one letter from another. In languages other than English only words
   over 8 letters can be near misses, because the everyday words are
   English.
6. **Number**, from 1. A source's segments never overlap.

## The clean-up

`polish(text, style, language)`, in order:

| Rule | Languages |
| --- | --- |
| A segment that is only "new line" or "new paragraph" is a break | English |
| Fillers ("um") go, with the commas around them | English, Spanish, French, German |
| "scratch that" or "no wait" at the start of a clause removes the clause before it | English |
| A word said twice is kept once, except `REAL_REPEATS`, numbers and names | English, Spanish, French, German |
| Each sentence starts with a capital; "i" is "I" | all; "I" in English |
| A final mark, and one space | all |

- Both need a mark or the end of the segment after them: "scratch that off
  the list" stays, and so does a correction said without a pause to a
  recogniser that writes no marks. "Actually" or "no" before them goes too.
- "scratch that" reaches the segment before it, because people pause
  first. "no wait" stays inside its segment,
  because sentences start that way too. Neither crosses a break.
- No rule but taking a clause back removes a number. A property test
  holds this.
- A word with its own capitals, or an address, is left as it is.

| Style | For | Differs |
| --- | --- | --- |
| `Sentences` | most apps | every rule |
| `Chat` | messages | no full stop added to a single sentence |
| `Literal` | code editors, terminals | only the filler rule; always one line, no space after |

The caller picks the style from the app in front. The list of apps is the
engine's: this repository names no other product.

`deliverable(text, style)` is applied to any text before it is typed,
whoever wrote it. In `Literal` every line break and control character
becomes a space, so dictated text cannot run a command.
