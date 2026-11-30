---
name: gy-question
description: "Use when you open or close a question in gy: choosing the decider, the options, and the way it closes."
---

# Recording a question

A question is something the person decides. This skill gives how to record a question in the ledger and how to close it. When to ask is in the gy-loop skill, and how to ask is in the gy-communicate skill.

## Opening

- Name the decider, the one who decides it. If nobody's agreement would close it, it is not a question.
- Give two or more options.
- In the body, write the grounds for the options.
- Tie the question to the record that waits for its answer: `waits-on` when a need waits for it, `raised` when it came out of a requirement. Until it is tied, gy counts it as a question nobody waits on.

A question can come before a need. In that case, close the question with a decision, and afterwards record the need that came from that decision.

## Closing

There are three ways to close. After a question is closed, the way it closed cannot be changed.

- `fact`: a fact settled it. Write the grounds.
- `decision`: a decision settled it. Record the decision first, then point at it.
- `non-decision`: it is closed without pointing at a decision.

## References

- Recording a decision: `../gy-decide/SKILL.md`
- Command syntax: `gy cheat`
