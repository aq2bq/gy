---
name: gy-ledger
description: "Use when you connect records in a gy ledger or read their connections: what each connection means, when a need ends, and how a ledger shared with a team behaves. How to work is in gy-loop."
---

# Records and their connections

The ledger is made of records and the connections between them. The kinds of record are in the gy-loop skill. This skill gives what each connection means, when a need ends, and what to watch in a shared ledger.

## Connections

| Connection | Meaning |
| --- | --- |
| `targets` | A need or a requirement points at the acceptance criteria it meets |
| `filed-as` | A need points at a requirement filed to meet it |
| `relies-on` | A requirement points at a decision it takes as given |
| `depends-on` | A need points at another need that must be finished first |
| `waits-on` | A need points at a question whose answer it waits for, or at a requirement whose completion it waits for |
| `raised` | A requirement points at a question that came out of it |
| `serves` | A decision points at what it is for |
| `closes` | A question points at the decision that closed it |
| `spawned-by` | A need points at the decision it came from |

The connections between decisions are in the gy-decide skill.

## When a need ends

- Done: gy derives it. A need is done when at least one of its requirements is done, none of its requirements is still filed or approved, and every acceptance criterion it points at is satisfied. A cancelled requirement counts on neither side.
- Closed: a need that ended without work outside the ledger is closed with evidence. Closing does not satisfy its acceptance criteria. An acceptance criterion that only closed needs point at is read as withdrawn.

## An acceptance criterion that cannot be measured yet

Record the due date, the owner, and what to do on that date. When the date comes, `gy handover` and `gy next` say so.

## Old records about how the work is run

An old record that is about how the work is run, not about the thing being built, is taken out of the readings with `gy retire`. The records connected to it are taken out together. Their bodies stay in the history. The first retire raises the format of the ledger, and gy 2.x can no longer read it. In a shared ledger, retire only after everyone has updated to gy 3.0.0 or later.

## A shared ledger

If `gy.toml` has `remote`, the ledger is shared by a team of people. A person, not you, starts the sharing and joins it.

- Write as before. Sending is automatic.
- If you see `your write … did not land`, someone else changed the same record first. Read the ledger again and redo the write if it is still needed.
- `gy undo` takes back only your own last write.
- To tell another writer a point in time, use the sequence number of a write (`seq`) or the ID of a record, not a date.

## References

- Command syntax: `gy cheat`
