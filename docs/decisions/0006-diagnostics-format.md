# 0006: Stable codes and JSON Lines diagnostics

Status: accepted

## Decision

- Every diagnostic has a stable code `AXON-Exxxx` registered in one table in
  `axon-diagnostics`. A test fails if a code is missing from
  docs/specification/diagnostics.md.
- `--diagnostics=json` prints one JSON object per line, with a fixed field
  order and a `version` field, followed by one summary object.
- Suggestions are lists of byte-range edits on the original source. Several
  suggestions on one diagnostic are alternatives. The compiler never applies
  them, and when a fix would choose between meanings (for example, how to
  group `a+b*c`) every option is offered.

## Consequences

- Tools can apply a suggestion without reparsing the message text.
- Adding fields is compatible; changing a field's meaning needs a new
  schema version.
- A test applies every suggestion in the reject corpus and checks that the
  diagnostic it was attached to goes away; that does not prove a suggestion
  is what the author meant.
