---
name: gy-decide
description: "Use when you record a decision in gy: what it is for, where it holds, a mark, and what it closes."
---

# Recording a decision

A decision is a judgement about the thing being built. Record it at the moment you make it. Write it so that the person can read it later and overrule it.

## What to record

- Record: what the thing being built does, what it does not do, and where that holds.
- Do not record: how the work is run. How a review was judged, which tool or branch to use, and what happened in a session stay out. Record the way of working only when it is itself the thing being built.

## What a decision says

- What it is for. A decision is for a need, a requirement or an acceptance criterion, or it closes a question. If it is none of these, it is not a decision to record.
- Scope note. One sentence that says where the decision holds and where it does not.
- The options you turned down, and why you turned them down.

## Changing an earlier decision

Do not rewrite the body of the earlier decision. Record a new decision and state its relation to the earlier one. There are four relations.

- `narrows`: part of the earlier decision stops applying.
- `supersedes`: the whole earlier decision stops applying.
- `widens`: the earlier decision still applies, and where it holds grows.
- `completes`: the earlier decision still applies, and the new one adds what it lacked.

With `narrows` and `supersedes`, quote word for word the passage that stops applying, from the body or the scope note of the earlier decision. This quotation is called the mark (`mark`). The mark is not a comment. If gy cannot find the quotation in the earlier decision, it refuses the write. When one decision narrows several passages of an earlier decision, give one mark per passage.

## References

- Command syntax: `gy cheat`
