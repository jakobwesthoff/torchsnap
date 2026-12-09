# Ledger: adversarial review of design/emoji-index/spec.md (2026-12-08)

| id | reviewer | claim | lead check | exchange | status |
|---|---|---|---|---|---|
| S1 | sonnet | `red heart` gives 3 (in-word "sacred"), not 2 | simulation plausible; in-word rule implies it | lead agreed | agreed-fix: table 3 with note |
| S2 | sonnet | trailing `:` `,` stay on label words ("kiss: man, man"), whole-word fails, 348 entries | labels like "family: man, woman, boy" exist | lead: separators + `, : .` | agreed-fix (pending S reply) |
| S3 | sonnet | counts do not reproduce (4488 words, k=114, an in-word 685) | my counts used another split | lead: recount after S2 | agreed-fix |
| S4 | sonnet | `^` `!` were matcher syntax; empty-query test | tests.rs:524-536 | lead agreed | agreed-fix: ordinary words, test keeps whitespace, rewritten tests named |
| S5 | sonnet | "frecency within grade" contradicts "added as today"; test a_used_emoji_rises_for_a_typed_query | tests.rs:538-556 | lead: user-question | Jakob 247: within a grade |
| H1 | haiku | title rule picks first shortcode, typed second code (`grinning_face`) invisible | lib.rs:282 today best code is title; spec "first with a hit" still picks grinning | lead: most query words hit, then grade, earliest | agreed-fix |
| H2 | haiku | `red heart` = 3 | same as S1 | lead: duplicate | duplicate of S1 |
| H3 | haiku | diacritic claim false: Türkiye, Réunion, crêpe found today via nucleo normalize | filter.rs:188 Normalization::Smart | lead: fold per char with nucleo chars::normalize | agreed-fix |
| H4 | haiku | `k` is 114 not 115 | same as S3 | lead: duplicate | duplicate of S3 |
| H5 | haiku | 4454/19053 do not reproduce (4488/19904) | same as S3 | lead: duplicate | duplicate of S3 |
| H6 | haiku | frecency placement ambiguous (sum vs lexicographic) | spec:80-85 | lead: dup S5 + F3 key | duplicate of S5 |
| H7 | haiku | punctuation stays in label words | same as S2 | lead: dup; `! ?` not added (tags `!!` `!?` are words) | duplicate of S2 |
| H8 | haiku | nucleo-matcher not a direct dep of the picker | emoji-picker Cargo.toml | lead agreed; binary size in measurement | agreed-fix |
| F1 | fable | exact shortcode not first (`heart` → 😍 before ❤️), 208 of 2900 codes | tie of whole-word shortcode hits → catalogue order | lead agreed | agreed-fix: top grade = query words equal one shortcode's words |
| F2 | fable | frecency contradiction, tests.rs:539 | same as S5 | lead: dup | duplicate of S5 (user-question) |
| F3 | fable | word length above frecency makes frecency inert (`smi`, `j`) | spec grade 3 | lead agreed | agreed-fix: key = exact sc, kind, field, frecency, length, catalogue |
| F4 | fable | per-key frecency read not measured with history | lib.rs:421, report.md | lead agreed | agreed-fix: Mac run with history; cache in open only if cost |
| F5 | fable | `red heart` = 3 | same as S1 | lead: dup | duplicate of S1 |
| F6 | fable | 0.2 MB only with packed refs | 16 B refs → ~0.45 MB | lead agreed | agreed-fix: pack (u16,u8,u8,u8) |
| F7 | fable | diacritic claim false; proposes accept | same as H3, H3 fix = fold | lead: dup; F checked fix (feature default, char->char, table covers all 17), adds: fold before sorting | duplicate of H3 |
| O1 | opus | highlights of several query words not sorted/deduped; host refuses whole tree (`heart kissing`) | ui-kit primitives.rs:401 strictly ascending | lead agreed | agreed-fix: union sorted dedup + tests |
| O2 | opus | multi-word combination undefined; lexicographic depends on word order (`grinning face` vs `face grinning`) | spec:80 "sum (or lexicographic)" | lead agreed | agreed-fix: sums per component in the F3 key + order test |
| O3 | opus | data has only U+2019, keyboard types `'`; `o'clock`, `man's` find nothing | 30 texts with ’, none with ASCII | lead agreed | agreed-fix: fold ’ to ' + test |
| O4 | opus | 1-2 letter queries put flags first (`:st` 9 flags, `:ro` 🇷🇴), 95 of 194 prefixes | flag_ro → word "ro" whole-word | lead: real; bends accepted order | Jakob 247: flatten, only if ≤ 20 lines of code |
| O5 | opus | CHANGELOG placeholder "N characters" | spec:128 | lead agreed | agreed-fix: "three characters" |
| O6 | opus | F1 exact tier in-order breaks O2 (`face cat` → 😿 before 🐱), 27 cases | model | lead agreed; refines F1 | agreed-fix: compare sorted word lists + test |
