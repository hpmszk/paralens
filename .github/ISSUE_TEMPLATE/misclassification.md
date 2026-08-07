---
name: Misclassification
about: The engine classified a transaction incorrectly
title: "[misclassification] "
labels: misclassification
---

**Transaction hash**

<!-- The single most useful thing in this report — it makes the bug reproducible
     by anyone with an archive endpoint. -->

`0x…`

**Chain**

<!-- ethereum, base, … -->

**What the engine said**

<!-- Output of `cargo run --bin paralens -- <tx_hash>`, or the relevant part:
     the intent_kind, primary motifs, attributed actor. -->

**What it should have said, and why**

<!-- The correct classification, and the on-chain evidence for it. -->

**Anything else**

<!-- Which layer you suspect (L0 reconstruction, L2 graph, L4 motifs,
     L5 composition), if you have a guess. Optional. -->
