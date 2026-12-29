---
title: "Glob and regex argv constraints skip variable substitution"
kind: bug
component: gadget-host
tags: [error-handling]
---
# Glob and regex argv constraints skip variable substitution

A command rule with a `${...}` variable in a `glob` constraint never matches, and nothing reports it. In a `regex` constraint the same variable is refused as a broken regular expression, which does not name the cause either. The two kinds also skip the check that keeps `${gadget-data}` out of the arguments of a command.

## Problem

Read in the code on 2026-12-26, not reproduced in the app.

`compile_constraint` in `crates/torchsnap-gadget-services/src/gadget_source/argv_matcher.rs` substitutes `${...}` path variables for `literal`, `enum` and `path-under` constraints via `resolver.substitute_variables(...)`. It does NOT substitute them in the `ArgvConstraint::Glob` and `ArgvConstraint::Regex` arms, which compile the raw manifest string.

A gadget author who writes a pattern containing a variable, for example

```toml
argv = [{ kind = "glob", pattern = "${home}/exports/*" }]
```

gets a rule that compiles successfully but can never match. The runtime argv contains the resolved path, while in globset syntax `{...}` is alternation, so `${home}` parses as `$` followed by the single alternative `home` and matches only the text `$home`. There is no diagnostic for it when the manifest is read.

In a `regex` constraint, `{home}` after `$` is a malformed repetition. The manifest check compiles the pattern and refuses the gadget with "repetition quantifier expects a valid decimal". That is loud, but it does not say that variables are not supported there.

## The refusal both kinds skip

`${gadget-data}` is the gadget's own writable directory. A command rule may not name it in an argument, so a gadget cannot write a file and hand it to a program. `validate_argv_location` in `gadgets/gadget-manifest/src/permissions/command.rs` enforces this through `reject_writable_variables` for `literal`, `enum` and `path-under`, and returns `Ok(())` for `glob` and `regex`. The env values have the same gap: they also refuse `${gadget-archive}`, and their check skips `glob` and `regex` too.

Today this opens nothing, because the variable is never substituted in those two kinds. It turns into a hole the moment someone substitutes variables in patterns without adding the refusal.

## Impact

Rules with variables in glob patterns are silently dead. The gadget's command requests (`command::run(..).output()` in the SDK) fail with `NoMatchingRule` at runtime, with no hint that the pattern text was never substituted. Debugging requires reading host source.

## Suggested fix

Pick one and document it:

1. Substitute variables in glob and regex patterns too, before compilation, consistent with the other constraint kinds. The substituted path has to be escaped for the pattern's syntax, and `glob` and `regex` have to go through `reject_writable_variables` in the same change.
2. Reject `${` in glob and regex patterns when the manifest is validated, with an error pointing authors to `path-under` or `literal`.

Option 2 avoids the escaping and closes the skipped refusal with one check. Either way, add manifest tests covering a variable inside each constraint kind, for arguments and for env values, with `${gadget-data}` among them.
