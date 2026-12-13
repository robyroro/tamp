# 0008: Structural representation and patches

Status: proposed (not implemented)

## Context

The brief asks for three representations: source, structural and IR. Source
(§2 of the specification) and IR (docs/architecture/ir.md) exist. A
structural form would let tools edit programs by node instead of by text.

## Proposal

- A versioned JSON form of the AST in which every node has a **stable id**
  that survives edits elsewhere in the file (today's `NodeId`s are parse
  order and do not).
- Patches as operations on node ids: replace node, insert into a list,
  delete; each validated by reparsing and rechecking.
- Round trip: source → structure → source returns the canonical form.

## Open questions

- How ids are kept stable across a text edit made by a tool that does not
  know about them.
- Whether diagnostics should reference node ids as well as spans.

This waits until the source language is stable enough that the node schema
will not churn.
