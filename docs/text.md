# Text of the apps

All text that Curiosa shows is in [Fluent](https://projectfluent.org) files, in
`crates/curiosa-core/i18n/en-US`. Linux and Android use the same ones.

[`fluent-typed`](https://docs.rs/fluent-typed) makes a Rust function from every message while the core is
built. A wrong name or a missing argument doesn't compile.

```ftl
# $site (String)
log-in-to = Log in to { $site }
delete-file = Delete the file
    .question = Delete the file too?
```

```rust
use curiosa_core::l10n;

l10n().log_in_to(name);
l10n().delete_file_question();
```

## Adding or changing a text

- Look for a message that says the same first. `common.ftl` has the words that many pages share.
- Every variable needs a comment with its type, `(String)` or `(Number)`. Without it, the build fails.
- **The order of the arguments is the order in the English text, not in the comment.** If you swap two
  variables of the same type in a text, swap them wherever the function is called too. The compiler
  can't notice that.
- Write whole sentences, and let Fluent choose between "1 video" and "2 videos". Text that is put together from
  parts in Rust can't be translated well.
- A test, `every_text_is_used`, fails if no Rust code uses a message any more. It looks for `.name(`, so call
  the functions directly.
- Text that needs more than a message, such as dates, times and errors, has a function in
  `crates/curiosa-core/src/words.rs`.
- American spelling: "favorites", "color", "canceled".

On Android, text without arguments is in the list in `crates/curiosa-android/src/labels.rs`, and Kotlin gets it
as `labels.showAll`. The rest is ready when it comes from Rust, inside the rows and views. Texts that only
Android needs are in `android.ftl`. `AppTest.kt` looks for some of them on the screen.

Logs aren't translated, and neither are the technical details at the end of some errors. Names of settings
that a site has, and their descriptions, come from its plugin, so they aren't here either.

## Adding a language

1. Copy `i18n/en-US` to a folder with the code of the language, such as `i18n/de`, and translate it.
2. Every language needs every message. Otherwise the function for it is missing, and the build fails.
3. `l10n()` in `crates/curiosa-core/src/l10n.rs` always takes American English for now. It has to pick a
   language once there are two. `words.rs` always writes 1.2 with a point, too.
4. A language that is written from right to left needs `without_bidi_isolation` removed from `build.rs`.
