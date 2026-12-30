---
title: The Weir Language
description: Define custom Harper grammar rules with Weir expressions, replacements, tests, and Weirpacks.
---

# The Weir Language

Most large organizations have a style guide.
A document that decides which versions of a linguistic rule to use.
That could be whether to use the Oxford comma, or if contractions are allowed.
It could declare that a certain word should be capitalized in a specific context.

Harper can cover *most* of the rules in *most* style guides, but there will always be outliers that we can't support (or simply don't know about).
That is why it is critical that Harper allow individuals and organizations to define rules and conventions for Harper to enforce.

Try the in-browser [Weir studio](/weir/studio) to experiment with rules and tests.

## Introducing Weir

The heart of Weir is an expression language that mimics the pseudocode Harper contributors tend to use when describing the Rust code they intend to write.

Imagine you work at Google. You've just rebranded the "G Suite" collection of apps and services to the new name "Google Workspace".
Before that, they were collectively named "Google Apps for Work".
Moving forward, you don't want you or your coworkers to accidentally write "G Suite" on public documentation, because doing so might confuse users.
To solve this, you use the following Weir rule:

```plaintext
expr main [(G [Suite, Suit]), (Google Apps for Work)]

let message "Use the updated brand."
let description "`G Suite` or `Google Apps for Work` is now called `Google Workspace`"
let kind "Miscellaneous"
let becomes "Google Workspace"
```

The first line describes the pattern of the problematic text.
There are two cases here:

1. The letter "G" followed by "Suite" or its misspelling "Suit"
1. The literal phrase "Google Apps for Work"

Here is a semantically equivalent example that you may find a bit easier to read:

```plaintext
 [(G Suite), (G Suit), (Google Apps for Work)]
```

The remaining lines describe:

1. The message to be shown to the user when the error in encountered.
1. A description of the rule itself, explaining why it exists.
1. What kind of rule it is. 
1. What corrections to provide to the user.

## Comments

Comments are written using a single pound sign (`#`), like so:

```plaintext
# This is a comment and has no effect on the rest of the file.
 [(G Suite), (G Suit), (Google Apps for Work)]
```

## The Various Kinds of Expressions

As previously stated, Weir's expression language is the heart of the system.
There are a few key bits of notation you should know when writing a rule.

### Words

A word is the simplest kind of expression.
It is exactly what it sounds like: if a document contains a specific word, it will match.
Note that these matches are case-insensitive.

Here's an example:

```plaintext
expr main teh

let message "Did you mean the definite article?"
let description "Fixes especially common misspellings of the word `the`"
let kind "Typo"
let becomes "the"

test "I adore teh light of the moon." "I adore the light of the moon."
test "I adore TEH LIGHT OF THE MOON." "I adore THE LIGHT OF THE MOON."
```

When Harper encounters the literal word "teh", it will correct it directly to "the".
We'll get to the test notation later in this document.

### Sequences

A sequence, notated with round braces `()`, is exactly what it sounds like.
It is a sequence of other expressions. 
In order for a portion of a document to match against a sequence, all child expressions must match, in the sequence they are declared.

It's common to see expressions that string words together in a sequence to match against specific phrases.

```plaintext
expr main (gong to)

let message "Did you mean `going to`?"
let description "Corrects `gong to` to the intended phrase `going to`."
let kind "Typo"
let becomes "going to"
```

If the above rule is enabled, when Harper encounters the words `gong` and `to`, separated by whitespace, Harper will replace them with "going to".
The top-level expression assumed to be a sequence, so the first line can be replaced with this without changing the rule's behavior:

```plaintext
expr main gong to
```

### Alternatives

Alternatives in Weir, notated with `[]`, allow Harper to search for multiple potential options at a time.
For a document to match, it only needs to fulfill one of the options in the alternative array.

This syntax should look familiar from the first example we looked at in the introduction.
We have multiple specific phrases we want to look for, and change all of them, should they exist, to the same thing.

```plaintext
expr main [(low hanging fruit), (low hanging fruits), (low-hanging fruits)]

let message "The standard form is `low-hanging fruit` with a hyphen and singular form."
let description "Corrects nonstandard variants of `low-hanging fruit`."
let kind "Usage"
let becomes "low-hanging fruit"
```

Importantly, we can refactor this into just two sequences, by moving the arrays further into the expression.

```plaintext
expr main [(low[-, ( )]hanging fruits), (low hanging fruit)]
```

Line breaks are treated as whitespace inside the alternative brackets `[]`. This allows you to spread long or complex alternative expressions across multiple lines for better readability:

```plaintext
expr main [
    (low hanging fruit), 
    (low hanging fruits), 
    (low-hanging fruits)
]
```

Note that this capability is currently limited to the contents of alternative brackets. Line breaks cannot yet be used as arbitrary whitespace in other areas of a Weir rule.

### Filters

Filters in Weir allow you to locate an expression, then narrow down the search to a shorter segment of that same expression.
This can be done as many times as you like.
The example below uses the filter syntax (the `<>`) to first select the broader phrase, then another to select the whitespace in between (that's the `( )` part).

```plaintext
expr main <([right, middle, left] $click), ( )>
let message "Hyphenate this mouse command"
let description "Hyphenates right-click style mouse commands."
let kind "Punctuation"
let becomes "-"

test "Right click the icon." "Right-click the icon."
test "Please right click on the link." "Please right-click on the link."
test "They right clicked the submit button." "They right-clicked the submit button."
test "Right clicking the item highlights it." "Right-clicking the item highlights it."
test "Right clicks are tracked in the log." "Right-clicks are tracked in the log."
test "He RIGHT CLICKED the file." "He RIGHT-CLICKED the file."
test "Left click the checkbox." "Left-click the checkbox."
test "Middle click to open in a new tab." "Middle-click to open in a new tab."
```

This is extremely useful for identifying exceptions to a rule, since you can include the exceptions in the first layer of the filter, then slowly become more specific.

See the testing section of this document for a more detailed description of the `test` syntax.

### UPOS

Weir allows you to require that certain words assume a specific role in the sentence by writing the [Universal Part-Of-Speech tag](https://universaldependencies.org/u/pos/index.html), literally, in the position you wish to require it..
For example, if you wanted to locate phrases that start with a determiner and are succeeded by a noun, you can write:

```plaintext
expr main DET NOUN
```

This will match against "the word", "a banana", "an apple", among others.

### Numbers

Use the uppercase keyword `NUMBER` to match a single numeric token, such as `42`, `3.14`, or `1st`:

```plaintext
expr main NUMBER items
```

This matches "42 items", but not "two items".
`NUMBER` uses Harper's `TokenKind::is_number()` predicate, not the `NUM` part-of-speech tag.
Use `NUM` when you want to match tokens tagged as numerals, including spelled-out numbers.
The expressions `number` and `Number` remain case-insensitive literal word matches.

### Progressive Verbs

You can require that a token be a progressive verb with the keyword PROG.
For example:

```plaintext
expr main PROG
```

### Exceptions

You can add exceptions to expressions by throwing an exclamation mark in front of any other expression.
This is useful for excluding certain contexts from a match.
For example, if we wanted to locate all determiners when they are not followed by a noun, we can do this:

```
expr main DET !NOUN
```

Similarly, we can do the same with arrays or sequences of words:

```
expr main DET ![break, braking]
```

### Negative Lookahead

An exclamation mark (`!`) consumes the token(s) it checks, so it requires a token to exist at that position.
Prefix an expression with a tilde (`~`) to check that it does **not** match at the current position without consuming any tokens.
Because nothing is consumed, `~` also succeeds at "chunk" boundaries and leaves the cursor in place for subsequent tokens in a sequence.

Spaces inside a sequence remain literal tokens, so include any leading space inside the negated expression when checking the following word:

```plaintext
expr main foo~( bar)
```

This matches `foo`, `foo.`, and `foo baz` (matching only `foo`), while leaving `foo bar` untouched.

### Wildcards

If you need to allow a token between two others, or otherwise want to include an unknown and unrestricted token in the expression, you can use a wildcard.
Weir wildcards are written `*`, but unlike `*` in regex or file globs, they always match exactly one whole token, whether that is a word, punctuation, or whitespace.
That makes them closer to `.` in regex, which matches exactly one character.

Example:

```plaintext
# To match any token that is preceded by a noun and succeeded by a noun.
expr main NOUN * NOUN
```

### Punctuation

Any punctuation that does not otherwise hold semantic meaning in Weir (like wildcards, etc.) is an expression that matches itself.
That means you can match a period with `.` or a question mark with `?`.

```
# Looks for all doubled hyphens.
expr main --

let message "The second mark is redundant."
let description "Looks for redundant doubling of hyphens."
let kind "Punctuation"
let becomes "-"
```

### Expression References

You can refer back to a previous expression you've defined using the `@` symbol.
This is useful for creating lists of words or patterns that might be used in multiple places in the rule.

```
expr vehicles [bikes, trains, automobiles]
expr main @vehicles aren't fast enough
```

## Replacement Strategies

You can dictate how Harper will suggest a replacement using the `strategy` tag.
This allows rule authors to describe which strategy Harper will use when applying the replacements.
Right now, the only two options are `Exact` or `MatchCase`, which apply either the exact text, or the exact text but matching the capitalization of the text it replaces.
In the below example, we use `Exact` because we want to correct the capitalization of a proper noun, and it doesn't matter what the original text looked like.

```plaintext
expr main [(G [Suite, Suit]), (Google Apps for Work)]
let message "Use the updated brand."
let description "`G Suite` or `Google Apps for Work` is now called `Google Workspace`"
let kind "Miscellaneous"
let becomes "Google Workspace"
let strategy "Exact"
```

## Matching Scope

By default, Weir rules run on chunks, which are usually clauses split by commas and sentence-ending punctuation.
If a rule needs to match across a comma within the same sentence, set its scope to `Sentence`.

```plaintext
expr main one**two
let message "Use three."
let description "Replaces a phrase that can span a comma."
let kind "Miscellaneous"
let becomes "three"
let scope "Sentence"
```

The supported values are `Chunk` and `Sentence`.
The setting is optional; omitting it is the same as `let scope "Chunk"`.

## Masking Model Detection

Rules use `expr main` by default (`let detector "Expr"`). To use a masking transformer model instead,
set `detector` to `AreaMask` and set `masker` to the name of a model configuration
with `autoregressive: false`. No `expr main` is required.
For example:

```plaintext
let message "Consider a rewrite."
let description "Detects text that needs a rewrite."
let kind "Typo"
let strategy "AutoregressiveReplacement"
let becomes "replacement-model-config"
let detector "AreaMask"
let masker "detector-model-config"
let scope "Sentence"
```

The model examines each whole chunk or sentence, according to `scope`. If more than
half of the area's characters are masked, the whole area is highlighted and becomes
the replacement target. Spaces and punctuation count. If any UTF-8 byte of a character
is masked, that character counts as masked. A missing or autoregressive masking
configuration, or an area exceeding model capacity, produces no match.

`masker` selects the detector configuration; `becomes` selects the replacement
configuration when the strategy is `AutoregressiveReplacement`.

## Adding Tests

The Weir language supports the inclusion of tests directly in the file.
You can imagine these to be a lot like assertions.
It is a way of saying, "I expect this rule to transform this text into this other text."

It is pretty much always a good idea to include tests, just to make sure your rule does what you expect.

The syntax is pretty simple:

```plaintext
# I expect A to become B
test "A" "B"
```

You can also assert that the rule _will not_ change anything.

```plaintext
# I don't expect the rule to change anything
allows "A"
```

In the future, expect new types of tests to become available.

If you have `harper-cli` available, you can run the tests in a given Weir file by running `harper-cli test <path to the Weir file>`.

## Weirpacks

Weirpacks are zip archives of Weir rules meant for distribution. They use the `.weirpack` extension for clarity, but the contents are standard ZIP.

### Layout

- The archive root contains one or more `.weir` files.
- Each rule name is the filename stem (for example, `TheirToThere.weir` becomes `TheirToThere`).
- A `manifest.json` file is required at the root.

### Manifest

The manifest is JSON. It must include the required fields below and may include any extra metadata you want.

Required fields:
- `author`
- `version`
- `description`
- `license`

Example:

```json
{
  "author": "Ada Lovelace",
  "version": "1.0.0",
  "description": "Rules for Victorian technical writing.",
  "license": "MIT",
  "keywords": ["victorian", "technical", "style"],
  "website": "https://example.com"
}
```

The optional `model_configs` field maps configuration names to inference configurations.
If the field is absent, the configuration map is empty. Each configuration contains a
`base_model` string, an optional `lora` string, and a `sampling_config` object.
The manifest stores these values only. It does not check model references or load models.

For example, a manifest can include:

```json
{
  "author": "Ada Lovelace",
  "version": "1.0.0",
  "description": "Comma correction configurations.",
  "license": "MIT",
  "model_configs": {
    "fix-commas": {
      "base_model": "base",
      "lora": "remove_commas",
      "autoregressive": true,
      "sampling_config": {
        "top_p": 0.01,
        "temperature": 0.65,
        "mode": {
          "type": "limit_edit_chars",
          "edit_only": [","]
        }
      }
    },
    "general-rewrite": {
      "base_model": "base",
      "autoregressive": true,
      "sampling_config": {
        "top_p": 0.01,
        "temperature": 0.65,
        "mode": {
          "type": "dry",
          "dry_allowed_length": 200,
          "dry_multiplier": 2.0,
          "dry_base": 2.0
        }
      }
    }
  }
}
```

Each sampling configuration selects one mode. `dry` penalizes repetition
without restricting which characters can change. `limit_edit_chars` restricts
character edits without applying DRY penalties.

To update a manifest or CLI config that uses flat DRY settings, move
`dry_allowed_length`, `dry_multiplier`, and `dry_base` into the `mode` object
and set its `type` to `"dry"`. Keep `top_p` and `temperature` outside `mode`.

For `limit_edit_chars`, `edit_only` lists the characters that the model can
insert or remove. Each entry is one Unicode character. An empty list requires
an exact copy.

In this example, the model can change `Yes please` to `Yes, please`, but not
to `Yes, thanks`. The sampler checks the entire token, even if it starts with
a comma. After removal of the listed characters, the input and the completed
rewrite must match exactly.

To allow an exception, set `max_consecutive_edits` to a positive integer in
the `limit_edit_chars` mode object. For example, with `"edit_only": [",", "."]` and
`"max_consecutive_edits": 3`, three separate tokens `,`, `.`, `,` allow
**one unrestricted token**. A token with several editable characters counts
once. A token that copies protected text resets the count.

The unrestricted token can end the rewrite early. If it matches the next part
of the input, the sampler advances as usual. Otherwise, the sampler inserts the
whole token without consuming any input. The counter then resets and normal
restrictions resume. Omit `max_consecutive_edits` to keep every step constrained.

### Model resources

Model weights and configurations can be included at the archive root:

```text
manifest.json
models/
  base.bpk
  base.json
loras/
  remove_commas.bpk
  remove_commas.json
```

Each `.bpk` file needs a `.json` file with the same filename stem in the same directory.
The JSON must contain an `lm_core::ModelConfig` for a base model or an
`lm_core::LoraConfig` for a LoRA. Only files directly inside these directories are used.
Manifest references use filename stems without extensions, such as `base` and `remove_commas`.
Models and LoRAs have separate name spaces.

In Rust, `Weirpack::to_model_manager()` loads the base models and stores the LoRAs,
then registers the manifest's inference configurations. It returns an error for a
missing paired file, invalid JSON, or an inference configuration with an unavailable
model or LoRA reference. Pair checks occur during conversion, not archive reading.
A pack without resources or inference configurations produces an empty manager.
Invalid weight data can panic in the underlying model loader.

Archive reading and writing preserve resource bytes without loading models.
Weirpack rule loading provides the pack's models to masking detectors.

### Loading

In `harper-cli`, use `--weirpack` to load one or more packs at lint time:

```bash
harper-cli lint --weirpack path/to/rules.weirpack README.md
```

## See Also:

- [Building the Weir Language](https://elijahpotter.dev/articles/building-the-weir-language)
- [Updates on the Weir Language](https://elijahpotter.dev/articles/updates-on-the-weir-language)

## Additional Examples

```plaintext
expr main (like as if)

let message "Avoid redundancy. Use either `like` or `as if`."
let description "Corrects redundant `like as if` to `like` or `as if`."
let becomes ["like", "as if"]

test "And looks like as if linux-personality hasn't got any changes for 8 years." "And looks as if linux-personality hasn't got any changes for 8 years."
```

```plaintext
expr main (w/o)

let message "Use `without` instead of `w/o`"
let description "Expands the abbreviation `w/o` to the full word `without` for clarity."
let kind "Style"
let becomes "without"
```
